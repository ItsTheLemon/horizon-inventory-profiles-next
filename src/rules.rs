//! The sorting-rule language: `rules.txt`, its parser, the rules built in, and `RuleFileRegister`.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use mod_api::Tag;

use crate::collate::{self, Strength, Text};
use crate::item::{self, ItemType};
use crate::{log, mc, native};

// ---- parameters ----

#[derive(Clone)]
enum Value {
    Bool(bool),
    Text(String),
    Rule(Rc<Rule>),
    /// first 1, last -1
    Match(i32),
    /// `StringCompare`: 0 unicode, 1 ignore case, 2 locale
    Compare(u8),
    Strength(Strength),
    Descending(bool),
    Nbt(Tag),
    /// `RequireNbt`: 0 required, 1 none allowed, 2 either
    Require(u8),
    Item(Matcher),
    Path(NbtPath),
}
#[derive(Clone)]
struct Matcher {
    tag: bool,
    id: String,
}
impl Matcher {
    fn matches(&self, t: &ItemType) -> bool {
        let Some(item) = t.item() else { return !self.tag && self.id == "minecraft:air" };
        let known = mc::host(|h| {
            let id = mod_api::Identifier::parse(&self.id).ok()?;
            if self.tag {
                let tag = h.tags().key(&id)?;
                h.tags().is_in_tag(item, tag)
            } else {
                Some(h.item_key(&id)? == item)
            }
        });
        known.flatten().unwrap_or_else(|| {
            if self.tag {
                log::warn(format_args!("Unknown tag #{}", self.id));
            }
            false
        })
    }
}
/// No such parameter: `None`; a value it can't read: `Some(None)`
fn parse_value(parameter: &str, text: &str) -> Option<Option<Value>> {
    let lower = text.to_lowercase();
    let one_of = |names: &[&str]| names.iter().position(|n| *n == lower);
    let identifier = || {
        let id = if text.contains(':') { text.to_owned() } else { format!("minecraft:{text}") };
        mod_api::Identifier::parse(&id).ok().map(|_| id)
    };
    Some(match parameter {
        "reverse" | "logical" | "allow_extra" => match text {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => None,
        },
        "sub_rule" | "sub_rule_match" | "sub_rule_not_match" => Some(Value::Rule(parse_temporary(text))),
        "match" | "blank_string" | "not_found" => one_of(&["first", "last"]).map(|i| Value::Match(if i == 0 { 1 } else { -1 })),
        "string_compare" => one_of(&["unicode", "ignore_case", "locale"]).map(|i| Value::Compare(i as u8)),
        "locale" => Some(Value::Text(text.to_owned())),
        "strength" => one_of(&["primary", "secondary", "tertiary", "identical"])
            .map(|i| Value::Strength([Strength::Primary, Strength::Secondary, Strength::Tertiary, Strength::Identical][i])),
        "number_order" => one_of(&["ascending", "descending"]).map(|i| Value::Descending(i == 1)),
        "nbt" => Some(Value::Nbt(native::parse_snbt(text).unwrap_or_else(empty))),
        "require_nbt" => one_of(&["required", "no_nbt", "not_required"]).map(|i| Value::Require(i as u8)),
        "tag_name" => identifier().map(|id| Value::Item(Matcher { tag: true, id })),
        "item_name" => identifier().map(|id| Value::Item(Matcher { tag: false, id })),
        "nbt_path" => NbtPath::parse(text).map(Value::Path),
        "component_id" => identifier().map(Value::Text),
        _ => return None,
    })
}
fn empty() -> Tag {
    Tag::Compound(Default::default())
}

/// `ArgumentMap`
#[derive(Clone, Default)]
struct Args {
    defaults: Vec<(&'static str, Option<Value>)>,
    values: HashMap<&'static str, Value>,
}
impl Args {
    fn define(&mut self, name: &'static str, default: Option<Value>) {
        match self.defaults.iter_mut().find(|(n, _)| *n == name) {
            Some(old) => old.1 = default,
            None => self.defaults.push((name, default)),
        }
    }
    fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(name).or_else(|| self.defaults.iter().find(|(n, _)| *n == name)?.1.as_ref())
    }
    fn bool(&self, name: &str) -> bool {
        matches!(self.get(name), Some(Value::Bool(true)))
    }
    fn sign(&self, name: &str) -> i32 {
        if let Some(Value::Match(m)) = self.get(name) { *m } else { 1 }
    }
    fn text(&self, name: &str) -> String {
        if let Some(Value::Text(s)) = self.get(name) { s.clone() } else { String::new() }
    }
    fn nbt(&self) -> Tag {
        if let Some(Value::Nbt(t)) = self.get("nbt") { t.clone() } else { empty() }
    }
}

// ---- rules ----

#[derive(Clone, Copy)]
enum Words {
    DisplayName,
    CustomName,
    TranslatedName,
    TranslationKey,
    ItemId,
    PotionName,
}
#[derive(Clone, Copy)]
enum Count {
    RawId,
    Group,
    SearchTab,
    Damage,
    MaxDamage,
    Durability,
    Enchantments,
    Accumulated,
}
#[derive(Clone, Copy)]
enum Test {
    CustomName,
    Damageable,
    Component,
    Tag,
    Item,
}
enum Kind {
    None,
    /// `CustomRule`
    List(Vec<Rc<Rule>>),
    Words(Words),
    Count(Count),
    Test(Test),
    ByNbt,
    NbtOrder,
    PotionEffect,
    Components,
    TooltipOrder,
}
pub struct Rule {
    kind: Kind,
    args: Args,
}
/// `Comparator`, with the counts `accumulated_count` asks for
pub type Accumulated<'a> = &'a dyn Fn(&ItemType) -> i32;

fn native_rule(name: &str) -> Option<Rule> {
    let kind = match name {
        "none" => Kind::None,
        "display_name" => Kind::Words(Words::DisplayName),
        "custom_name" => Kind::Words(Words::CustomName),
        "translated_name" => Kind::Words(Words::TranslatedName),
        "translation_key" => Kind::Words(Words::TranslationKey),
        "item_id" => Kind::Words(Words::ItemId),
        "potion_name" => Kind::Words(Words::PotionName),
        "raw_id" => Kind::Count(Count::RawId),
        "creative_menu_group_index" => Kind::Count(Count::Group),
        "search_tab_index" => Kind::Count(Count::SearchTab),
        "damage" => Kind::Count(Count::Damage),
        "max_damage" => Kind::Count(Count::MaxDamage),
        "durability" => Kind::Count(Count::Durability),
        "enchantments_score" => Kind::Count(Count::Enchantments),
        "accumulated_count" => Kind::Count(Count::Accumulated),
        "has_custom_name" => Kind::Test(Test::CustomName),
        "is_damageable" => Kind::Test(Test::Damageable),
        "component_match_nbt" => Kind::Test(Test::Component),
        "is_tag" => Kind::Test(Test::Tag),
        "is_item" => Kind::Test(Test::Item),
        "component_by_nbt" => Kind::ByNbt,
        "component_nbt_comparator" => Kind::NbtOrder,
        "potion_effect" => Kind::PotionEffect,
        "components_comparator" => Kind::Components,
        "enchantments_tooltip_order" => Kind::TooltipOrder,
        _ => return None,
    };
    Some(Rule::new(kind))
}
/// `NativeRules.map`'s names, for the debug button
pub const NATIVE_RULES: &[&str] = &[
    "none", "display_name", "custom_name", "translated_name", "translation_key", "item_id", "potion_name", "raw_id", "creative_menu_group_index",
    "search_tab_index", "damage", "max_damage", "durability", "enchantments_score", "accumulated_count", "has_custom_name", "is_damageable",
    "component_match_nbt", "is_tag", "is_item", "component_by_nbt", "component_nbt_comparator", "potion_effect", "components_comparator",
    "enchantments_tooltip_order",
];

impl Rule {
    pub fn empty() -> Rc<Rule> {
        Rc::new(Rule { kind: Kind::None, args: Args::default() })
    }
    fn new(kind: Kind) -> Rule {
        let mut args = Args::default();
        args.define("reverse", Some(Value::Bool(false)));
        args.define("sub_rule", Some(Value::Rule(Rule::empty())));
        let words = |args: &mut Args, compare: u8| {
            args.define("blank_string", Some(Value::Match(-1)));
            args.define("string_compare", Some(Value::Compare(compare)));
            args.define("locale", Some(Value::Text("mc".into())));
            args.define("strength", Some(Value::Strength(Strength::Primary)));
            args.define("logical", Some(Value::Bool(true)));
        };
        match &kind {
            Kind::Words(w) => words(&mut args, if matches!(w, Words::TranslationKey | Words::ItemId | Words::PotionName) { 0 } else { 2 }),
            Kind::Count(c) => args.define("number_order", Some(Value::Descending(matches!(c, Count::Enchantments | Count::Accumulated)))),
            Kind::Test(t) => {
                args.define("match", Some(Value::Match(1)));
                args.define("sub_rule_match", Some(Value::Rule(Rule::empty())));
                args.define("sub_rule_not_match", Some(Value::Rule(Rule::empty())));
                if matches!(t, Test::Component | Test::Tag | Test::Item) {
                    let id = if matches!(t, Test::Item) { Some(Value::Text("ipn:none".into())) } else { None };
                    args.define("component_id", id);
                    args.define("nbt", Some(Value::Nbt(empty())));
                    args.define("allow_extra", Some(Value::Bool(true)));
                }
                if matches!(t, Test::Tag | Test::Item) {
                    args.define(if matches!(t, Test::Tag) { "tag_name" } else { "item_name" }, None);
                    args.define("require_nbt", Some(Value::Require(2)));
                }
            }
            Kind::ByNbt => {
                args.define("component_id", None);
                args.define("nbt_path", None);
                args.define("not_found", Some(Value::Match(-1)));
                words(&mut args, 2);
                args.define("number_order", Some(Value::Descending(false)));
            }
            Kind::NbtOrder => args.define("component_id", None),
            _ => {}
        }
        Rule { kind, args }
    }

    pub fn compare(&self, a: &ItemType, b: &ItemType, counts: Accumulated<'_>) -> Ordering {
        let order = self.compare_here(a, b, counts);
        if order.is_ne() {
            return if self.args.bool("reverse") { order.reverse() } else { order };
        }
        match self.args.values.get("sub_rule") {
            Some(Value::Rule(sub)) => sub.compare(a, b, counts),
            _ => Ordering::Equal,
        }
    }
    fn compare_here(&self, a: &ItemType, b: &ItemType, counts: Accumulated<'_>) -> Ordering {
        match &self.kind {
            Kind::None => Ordering::Equal,
            Kind::List(rules) => rules.iter().map(|r| r.compare(a, b, counts)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal),
            Kind::Words(words) => {
                let of = |t: &ItemType| match words {
                    Words::DisplayName => t.display_name(),
                    Words::CustomName => t.custom_name(),
                    Words::TranslatedName => t.translated_name(),
                    Words::TranslationKey => t.translation_key(),
                    Words::ItemId => t.id().to_owned(),
                    Words::PotionName => t.potion_name(),
                };
                self.compare_words(&of(a), &of(b))
            }
            Kind::Count(count) => {
                let of = |t: &ItemType| match count {
                    Count::RawId => f64::from(t.raw_id()),
                    Count::Group => f64::from(t.group_index()),
                    Count::SearchTab => f64::from(t.search_tab_index()),
                    Count::Damage => f64::from(t.damage()),
                    Count::MaxDamage => f64::from(t.max_damage()),
                    Count::Durability => f64::from(t.durability()),
                    Count::Enchantments => t.enchantments_score(),
                    Count::Accumulated => f64::from(counts(&t.ignoring_durability())),
                };
                self.compare_numbers(of(a), of(b))
            }
            Kind::Test(test) => {
                let (x, y) = (self.test(*test, a), self.test(*test, b));
                let sub = |name: &str| if let Some(Value::Rule(r)) = self.args.get(name) { r.compare(a, b, counts) } else { Ordering::Equal };
                match (x, y) {
                    (true, true) => sub("sub_rule_match"),
                    (false, false) => sub("sub_rule_not_match"),
                    _ => separate(x, self.args.sign("match")),
                }
            }
            Kind::ByNbt => self.compare_by_nbt(a, b),
            Kind::NbtOrder => {
                let id = self.args.text("component_id");
                match (item::filtered_component(a, &id), item::filtered_component(b, &id)) {
                    (Some(a), Some(b)) => item::compare_tags(&a, &b),
                    (a, b) => a.is_none().cmp(&b.is_none()),
                }
            }
            Kind::PotionEffect => item::compare_lists(&a.potion_effects(), &b.potion_effects(), |(e1, a1, d1), (e2, a2, d2)| {
                e1.cmp(e2).then(a2.cmp(a1)).then(d2.cmp(d1))
            }),
            Kind::Components => item::compare_components(a, b),
            Kind::TooltipOrder => tooltip_order(a, b),
        }
    }
    fn test(&self, test: Test, t: &ItemType) -> bool {
        let component = |missing: Option<Tag>| {
            let value = item::filtered_component(t, &self.args.text("component_id")).or(missing);
            item::match_nbt(Some(&self.args.nbt()), value.as_ref(), self.args.bool("allow_extra"))
        };
        let require = || match self.args.get("require_nbt") {
            // `tag.isEmpty` is about all components, and every item has some
            Some(Value::Require(0)) => !t.is_empty(),
            Some(Value::Require(1)) => t.is_empty(),
            _ => true,
        };
        let named = |name: &str| matches!(self.args.get(name), Some(Value::Item(m)) if m.matches(t));
        match test {
            Test::CustomName => t.has_custom_name(),
            Test::Damageable => t.is_damageable(),
            Test::Component => component(None),
            Test::Tag => require() && named("tag_name") && component(None),
            Test::Item => require() && named("item_name") && component(Some(empty())),
        }
    }
    fn compare_words(&self, a: &str, b: &str) -> Ordering {
        let (x, y) = (a.trim().is_empty(), b.trim().is_empty());
        if x != y {
            return separate(x, self.args.sign("blank_string"));
        }
        let strength = if let Some(Value::Strength(s)) = self.args.get("strength") { *s } else { Strength::Primary };
        let text = match self.args.get("string_compare") {
            Some(Value::Compare(0)) => Text::Unicode,
            Some(Value::Compare(1)) => Text::IgnoreCase,
            _ => Text::Locale(strength),
        };
        if self.args.bool("logical") { collate::logical(text, a, b) } else { text.compare(a, b) }
    }
    fn compare_numbers(&self, a: f64, b: f64) -> Ordering {
        let order = a.total_cmp(&b);
        if matches!(self.args.get("number_order"), Some(Value::Descending(true))) { order.reverse() } else { order }
    }
    fn compare_by_nbt(&self, a: &ItemType, b: &ItemType) -> Ordering {
        let id = self.args.text("component_id");
        let first = |t: &ItemType| {
            let Some(Value::Path(path)) = self.args.get("nbt_path") else { return None };
            let found = path.find(&item::filtered_component(t, &id)?);
            if found.len() > 1 {
                log::warn(format_args!("given nbt path produce more than one result. currently support only the first result"));
            }
            found.into_iter().next()
        };
        match (first(a), first(b)) {
            (None, None) => Ordering::Equal,
            (Some(a), Some(b)) => self.compare_found(&a, &b),
            (a, _) => separate(a.is_none(), self.args.sign("not_found")),
        }
    }
    fn compare_found(&self, a: &Tag, b: &Tag) -> Ordering {
        if let (Some(a), Some(b)) = (item::number(a), item::number(b)) {
            return self.compare_numbers(a, b);
        }
        if let (Tag::Compound(a), Tag::Compound(b)) = (a, b) {
            return item::compare_compounds(a, b);
        }
        if let (Some(a), Some(b)) = (item::elements(a), item::elements(b)) {
            return item::compare_lists(&a, &b, |a, b| self.compare_found(a, b));
        }
        self.compare_words(&item::as_string(a), &item::as_string(b))
    }
}
/// `match.multiplier * if (b1) -1 else 1`
fn separate(first_matches: bool, sign: i32) -> Ordering {
    (sign * if first_matches { -1 } else { 1 }).cmp(&0)
}
/// `EnchantmentsOrder` with `SpecificEnchantmentOrder`
fn tooltip_order(a: &ItemType, b: &ItemType) -> Ordering {
    let of = |t: &ItemType, id: &str| item::levels(t.get(id).as_ref());
    let (ea, eb) = (of(a, "minecraft:enchantments"), of(b, "minecraft:enchantments"));
    let (sa, sb) = (of(a, "minecraft:stored_enchantments"), of(b, "minecraft:stored_enchantments"));
    let order = native::enchantment_order();
    let compare = |a: &[(String, i32)], b: &[(String, i32)]| {
        let place = |id: &str| order.iter().position(|o| o == id).map_or(-1, |i| i as i32);
        let sorted = |l: &[(String, i32)]| {
            let mut l: Vec<_> = l.iter().map(|(id, level)| (place(id), *level)).collect();
            l.sort_by_key(|(p, _)| *p);
            l
        };
        let (x, y) = (sorted(a), sorted(b));
        let differs = x.iter().zip(&y).map(|(x, y)| x.0.cmp(&y.0).then(y.1.cmp(&x.1))).find(|o| o.is_ne());
        differs.unwrap_or_else(|| y.len().cmp(&x.len()))
    };
    let some = |l: &Option<Vec<_>>| l.as_ref().is_some_and(|l| !l.is_empty());
    if let (Some(x), Some(y)) = (&ea, &eb)
        && (some(&ea) || some(&eb))
    {
        return compare(x, y);
    }
    if let (Some(x), Some(y)) = (&sa, &sb)
        && (some(&sa) || some(&sb))
    {
        return compare(x, y);
    }
    ea.is_some().cmp(&eb.is_some()).then(sa.is_some().cmp(&sb.is_some()))
}

// ---- NbtPathArgument ----

#[derive(Clone)]
enum Step {
    Key(String, Option<Tag>),
    Root(Tag),
    Index(i32),
    All(Option<Tag>),
}
#[derive(Clone)]
struct NbtPath(Vec<Step>);
impl NbtPath {
    fn parse(text: &str) -> Option<NbtPath> {
        let mut steps = Vec::new();
        let mut rest = text;
        // the end of a `{…}`, which `parse_snbt` reads
        let block = |s: &str| -> Option<(Tag, usize)> {
            let (mut depth, mut quote) = (0, None);
            for (i, c) in s.char_indices() {
                match (quote, c) {
                    (Some(q), c) if c == q => quote = None,
                    (Some(_), _) => {}
                    (None, '"' | '\'') => quote = Some(c),
                    (None, '{') => depth += 1,
                    (None, '}') => {
                        depth -= 1;
                        if depth == 0 {
                            return Some((native::parse_snbt(&s[..=i])?, i + 1));
                        }
                    }
                    _ => {}
                }
            }
            None
        };
        while !rest.is_empty() {
            if rest.starts_with('{') {
                if !steps.is_empty() {
                    return None;
                }
                let (t, n) = block(rest)?;
                steps.push(Step::Root(t));
                rest = &rest[n..];
            } else if let Some(inner) = rest.strip_prefix('[') {
                if inner.starts_with('{') {
                    let (t, n) = block(inner)?;
                    steps.push(Step::All(Some(t)));
                    rest = inner[n..].strip_prefix(']')?;
                } else {
                    let end = inner.find(']')?;
                    steps.push(if end == 0 { Step::All(None) } else { Step::Index(inner[..end].parse().ok()?) });
                    rest = &inner[end + 1..];
                }
            } else {
                let (key, n) = if let Some(quoted) = rest.strip_prefix('"') {
                    let end = quoted.find('"')?;
                    (quoted[..end].to_owned(), end + 2)
                } else {
                    let end = rest.find([' ', '"', '\'', '[', ']', '.', '{', '}']).unwrap_or(rest.len());
                    (rest[..end].to_owned(), end)
                };
                if n == 0 {
                    return None;
                }
                rest = &rest[n..];
                let filter = if rest.starts_with('{') {
                    let (t, n) = block(rest)?;
                    rest = &rest[n..];
                    Some(t)
                } else {
                    None
                };
                steps.push(Step::Key(key, filter));
            }
            if let Some(next) = rest.strip_prefix('.') {
                rest = next;
            } else if !rest.is_empty() && !rest.starts_with('[') {
                return None;
            }
        }
        (!steps.is_empty()).then_some(NbtPath(steps))
    }
    fn find(&self, root: &Tag) -> Vec<Tag> {
        let mut now = vec![root.clone()];
        for step in &self.0 {
            let one = |t: &Tag| -> Vec<Tag> {
                let fits = |filter: &Option<Tag>, t: &Tag| filter.as_ref().is_none_or(|f| item::match_nbt(Some(f), Some(t), true));
                match step {
                    Step::Key(k, filter) => t.get(k).filter(|t| fits(filter, t)).cloned().into_iter().collect(),
                    Step::Root(f) => Some(t.clone()).filter(|t| fits(&Some(f.clone()), t)).into_iter().collect(),
                    Step::Index(i) => {
                        let l = item::elements(t).unwrap_or_default();
                        let i = if *i < 0 { l.len() as i32 + i } else { *i };
                        usize::try_from(i).ok().and_then(|i| l.get(i).cloned()).into_iter().collect()
                    }
                    Step::All(filter) => item::elements(t).unwrap_or_default().into_iter().filter(|t| fits(filter, t)).collect(),
                }
            };
            now = now.iter().flat_map(one).collect();
        }
        now
    }
}

// ---- parser ----

#[derive(Debug)]
struct SyntaxError {
    /// From 1, and from 0
    line: usize,
    pos: usize,
    message: String,
}
/// `SubRuleDefinition`
#[derive(Clone)]
struct SubRule {
    prefix: &'static str,
    name: String,
    args: Vec<(String, String)>,
}
struct Lexer<'a> {
    text: &'a str,
    at: usize,
}
impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }
    fn space(&mut self) {
        self.at += self.rest().len() - self.rest().trim_start().len();
    }
    fn eat(&mut self, s: &str) -> bool {
        let ok = self.rest().starts_with(s);
        self.at += if ok { s.len() } else { 0 };
        ok
    }
    fn id(&mut self) -> Option<&'a str> {
        let rest = self.rest();
        let n = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
        self.at += n;
        (n > 0).then(|| &rest[..n])
    }
    fn error<T>(&self, expected: &str) -> Result<T, SyntaxError> {
        let before = &self.text[..self.at];
        let found = self.rest().chars().next().map_or("<EOF>".to_owned(), String::from);
        let pos = before.chars().rev().take_while(|c| *c != '\n').count();
        Err(SyntaxError { line: before.matches('\n').count() + 1, pos, message: format!("mismatched input '{found}' expecting {expected}") })
    }
    /// The end of a `(…)`, `[…]`, `{…}` or string at the start of `s` (`COMMON`)
    fn common(s: &str) -> Option<usize> {
        let first = s.chars().next()?;
        if first == '"' || first == '\'' {
            let mut escaped = false;
            for (i, c) in s.char_indices().skip(1) {
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    c if c == first => return Some(i + 1),
                    c if (c as u32) < 0x20 => return None,
                    _ => {}
                }
            }
            return None;
        }
        let close = match first {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            _ => return None,
        };
        let mut i = 1;
        while let Some(c) = s[i..].chars().next() {
            if c == close {
                return Some(i + 1);
            }
            i += match c {
                '"' | '\'' | '(' | '[' | '{' => Self::common(&s[i..])?,
                ')' | ']' | '}' => return None,
                c => c.len_utf8(),
            };
        }
        None
    }
    fn argument(&mut self) -> Option<&'a str> {
        let rest = self.rest();
        let mut i = 0;
        while let Some(c) = rest[i..].chars().next() {
            i += match c {
                '"' | '\'' | '(' | '[' | '{' => match Self::common(&rest[i..]) {
                    Some(n) => n,
                    None => break,
                },
                ',' | ')' | ']' | '}' => break,
                c => c.len_utf8(),
            };
        }
        self.at += i;
        (i > 0).then(|| &rest[..i])
    }
}
/// `subRuleEOF`
fn parse_sub_rules(l: &mut Lexer<'_>) -> Result<Vec<SubRule>, SyntaxError> {
    let mut out = Vec::new();
    loop {
        l.space();
        if l.rest().is_empty() {
            return if out.is_empty() { l.error("{'!', '@', '::', '#', NamespacedId}") } else { Ok(out) };
        }
        let mut args: Vec<(String, String)> = Vec::new();
        if l.eat("!") {
            args.push(("reverse".into(), "true".into()));
            l.space();
        }
        let (prefix, name) = if l.rest().starts_with('@') || l.rest().starts_with("::") {
            let prefix = if l.eat("@") { "@" } else { "::" };
            l.eat("::");
            let Some(name) = l.id() else { return l.error("RuleName") };
            (prefix, name.to_owned())
        } else {
            let kind = if l.eat("#") { "tag" } else { "item" };
            l.space();
            let from = l.at;
            if l.id().is_none() {
                return l.error("NamespacedId");
            }
            let short = l.at;
            if !(l.eat(":") && l.id().is_some()) {
                l.at = short;
            }
            let id = l.text[from..l.at].to_owned();
            l.space();
            if l.rest().starts_with('{') {
                let Some(n) = Lexer::common(l.rest()) else { return l.error("NBT") };
                args.push(("require_nbt".into(), "required".into()));
                args.push(("nbt".into(), l.rest()[..n].to_owned()));
                l.at += n;
            }
            args.push((format!("{kind}_name"), id));
            ("::", format!("is_{kind}"))
        };
        l.space();
        if l.eat("(") {
            l.space();
            if !l.eat(")") {
                loop {
                    l.space();
                    let Some(parameter) = l.id() else { return l.error("Parameter") };
                    l.space();
                    if !l.eat("=") {
                        return l.error("'='");
                    }
                    let Some(value) = l.argument() else { return l.error("Argument") };
                    match args.iter_mut().find(|(p, _)| p == parameter) {
                        Some(old) => old.1 = value.trim().to_owned(),
                        None => args.push((parameter.to_owned(), value.trim().to_owned())),
                    }
                    if l.eat(")") {
                        break;
                    }
                    if !l.eat(",") {
                        return l.error("{')', ','}");
                    }
                }
            }
        }
        out.push(SubRule { prefix, name, args });
    }
}

/// `SubRuleDefinition.toRule`
fn to_rule(sub: &SubRule) -> Result<Rc<Rule>, String> {
    let identifier = format!("{}{}", sub.prefix, sub.name);
    let rule = if sub.prefix == "@" { custom_rule(&sub.name, false)? } else { native_rule(&sub.name) };
    let Some(mut rule) = rule else { return Err(format!("NoSuchElementException: rule {identifier} is broken rule or does not exist")) };
    for (parameter, text) in &sub.args {
        let Some(name) = rule.args.defaults.iter().map(|(n, _)| *n).find(|n| n == parameter) else {
            log::warn(format_args!("Rule {identifier} has no parameter {parameter}"));
            continue;
        };
        match parse_value(name, text).flatten() {
            Some(value) => drop(rule.args.values.insert(name, value)),
            None => log::warn(format_args!("Failed to parse argument '{text}' for parameter {parameter}")),
        }
    }
    let missing: Vec<&str> = rule.args.defaults.iter().filter(|(n, d)| d.is_none() && !rule.args.values.contains_key(n)).map(|(n, _)| *n).collect();
    if !missing.is_empty() {
        return Err(format!("MissingParameterException: required parameter is missing: {}", missing.join(", ")));
    }
    Ok(Rc::new(rule))
}

// ---- TemporaryRuleParser ----

thread_local! {
    static TEMPORARY: RefCell<HashMap<String, Rc<Rule>>> = RefCell::default();
}
/// The debug button's list: every parameter with what it takes, every native rule with its defaults
pub fn describe() -> String {
    const COMPARE: &str = "unicode/ignore_case/locale";
    const PARAMETERS: [(&str, &str); 19] = [
        ("reverse", "true/false"),
        ("sub_rule", "[RuleArgumentType]"),
        ("match", "first/last"),
        ("blank_string", "first/last"),
        ("string_compare", COMPARE),
        ("locale", "[StringArgumentType]"),
        ("strength", "primary/secondary/tertiary/identical"),
        ("logical", "true/false"),
        ("number_order", "ascending/descending"),
        ("sub_rule_match", "[RuleArgumentType]"),
        ("sub_rule_not_match", "[RuleArgumentType]"),
        ("nbt", "[NbtArgumentType]"),
        ("allow_extra", "true/false"),
        ("require_nbt", "required/no_nbt/not_required"),
        ("tag_name", "[TagNameArgumentType]"),
        ("item_name", "[ItemNameArgumentType]"),
        ("nbt_path", "[NbtPathArgumentType]"),
        ("not_found", "first/last"),
        ("component_id", "[IdentifierArgumentType]"),
    ];
    let mut out = String::from("Parameter:\n");
    for (name, takes) in PARAMETERS {
        out += &format!("    {name}: {takes}\n");
    }
    out += "\nNative Rules:\n";
    let shown = |value: &Option<Value>| match value {
        None | Some(Value::Item(_) | Value::Path(_)) => "null".to_owned(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Text(s)) => s.clone(),
        Some(Value::Rule(_)) => "[EmptyRule]".into(),
        Some(Value::Match(m)) => if *m == 1 { "first" } else { "last" }.into(),
        Some(Value::Compare(i)) => COMPARE.split('/').nth(usize::from(*i)).unwrap_or_default().into(),
        Some(Value::Strength(s)) => match s {
            Strength::Primary => "primary",
            Strength::Secondary => "secondary",
            Strength::Tertiary => "tertiary",
            Strength::Identical => "identical",
        }
        .into(),
        Some(Value::Descending(d)) => if *d { "descending" } else { "ascending" }.into(),
        Some(Value::Nbt(_)) => "{}".into(),
        Some(Value::Require(i)) => ["required", "no_nbt", "not_required"][usize::from(*i)].into(),
    };
    for name in NATIVE_RULES {
        out += &format!("    ::{name}");
        let args = native_rule(name).map(|r| r.args.defaults).unwrap_or_default();
        if !args.is_empty() {
            let args: Vec<_> = args.iter().map(|(k, v)| format!("{k} = {}", shown(v))).collect();
            out += &format!("\n        ({})", args.join(", "));
        }
        out += "\n";
    }
    out
}
pub fn parse_temporary(content: &str) -> Rc<Rule> {
    if let Some(rule) = TEMPORARY.with_borrow(|t| t.get(content).cloned()) {
        return rule;
    }
    let subs = match parse_sub_rules(&mut Lexer { text: content, at: 0 }) {
        Ok(subs) => subs,
        Err(e) => {
            log::warn(format_args!("Syntax error in '{content}'"));
            log::warn(format_args!("  > at: {}:{} {}", e.line, e.pos, e.message));
            return Rule::empty();
        }
    };
    match subs.iter().map(to_rule).collect::<Result<Vec<_>, _>>() {
        Ok(rules) => {
            let rule = Rc::new(Rule::new(Kind::List(rules)));
            TEMPORARY.with_borrow_mut(|t| t.insert(content.to_owned(), rule.clone()));
            rule
        }
        Err(e) => {
            log::warn(format_args!("Error in '{content}'"));
            log::warn(format_args!("  > {e}"));
            Rule::empty()
        }
    }
}

// ---- RuleFile, RuleFileRegister ----

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Lazy,
    Initializing,
    Success,
    Failed,
}
struct Definition {
    subs: Vec<SubRule>,
    status: Cell<Status>,
    rules: RefCell<Option<Vec<Rc<Rule>>>>,
}
impl Definition {
    /// `createCustomRule`
    fn create(&self) -> Result<Option<Rule>, String> {
        if self.status.get() == Status::Initializing {
            self.status.set(Status::Failed);
            return Err("SelfReferenceException: loop (?) detected".into());
        }
        if self.status.get() == Status::Lazy {
            self.status.set(Status::Initializing);
            let rules = self.subs.iter().map(to_rule).collect::<Result<Vec<_>, _>>()?;
            self.rules.replace(Some(rules));
            self.status.set(Status::Success);
        }
        Ok(self.rules.borrow().clone().map(|r| Rule::new(Kind::List(r))))
    }
}
struct RuleFile {
    name: String,
    rules: Vec<(String, Vec<Rc<Definition>>)>,
}
#[derive(Default)]
struct Register {
    files: Vec<RuleFile>,
    cached: HashMap<String, Option<Rc<Definition>>>,
}
thread_local! {
    static REGISTER: RefCell<Register> = RefCell::default();
}

/// The files with their text, the one built in first
pub fn reload(files: &[(String, String)], from_user: bool) {
    let mut parsed = Vec::new();
    for (name, content) in files {
        if from_user {
            mc::chat(&format!("Parsing custom rules file {name}"));
        }
        parsed.push(parse_file(name, content));
    }
    REGISTER.set(Register::default());
    let mut names: Vec<String> = Vec::new();
    for file in &parsed {
        for (name, _) in &file.rules {
            if names.contains(name) {
                if from_user {
                    mc::chat(&format!("Rule @{name} already defined in another file. Overriding with file {}", file.name));
                }
                log::info(format_args!("Rule @{name} overrode by file {}", file.name));
            } else {
                names.push(name.clone());
            }
        }
    }
    REGISTER.with_borrow_mut(|r| r.files = parsed);
    for name in &names {
        if !matches!(custom_rule(name, from_user), Ok(Some(_))) {
            log::debug(format_args!("rule @{name} failed to parse"));
        }
    }
    TEMPORARY.take();
}
pub fn custom_rule_or_empty(name: &str) -> Rc<Rule> {
    match custom_rule(name, false) {
        Ok(Some(rule)) => Rc::new(rule),
        _ => {
            log::warn(format_args!("Rule @{name} not found"));
            Rule::empty()
        }
    }
}
fn custom_rule(name: &str, from_user: bool) -> Result<Option<Rule>, String> {
    let known = REGISTER.with_borrow(|r| r.cached.get(name).cloned());
    let definition = known.unwrap_or_else(|| {
        let found = search(name, from_user);
        REGISTER.with_borrow_mut(|r| {
            r.cached.entry(name.to_owned()).or_insert_with(|| found.clone());
            r.files.retain(|f| !f.rules.is_empty());
        });
        found
    });
    definition.map_or(Ok(None), |d| d.create())
}
/// `RuleFinder`: the last file and the last definition in it win
fn search(name: &str, from_user: bool) -> Option<Rc<Definition>> {
    let files: Vec<String> = REGISTER.with_borrow(|r| r.files.iter().rev().map(|f| f.name.clone()).collect());
    for file in files {
        let list = REGISTER.with_borrow(|r| r.files.iter().find(|f| f.name == file)?.rules.iter().find(|(n, _)| n == name).map(|(_, l)| l.clone()));
        let Some(list) = list else { continue };
        let usable = usable(name, &file, &list, from_user);
        REGISTER.with_borrow_mut(|r| {
            if let Some(f) = r.files.iter_mut().find(|f| f.name == file) {
                f.rules.retain(|(n, _)| n != name);
            }
        });
        if usable.is_some() {
            return usable;
        }
    }
    None
}
fn usable(name: &str, file: &str, list: &[Rc<Definition>], from_user: bool) -> Option<Rc<Definition>> {
    for (i, definition) in list.iter().enumerate().rev() {
        match definition.create() {
            Ok(_) if definition.status.get() == Status::Success => return Some(definition.clone()),
            Ok(_) => log::error(format_args!("interesting rule @{name}#{} (at file {file})", i + 1)),
            Err(e) => {
                if from_user {
                    mc::chat(&format!("Failed to process Rule '@{name}'"));
                    mc::chat(&format!("  > {e}"));
                }
                log::warn(format_args!("Error in {} '@{name}' (at file {file})", ordinal(i + 1)));
                log::warn(format_args!("  > {e}"));
            }
        }
    }
    None
}
fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn parse_file(name: &str, content: &str) -> RuleFile {
    let items: BTreeSet<String> = if content.contains(['*', '?']) {
        // blocks and block entities without an item can never match one
        mc::host(|h| h.item_ids()).unwrap_or_default().iter().map(|i| i.to_string()).collect()
    } else {
        BTreeSet::new()
    };
    let lines: Vec<String> = content.lines().flat_map(|l| expand(l, &items)).collect();
    let mut rules: Vec<(String, Vec<Rc<Definition>>)> = Vec::new();
    for data in crate::indent::parse(lines.iter().map(String::as_str), name) {
        let all = data.lines();
        let text = all.iter().map(|(_, raw)| raw.as_str()).collect::<Vec<_>>().join("\n");
        let mut l = Lexer { text: &text, at: 0 };
        l.space();
        let parsed = (|| {
            if !l.eat("@") {
                return l.error("'@'");
            }
            let Some(rule) = l.id() else { return l.error("RuleName") };
            let rule = rule.to_owned();
            Ok((rule, parse_sub_rules(&mut l)?))
        })();
        match parsed {
            Ok((rule, subs)) => {
                let definition = Rc::new(Definition { subs, status: Cell::new(Status::Lazy), rules: RefCell::default() });
                match rules.iter_mut().find(|(n, _)| *n == rule) {
                    Some((_, list)) => list.push(definition),
                    None => rules.push((rule, vec![definition])),
                }
            }
            Err(e) => {
                let line = all.get(e.line - 1).map_or(-1, |(n, _)| *n);
                let at = format!("  > at: {line}:{} {}", e.pos + 1, e.message);
                mc::chat("Loading sort rules failed!");
                mc::chat(&format!("Syntax error in '{name}' ({})", data.text));
                mc::chat(&at);
                mc::chat("");
                mc::chat("For more information see logs.");
                log::warn(format_args!("Syntax error in '{name}' ({})", data.text));
                log::warn(format_args!("{at}"));
            }
        }
    }
    RuleFile { name: name.to_owned(), rules }
}

/// `processWildcards`
fn expand(line: &str, items: &BTreeSet<String>) -> Vec<String> {
    if !line.contains(['*', '?']) {
        return vec![line.to_owned()];
    }
    let words = line.trim_start_matches([' ', '\t', '!']);
    let indent = &line[..line.len() - words.len()];
    let mut all = vec![String::new()];
    for word in words.split([' ', '\t']) {
        let join = |start: &str, word: &str| if start.trim().is_empty() { word.to_owned() } else { format!("{start} {word}") };
        if word.contains(['*', '?']) {
            let pattern: Vec<char> = if word.contains(':') { word.to_owned() } else { format!("minecraft:{word}") }.chars().collect();
            let fits: Vec<&String> = items.iter().filter(|i| wildcard(&pattern, &i.chars().collect::<Vec<_>>())).collect();
            all = all.iter().flat_map(|start| fits.iter().map(move |f| join(start, f))).collect();
        } else if !word.trim().is_empty() {
            all = all.iter().map(|start| join(start, word)).collect();
        }
    }
    if all.is_empty() {
        return vec![line.replace(['*', '?'], "")];
    }
    all.iter().map(|l| format!("{indent}{l}")).collect()
}
fn wildcard(pattern: &[char], text: &[char]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some(('*', rest)) => (0..=text.len()).any(|i| wildcard(rest, &text[i..])),
        Some(('?', rest)) => !text.is_empty() && wildcard(rest, &text[1..]),
        Some((c, rest)) => text.first() == Some(c) && wildcard(rest, &text[1..]),
    }
}

pub const BUILT_IN: &str = include!("rules_text.rs");
