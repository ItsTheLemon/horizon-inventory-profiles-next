//! `ProfilesConfig` and `ProfileSwitchHandler`: sets of items for the hotbar, armour and offhand.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use crate::item::{self, ItemStack, ItemType};
use crate::json::{self, Json};
use crate::{actions, autorefill, clicker, config, loader, lock, log, mc, native, rules};
use mod_api::{Tag, Text};

const SLOTS: [(&str, usize); 14] = [
    ("HOT1", 36), ("HOT2", 37), ("HOT3", 38), ("HOT4", 39), ("HOT5", 40), ("HOT6", 41), ("HOT7", 42), ("HOT8", 43), ("HOT9", 44),
    ("FEET", 8), ("LEGS", 7), ("CHEST", 6), ("HEAD", 5), ("OFFHAND", 45),
];
fn slot_name(slot: usize) -> Option<&'static str> {
    SLOTS.iter().find(|s| s.1 == slot).map(|s| s.0)
}
fn slot_number(name: &str) -> Option<usize> {
    SLOTS.iter().find(|s| s.0 == name).map(|s| s.1)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// An id, `#tag` or pattern
    id: String,
    name: String,
    /// Component and its value; none when only its presence counts
    components: Vec<(String, Option<Tag>)>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    slot: usize,
    order: Option<String>,
    items: Vec<Item>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    active: Option<usize>,
    slots: Vec<Slot>,
}

// ---- the file ----

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            '\u{8}' => out += "\\b",
            '\u{c}' => out += "\\f",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}
impl std::fmt::Display for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", quote(&self.id))?;
        if !self.name.trim().is_empty() {
            write!(f, "({})", quote(&self.name))?;
        }
        if !self.components.is_empty() {
            let one = |(id, value): &(String, Option<Tag>)| match value {
                None => quote(id),
                Some(v) => format!("{}({})", quote(id), quote(&item::snbt(v))),
            };
            write!(f, " -> [{}]", self.components.iter().map(one).collect::<Vec<_>>().join(", "))?;
        }
        Ok(())
    }
}
fn print(profile: &Profile) -> String {
    let slots = profile.slots.iter().map(|s| {
        let mut out = slot_name(s.slot).unwrap_or("NONE").to_owned();
        if let Some(order) = &s.order {
            out += &format!(" order {}", quote(&format!("@{order}")));
        }
        s.items.iter().for_each(|i| out += &format!("\n\t\t{i}"));
        out
    });
    let active = profile.active.and_then(slot_name).map(|n| format!(" activate {n}")).unwrap_or_default();
    format!("profile {}{active}\n\t{}\n", profile.name, slots.collect::<Vec<_>>().join("\n\t"))
}
fn print_all(profiles: &[Profile]) -> String {
    profiles.iter().map(|p| print(p) + "\n").collect()
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}
impl<'a> Reader<'a> {
    fn rest(&mut self) -> &'a str {
        let rest = &self.text[self.at..];
        self.at += rest.len() - rest.trim_start().len();
        &self.text[self.at..]
    }
    fn eat(&mut self, token: &str) -> bool {
        let yes = self.rest().starts_with(token);
        if yes {
            self.at += token.len();
        }
        yes
    }
    fn word(&mut self) -> Option<&'a str> {
        let rest = self.rest();
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-').unwrap_or(rest.len());
        (end > 0).then(|| {
            self.at += end;
            &rest[..end]
        })
    }
    fn peek_word(&mut self) -> Option<&'a str> {
        self.rest();
        let at = self.at;
        let word = self.word();
        self.at = at;
        word
    }
    fn string(&mut self) -> Result<String, String> {
        let rest = self.rest();
        if !rest.starts_with('"') {
            return Err(self.wrong("a quoted text"));
        }
        let mut escaped = false;
        let end = rest.char_indices().skip(1).find(|(_, c)| {
            let end = *c == '"' && !escaped;
            escaped = *c == '\\' && !escaped;
            end
        });
        let Some((end, _)) = end else { return Err(self.wrong("the end of a text")) };
        self.at += end + 1;
        let raw = &rest[..=end];
        Ok(json::Json::parse(raw).ok().and_then(|j| if let Json::Text(t) = j { Some(t) } else { None }).unwrap_or_else(|| raw.to_owned()))
    }
    fn wrong(&self, wanted: &str) -> String {
        let before = &self.text[..self.at];
        let line = before.matches('\n').count() + 1;
        let column = before.len() - before.rfind('\n').map_or(0, |i| i + 1);
        let found = self.text[self.at..].split_whitespace().next().unwrap_or("<EOF>");
        format!("line {line}:{column} mismatched input '{found}' expecting {wanted}")
    }
}
fn snbt(text: &str) -> Option<Tag> {
    Some(native::parse_snbt(text).unwrap_or_else(|| Tag::Compound(Default::default())))
}
pub fn parse(text: &str) -> Result<Vec<Profile>, String> {
    let mut r = Reader { text, at: 0 };
    let mut out = Vec::new();
    while !r.rest().is_empty() {
        if r.word() != Some("profile") {
            return Err(r.wrong("'profile'"));
        }
        let name = r.word().ok_or_else(|| r.wrong("Id"))?.to_owned();
        let mut active = None;
        if r.peek_word() == Some("activate") {
            r.word();
            active = Some(r.word().and_then(slot_number).filter(|s| *s >= 36 && *s < 45).ok_or_else(|| r.wrong("a hotbar slot"))?);
        }
        let mut slots = Vec::new();
        while let Some(slot) = r.peek_word().and_then(slot_number) {
            r.word();
            let mut order = None;
            if r.peek_word() == Some("order") {
                r.word();
                let text = r.string()?;
                order = Some(text.strip_prefix('@').unwrap_or(&text).to_owned());
            }
            let mut items = Vec::new();
            while r.rest().starts_with('"') {
                items.push(parse_item(&mut r)?);
            }
            slots.push(Slot { slot, order, items });
        }
        out.push(Profile { name, active, slots });
    }
    Ok(out)
}
fn parse_item(r: &mut Reader<'_>) -> Result<Item, String> {
    let argument = |r: &mut Reader<'_>| -> Result<Option<String>, String> {
        if !r.eat("(") {
            return Ok(None);
        }
        let text = r.string()?;
        if r.eat(")") { Ok(Some(text)) } else { Err(r.wrong("')'")) }
    };
    let id = r.string()?;
    let id = if id.contains(['*', ':']) { id } else if let Some(tag) = id.strip_prefix('#') { format!("#minecraft:{tag}") } else { format!("minecraft:{id}") };
    let name = argument(r)?.unwrap_or_default();
    let mut components = Vec::new();
    if r.eat("->") {
        if !r.eat("[") {
            return Err(r.wrong("'['"));
        }
        loop {
            let id = r.string()?;
            let id = if id.contains(':') { id } else { format!("minecraft:{id}") };
            if !crate::components::IDS.contains(&id.as_str()) {
                log::warn(format_args!("unknown data component: {id}"));
            }
            components.push((id, argument(r)?.and_then(|t| snbt(&t))));
            if r.eat("]") {
                break;
            }
            if !r.eat(",") {
                return Err(r.wrong("{',', ']'}"));
            }
        }
    }
    if !id.contains(['*', '#']) && !mc::item_exists(&id) {
        log::warn(format_args!("unknown item id: {id}"));
    }
    Ok(Item { id, name, components })
}

// ---- the profiles ----

#[derive(Default)]
struct State {
    profiles: Vec<Profile>,
    saved: Vec<Profile>,
    target: Option<Profile>,
    active: i32,
}
thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static APPLY: Cell<bool> = const { Cell::new(false) };
}
pub fn file() -> PathBuf {
    loader::server_folder(config::PROFILES_PER_SERVER.bool()).join("profiles-V2.txt")
}
pub fn load(from_user: bool) {
    if from_user {
        mc::chat("Loading profiles...");
    }
    let mut all = Vec::new();
    if let Ok(text) = std::fs::read_to_string(file()) {
        match parse(&text) {
            Ok(found) => {
                if from_user {
                    mc::chat(&format!("Found {} profiles", found.len()));
                }
                all = found;
            }
            Err(e) => {
                log::warn(format_args!("{e}"));
                mc::chat(&format!("Loading Profile settings failed: {e}"));
            }
        }
    }
    if from_user {
        mc::chat("");
    }
    let (saved, profiles) = all.into_iter().partition(|p: &Profile| p.name.to_uppercase() == "SAVED");
    let active = active_name();
    STATE.set(State { profiles, saved, target: None, active: -1 });
    if let Some(name) = active {
        switch_to(&name);
        APPLY.set(false);
    }
}
fn save() {
    let text = STATE.with_borrow(|s| format!("{}\n\n\n\n{}", print_all(&s.profiles), print_all(&s.saved)));
    if let Err(e) = std::fs::write(file(), text) {
        log::error(format_args!("Failed to write file {}: {e}", file().display()));
    }
}
/// Opens in the text editor, from the config screen
pub fn existing_file() -> Option<PathBuf> {
    Some(file()).filter(|f| f.exists())
}
pub fn active_name() -> Option<String> {
    STATE.with_borrow(|s| s.target.as_ref().map(|p| p.name.clone()))
}
fn switch_to(name: &str) {
    STATE.with_borrow_mut(|s| {
        if let Some(i) = s.profiles.iter().position(|p| p.name == name) {
            s.active = i as i32;
            s.target = Some(s.profiles[i].clone());
            APPLY.set(true);
        }
    });
}
/// The next profile, or the one before
pub fn step(by: i32) {
    STATE.with_borrow_mut(|s| {
        let count = s.profiles.len() as i32;
        if count == 0 {
            return;
        }
        let i = s.active + by;
        s.active = if i < 0 { count - 1 } else if i >= count { 0 } else { i };
        s.target = Some(s.profiles[s.active as usize].clone());
        APPLY.set(true);
    });
}
pub fn next() {
    step(-1);
}
pub fn previous() {
    step(1);
}
pub fn apply_current() {
    APPLY.set(STATE.with_borrow(|s| s.target.is_some()));
}
fn may_apply() -> bool {
    let screen = mc::screen();
    screen.serial.is_none() || (screen.id == "inventory" && mc::container().is_some_and(|m| m.kind == "inventory"))
}
pub fn tick() {
    if APPLY.get() && may_apply() {
        APPLY.set(false);
        if let Some(profile) = STATE.with_borrow(|s| s.target.clone()) {
            apply(&profile);
        }
    }
}
fn apply(profile: &Profile) {
    if config::ENABLE_PROFILES_ANNOUNCEMENT.bool() {
        mc::action_bar(Text::literal(&profile.name));
    }
    let mut sources: Vec<usize> = (9..46).chain(5..9).collect();
    for slot in &profile.slots {
        if find_and_swap(slot, &sources) {
            sources.retain(|s| *s != slot.slot);
        }
    }
    lock::init_keeper();
    if let Some(active) = profile.active {
        mc::select_slot(active - 36);
    }
}
fn find_and_swap(slot: &Slot, sources: &[usize]) -> bool {
    if !slot.items.is_empty() {
        let found = slot.items.iter().find_map(|i| best(i, slot.order.as_deref(), sources));
        if let Some(from) = found.filter(|f| *f != slot.slot) {
            swap(slot.slot, from);
        }
        return found.is_some();
    }
    let empty = |i: &usize| lock::player_stack(*i).is_empty();
    let mut targets: Vec<usize> = if config::ENABLE_LOCK_SLOTS.bool() && lock::multiplayer() {
        let (locked, free) = lock::empty_slots();
        if locked.is_empty() { free } else { locked }
    } else {
        (9..46).chain(5..9).filter(empty).collect()
    };
    if targets.iter().any(|t| !(36..45).contains(t)) {
        targets.retain(|t| !(36..45).contains(t));
    }
    let Some(to) = targets.into_iter().find(empty) else { return false };
    swap(slot.slot, to);
    true
}
fn swap(to: usize, from: usize) {
    autorefill::profile_swapped(to);
    actions::clean_cursor();
    let (to, from) = (to as i32, from as i32);
    if (36..45).contains(&to) {
        clicker::swap(from, to - 36);
    } else {
        clicker::left(from);
        clicker::left(to);
        if !mc::cursor_stack().is_empty() {
            clicker::left(from);
        }
    }
}
fn best(item: &Item, order: Option<&str>, sources: &[usize]) -> Option<usize> {
    let rule = rules::custom_rule_or_empty(order.unwrap_or("auto_refill_best"));
    let mut all: Vec<(usize, ItemStack)> = sources.iter().map(|i| (*i, lock::player_stack(*i))).filter(|(_, s)| !s.is_empty() && matches(item, &s.item)).collect();
    all.sort_by(|a, b| rule.compare(&a.1.item, &b.1.item, &|_| 0));
    all.last().map(|(i, _)| *i)
}
fn matches(wanted: &Item, item: &ItemType) -> bool {
    let id = match wanted.id.strip_prefix('#') {
        Some(tag) => mc::in_tag(item, tag),
        None if wanted.id.contains('*') => lock::wildcard(&wanted.id, item.id()),
        None => wanted.id == item.id(),
    };
    id && (wanted.name.trim().is_empty() || wanted.name == item.custom_name()) && wanted.components.iter().all(|(id, value)| component(id, value.as_ref(), item))
}
fn component(id: &str, wanted: Option<&Tag>, item: &ItemType) -> bool {
    if !crate::components::IDS.contains(&id) {
        return false;
    }
    let has = item.get(id);
    let Some(wanted) = wanted else { return has.is_some() };
    let full = |id: String| if id.contains(':') { id } else { format!("minecraft:{id}") };
    let list = item::elements(wanted).map(|l| l.iter().map(|t| full(item::as_string(t))).collect::<Vec<_>>());
    if let (true, Some(list)) = (id.ends_with("enchantments"), &list)
        && let Some(levels) = item::levels(has.as_ref())
    {
        return list.iter().all(|e| levels.iter().any(|(l, _)| l == e));
    }
    if id == "minecraft:potion_contents"
        && has.is_some()
        && let Some(list) = list.or_else(|| item::text(wanted).map(|t| vec![full(t)]))
    {
        let potion = item.potion_id();
        return potion.is_some_and(|p| list.contains(&p));
    }
    let has = has.unwrap_or_else(|| Tag::Compound(Default::default()));
    item::compare_tags(wanted, &has).is_eq()
}
/// `createProfileFromCurrentState`
fn current() -> Profile {
    let mut slots = Vec::new();
    for slot in (9..46).chain(5..9).filter(|s| slot_name(*s).is_some()) {
        let stack = lock::player_stack(slot);
        if stack.is_empty() {
            continue;
        }
        let item = &stack.item;
        let changed = item.patch().map(|p| p.keys().map(|k| k.to_string_lossy().to_string()).collect::<Vec<_>>()).unwrap_or_default();
        let components = changed.iter().filter(|k| !k.starts_with('!')).filter_map(|k| Some((k.clone(), Some(item::filtered_component(item, k)?))));
        let name = if config::INCLUDE_CUSTOM_NAME.bool() { item.custom_name() } else { String::new() };
        slots.push(Slot { slot, order: None, items: vec![Item { id: item.id().to_owned(), name, components: components.collect() }] });
    }
    Profile { name: "Saved".into(), active: Some(mc::selected_slot() + 36), slots }
}
pub fn on_input() -> bool {
    if !config::ENABLE_PROFILES.bool() || !mc::in_game() || !may_apply() {
        return false;
    }
    if config::APPLY_PROFILE.activated() {
        apply_current();
        return true;
    }
    if config::NEXT_PROFILE.activated() {
        next();
        return true;
    }
    if config::PREV_PROFILE.activated() {
        previous();
        return true;
    }
    let quick = [
        (config::PROFILE_1, config::QUICK_SLOT_1_PROFILE),
        (config::PROFILE_2, config::QUICK_SLOT_2_PROFILE),
        (config::PROFILE_3, config::QUICK_SLOT_3_PROFILE),
        (config::PROFILE_4, config::QUICK_SLOT_4_PROFILE),
        (config::PROFILE_5, config::QUICK_SLOT_5_PROFILE),
        (config::PROFILE_6, config::QUICK_SLOT_6_PROFILE),
        (config::PROFILE_7, config::QUICK_SLOT_7_PROFILE),
        (config::PROFILE_8, config::QUICK_SLOT_8_PROFILE),
        (config::PROFILE_9, config::QUICK_SLOT_9_PROFILE),
        (config::PROFILE_10, config::QUICK_SLOT_10_PROFILE),
    ];
    if let Some((_, name)) = quick.iter().find(|(key, name)| name.is_modified() && key.activated()) {
        switch_to(&name.text());
        return true;
    }
    if config::SAVE_AS_PROFILE.activated() {
        STATE.with_borrow_mut(|s| s.saved.push(current()));
        save();
        mc::chat(&mc::translate("inventoryprofiles.profiles.created_new_saved"));
        return true;
    }
    false
}
