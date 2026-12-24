//! `java.text.Collator` for single characters, and `LogicalStringComparator`, which compares only those.

use std::cmp::Ordering;

use crate::collate_table::{PRIMARY, SECONDARY, TERTIARY};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    Primary,
    Secondary,
    Tertiary,
    Identical,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Unicode,
    IgnoreCase,
    Locale(Strength),
}
impl Text {
    fn rank(self, c: char) -> u32 {
        let code = c as u32;
        let table = match self {
            Text::Unicode => return code,
            Text::IgnoreCase => {
                let upper = c.to_uppercase().next().unwrap_or(c);
                return upper.to_lowercase().next().unwrap_or(upper) as u32;
            }
            Text::Locale(Strength::Primary) => &PRIMARY,
            Text::Locale(Strength::Secondary) => &SECONDARY,
            Text::Locale(_) => &TERTIARY,
        };
        // characters without a rule come after all others, by their code
        table.get(code as usize).map_or(code + 0x10000, |r| u32::from(*r))
    }
    pub fn compare_char(self, a: char, b: char) -> Ordering {
        let order = self.rank(a).cmp(&self.rank(b));
        if self == Text::Locale(Strength::Identical) { order.then(a.cmp(&b)) } else { order }
    }
    /// Whole strings, without the numbers taken together
    pub fn compare(self, a: &str, b: &str) -> Ordering {
        match self {
            Text::Unicode => a.encode_utf16().cmp(b.encode_utf16()),
            Text::IgnoreCase => a.chars().map(|c| self.rank(c)).cmp(b.chars().map(|c| self.rank(c))),
            Text::Locale(strength) => {
                // ignorable characters weigh nothing on the first level
                let level = |t: Text, s: &str| s.chars().map(|c| t.rank(c)).filter(|r| *r != 0).collect::<Vec<_>>();
                let by = |s: Strength| level(Text::Locale(s), a).cmp(&level(Text::Locale(s), b));
                let mut order = by(Strength::Primary);
                if strength != Strength::Primary {
                    order = order.then_with(|| by(Strength::Secondary));
                }
                if matches!(strength, Strength::Tertiary | Strength::Identical) {
                    order = order.then_with(|| by(Strength::Tertiary));
                }
                if strength == Strength::Identical { order.then_with(|| a.cmp(b)) } else { order }
            }
        }
    }
}

/// `LogicalStringComparator`: numbers by value, runs of `-` only when all else is equal
pub fn logical(text: Text, a: &str, b: &str) -> Ordering {
    let (s1, s2): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i1, mut i2) = (0, 0);
    let (mut minus1, mut minus2) = (Vec::new(), Vec::new());
    let run = |s: &[char], from: usize, f: &dyn Fn(char) -> bool| s[from..].iter().take_while(|c| f(**c)).count();
    let digits = |c: char| match c {
        '0'..='9' => Some('0'),
        '\u{FF10}'..='\u{FF19}' => Some('\u{FF10}'),
        _ => None,
    };
    loop {
        let (n1, n2) = (run(&s1, i1, &|c| c == '-'), run(&s2, i2, &|c| c == '-'));
        (i1, i2) = (i1 + n1, i2 + n2);
        if n1 + n2 > 0 {
            minus1.push(n1);
            minus2.push(n2);
        }
        if i1 >= s1.len() || i2 >= s2.len() {
            return (i1 < s1.len()).cmp(&(i2 < s2.len())).then_with(|| minus1.cmp(&minus2)).then_with(|| a.encode_utf16().cmp(b.encode_utf16()));
        }
        if let (Some(d1), Some(d2)) = (digits(s1[i1]), digits(s2[i2])) {
            let number = |s: &[char], from: usize, zero: char| {
                let n = run(s, from, &|c| digits(c) == Some(zero));
                let value: Vec<u32> = s[from..from + n].iter().map(|c| *c as u32 - zero as u32).skip_while(|d| *d == 0).collect();
                (from + n, (value.len(), value))
            };
            let ((e1, v1), (e2, v2)) = (number(&s1, i1, d1), number(&s2, i2, d2));
            (i1, i2) = (e1, e2);
            if v1 != v2 {
                return v1.cmp(&v2);
            }
        } else {
            let order = text.compare_char(s1[i1], s2[i2]);
            if order.is_ne() {
                return order;
            }
            i1 += 1;
            i2 += 1;
        }
    }
}
