//! `EditBox`: a line of text with a caret and a selection.

use crate::canvas::{Canvas, Op};
use crate::mc;

#[derive(Default, Clone)]
pub struct Field {
    text: Vec<char>,
    caret: usize,
    /// The selection's other end
    mark: usize,
    /// The first letter shown
    first: usize,
}
type Allowed = fn(&str) -> bool;

impl Field {
    pub fn new(text: &str) -> Field {
        let text: Vec<char> = text.chars().collect();
        let end = text.len();
        Field { text, caret: end, mark: end, first: 0 }
    }
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }
    fn width(&self, from: usize, to: usize) -> i32 {
        mc::text_width(&self.text[from..to.max(from)].iter().collect::<String>())
    }
    /// The letter at `x` pixels from the first one shown
    fn at(&self, x: i32) -> usize {
        let mut i = self.first;
        while i < self.text.len() && self.width(self.first, i + 1) <= x {
            i += 1;
        }
        i
    }
    pub fn click(&mut self, x: i32, select: bool) {
        self.go(self.at(x), select);
    }
    fn go(&mut self, to: usize, select: bool) {
        self.caret = to.min(self.text.len());
        if !select {
            self.mark = self.caret;
        }
    }
    fn selected(&self) -> std::ops::Range<usize> {
        self.caret.min(self.mark)..self.caret.max(self.mark)
    }
    pub fn insert(&mut self, new: &str, allowed: Allowed) -> bool {
        let new = new.chars().filter(|c| *c >= ' ' && *c != '\u{7f}' && *c != '§');
        self.replace(self.selected(), new.collect(), allowed)
    }
    fn replace(&mut self, range: std::ops::Range<usize>, new: Vec<char>, allowed: Allowed) -> bool {
        let mut text = self.text.clone();
        let end = range.start + new.len();
        text.splice(range, new);
        if !allowed(&text.iter().collect::<String>()) {
            return false;
        }
        self.text = text;
        self.go(end, false);
        true
    }
    fn word(&self, forward: bool) -> usize {
        let mut i = self.caret;
        if forward {
            while i < self.text.len() && self.text[i] != ' ' {
                i += 1;
            }
            while i < self.text.len() && self.text[i] == ' ' {
                i += 1;
            }
        } else {
            while i > 0 && self.text[i - 1] == ' ' {
                i -= 1;
            }
            while i > 0 && self.text[i - 1] != ' ' {
                i -= 1;
            }
        }
        i
    }
    /// True when the text changed
    pub fn key(&mut self, key: &str, modifiers: u32, allowed: Allowed) -> bool {
        let shift = modifiers & 1 != 0;
        let command = modifiers & if cfg!(target_os = "macos") { 8 } else { 2 } != 0;
        let word = modifiers & if cfg!(target_os = "macos") { 4 } else { 2 } != 0;
        let copy = |f: &Field| {
            let text: String = f.text[f.selected()].iter().collect();
            mc::host(|h| h.set_clipboard_text(&text));
        };
        match key.strip_prefix("key.keyboard.").unwrap_or(key) {
            "left" => self.go(if word { self.word(false) } else { self.caret.saturating_sub(1) }, shift),
            "right" => self.go(if word { self.word(true) } else { self.caret + 1 }, shift),
            "home" => self.go(0, shift),
            "end" => self.go(self.text.len(), shift),
            k @ ("backspace" | "delete") => {
                let mut range = self.selected();
                if range.is_empty() {
                    range = match (k, word) {
                        ("backspace", true) => self.word(false)..self.caret,
                        ("backspace", _) => self.caret.saturating_sub(1)..self.caret,
                        (_, true) => self.caret..self.word(true),
                        _ => self.caret..(self.caret + 1).min(self.text.len()),
                    };
                }
                return !range.is_empty() && self.replace(range, Vec::new(), allowed);
            }
            "a" if command => {
                self.go(self.text.len(), false);
                self.mark = 0;
            }
            "c" if command => copy(self),
            "x" if command => {
                copy(self);
                return self.replace(self.selected(), Vec::new(), allowed);
            }
            "v" if command => {
                let text = mc::host(|h| h.clipboard_text()).flatten().unwrap_or_default();
                return self.insert(&text, allowed);
            }
            _ => {}
        }
        false
    }
    pub fn draw(&mut self, c: &mut Canvas, [x, y, w, h]: [i32; 4], focused: bool) {
        let room = w - 8;
        self.first = self.first.min(self.caret);
        while self.width(self.first, self.caret) > room {
            self.first += 1;
        }
        let end = self.at(room);
        let (left, top) = (x + 4, y + (h - 8) / 2);
        let shown: String = self.text[self.first..end].iter().collect();
        c.text(shown, left, top, 0xffe0_e0e0, true);
        if !focused {
            return;
        }
        let caret = left + self.width(self.first, self.caret);
        if (mc::millis() / 300).is_multiple_of(2) {
            if self.caret < self.text.len() {
                c.fill(caret, top - 1, caret + 1, top + 10, 0xffd0_d0d0);
            } else {
                c.text("_", caret, top, 0xffe0_e0e0, true);
            }
        }
        let range = self.selected();
        if !range.is_empty() {
            let (from, to) = (range.start.clamp(self.first, end), range.end.clamp(self.first, end));
            let (from, to) = (left + self.width(self.first, from), left + self.width(self.first, to));
            c.ops.push(Op::Fill([from, top - 1, to - from, 11], 0x8000_00ff));
        }
    }
}
