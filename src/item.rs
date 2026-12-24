//! `ItemType`, `ItemStack` with their extensions, and the comparisons of `ComponentUtils` and `NbtUtils`.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

use mod_api::{Compound, ItemKey, ItemStack as HostStack, Tag};

use crate::config;
use crate::{log, mc, native};

struct Inner {
    item: ItemKey,
    id: String,
    /// One of it, with its components
    stack: HostStack,
    damageable: bool,
    max_count: i32,
}

/// An item with its components; `None`: air. Clones share the flag, as references do in the original.
#[derive(Clone, Default)]
pub struct ItemType {
    inner: Option<Rc<Inner>>,
    ignore_durability: Rc<Cell<bool>>,
}

pub const DAMAGE: &str = "minecraft:damage";

impl ItemType {
    pub fn from_host(stack: &HostStack) -> ItemType {
        let mut one = stack.clone();
        let _ = one.set_count(1);
        let inner = mc::host(|h| {
            let id = stack.item().id(h);
            // `getMaxStackSize`, with the component's own value
            let max_count = component(h, &one, "minecraft:max_stack_size").as_ref().and_then(number).unwrap_or(1.0) as i32;
            let has = |c: &str| component(h, &one, c).is_some();
            let damageable = has("minecraft:max_damage") && !has("minecraft:unbreakable") && has(DAMAGE);
            Inner { item: stack.item(), id, stack: one.clone(), damageable, max_count }
        });
        ItemType { inner: inner.map(Rc::new), ignore_durability: Rc::default() }
    }
    pub fn is_empty(&self) -> bool {
        self.inner.is_none()
    }
    pub fn host_stack(&self) -> Option<&HostStack> {
        self.inner.as_ref().map(|i| &i.stack)
    }
    pub fn item(&self) -> Option<ItemKey> {
        self.inner.as_ref().map(|i| i.item)
    }
    /// `copy(ignoreDurability = true)`
    pub fn ignoring_durability(&self) -> ItemType {
        ItemType { inner: self.inner.clone(), ignore_durability: Rc::new(Cell::new(true)) }
    }
    pub fn set_ignore_durability(&self, on: bool) {
        self.ignore_durability.set(on);
    }
    pub fn max_count(&self) -> i32 {
        self.inner.as_ref().map_or(64, |i| i.max_count)
    }
    pub fn id(&self) -> &str {
        self.inner.as_ref().map_or("minecraft:air", |i| &i.id)
    }
    /// The changed components
    pub fn patch(&self) -> Option<&Compound> {
        self.inner.as_ref()?.stack.components().map(|c| c.as_nbt())
    }
    /// `tag.get(component)`
    pub fn get(&self, id: &str) -> Option<Tag> {
        let stack = self.host_stack()?;
        mc::host(|h| component(h, stack, id)).flatten()
    }
    fn uses_durability(&self) -> bool {
        !self.ignore_durability.get() || !self.inner.as_ref().is_some_and(|i| i.damageable)
    }
    /// `hashCode` of both the same, as far as a hash map sees it
    fn same_hash(&self, other: &ItemType) -> bool {
        match (&self.inner, &other.inner) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.item == b.item
                    && match (self.uses_durability(), other.uses_durability()) {
                        (true, true) => same_patch(self.patch(), other.patch(), false),
                        (false, false) => true,
                        _ => false,
                    }
            }
            _ => false,
        }
    }
    /// The same key in a hash map
    pub fn same_key(&self, other: &ItemType) -> bool {
        self.same_hash(other) && self == other
    }

    pub fn is_damageable(&self) -> bool {
        self.inner.as_ref().is_some_and(|i| i.damageable)
    }
    pub fn max_damage(&self) -> i32 {
        self.get("minecraft:max_damage").as_ref().and_then(number).unwrap_or(0.0) as i32
    }
    pub fn damage(&self) -> i32 {
        let damage = self.get(DAMAGE).as_ref().and_then(number).unwrap_or(0.0) as i32;
        damage.clamp(0, self.max_damage())
    }
    /// -1 without durability
    pub fn durability(&self) -> i32 {
        if self.is_damageable() { self.max_damage() - self.damage() } else { -1 }
    }
    pub fn has_custom_name(&self) -> bool {
        self.get("minecraft:custom_name").is_some()
    }
    /// `getDisplayName`: the hover name in brackets
    pub fn display_name(&self) -> String {
        format!("[{}]", self.hover_name())
    }
    pub fn hover_name(&self) -> String {
        let Some(stack) = self.host_stack() else { return mc::translate("block.minecraft.air") };
        mc::host(|h| h.hover_name(stack)).unwrap_or_default()
    }
    pub fn custom_name(&self) -> String {
        if self.has_custom_name() { self.display_name() } else { String::new() }
    }
    pub fn translation_key(&self) -> String {
        let id = self.id();
        let (space, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let path = path.replace('/', ".");
        let block = format!("block.{space}.{path}");
        let item = format!("item.{space}.{path}");
        if mc::host(|h| h.translate(&item)).flatten().is_none() && mc::host(|h| h.translate(&block)).flatten().is_some() { block } else { item }
    }
    pub fn translated_name(&self) -> String {
        mc::translate(&self.translation_key())
    }
    pub fn custom_or_translated_name(&self) -> String {
        if self.has_custom_name() { self.display_name() } else { self.translated_name() }
    }
    pub fn is_shulker(&self) -> bool {
        self.id().ends_with("shulker_box")
    }
    pub fn is_bundle(&self) -> bool {
        self.get("minecraft:bundle_contents").is_some()
    }
    pub fn is_filled_bundle(&self) -> bool {
        matches!(self.get("minecraft:bundle_contents"), Some(Tag::List(l)) if !l.is_empty())
    }
    pub fn is_food(&self) -> bool {
        self.get("minecraft:food").is_some()
    }
    /// The slot of `minecraft:equippable`
    pub fn equipment_slot(&self) -> Option<String> {
        text(self.get("minecraft:equippable")?.get("slot")?)
    }
    pub fn raw_id(&self) -> i32 {
        thread_local!(static IDS: RefCell<HashMap<String, i32>> = RefCell::default());
        IDS.with_borrow_mut(|ids| {
            if ids.is_empty() {
                let all = mc::host(|h| h.item_ids()).unwrap_or_default();
                ids.extend(all.iter().enumerate().map(|(i, id)| (id.to_string(), i as i32)));
            }
            ids.get(self.id()).copied().unwrap_or(-1)
        })
    }
    /// `EnchantmentHelper.getEnchantmentsForCrafting` scored
    pub fn enchantments_score(&self) -> f64 {
        let book = self.id() == "minecraft:enchanted_book";
        score(&levels(self.get(if book { "minecraft:stored_enchantments" } else { "minecraft:enchantments" }).as_ref()).unwrap_or_default())
    }
    /// `minecraft:` and the name of the potion
    pub fn potion_id(&self) -> Option<String> {
        self.get("minecraft:potion_contents").and_then(|p| potion_id(&p)).map(|p| if p.contains(':') { p } else { format!("minecraft:{p}") })
    }
    /// The potion's own name
    pub fn potion_name(&self) -> String {
        let potion = self.get("minecraft:potion_contents").and_then(|p| potion_id(&p));
        let name = potion.map(|p| p.split_once(':').map_or(p.clone(), |(_, n)| n.to_owned())).unwrap_or_default();
        name.strip_prefix("long_").or_else(|| name.strip_prefix("strong_")).unwrap_or(&name).to_owned()
    }
    /// Effect, amplifier, duration
    pub fn potion_effects(&self) -> Vec<(String, i32, i32)> {
        self.get("minecraft:potion_contents").map(|p| native::potion_effects(&p)).unwrap_or_default()
    }
}
impl PartialEq for ItemType {
    fn eq(&self, other: &ItemType) -> bool {
        match (&self.inner, &other.inner) {
            (None, None) => true,
            (Some(a), Some(b)) => a.item == b.item && same_patch(self.patch(), other.patch(), !self.uses_durability()),
            _ => false,
        }
    }
}
impl std::fmt::Debug for ItemType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id())
    }
}
fn same_patch(a: Option<&Compound>, b: Option<&Compound>, ignore_damage: bool) -> bool {
    let skip = |k: &str| ignore_damage && (k == DAMAGE || k == "!minecraft:damage");
    let list = |c: Option<&'_ Compound>| -> Vec<(String, Tag)> {
        c.into_iter().flatten().map(|(k, v)| (k.to_string_lossy(), v.clone())).filter(|(k, _)| !skip(k)).collect()
    };
    if !ignore_damage {
        let none = Compound::new();
        return a.unwrap_or(&none) == b.unwrap_or(&none);
    }
    list(a) == list(b)
}

/// The value of a component: the stack's own, else the item's.
fn component(h: &dyn mod_api::ClientHost, stack: &HostStack, id: &str) -> Option<Tag> {
    if let Some(patch) = stack.components().map(|c| c.as_nbt()) {
        if let Some(value) = patch.get(&id.into()) {
            return Some(value.clone());
        }
        if patch.contains_key(&format!("!{id}").as_str().into()) {
            return None;
        }
    }
    h.item_default_component(stack.item(), id)
}

// ---- ItemStack ----

#[derive(Clone, Debug)]
pub struct ItemStack {
    pub item: ItemType,
    pub count: i32,
}
impl Default for ItemStack {
    fn default() -> Self {
        ItemStack::EMPTY()
    }
}
impl PartialEq for ItemStack {
    fn eq(&self, other: &ItemStack) -> bool {
        (self.is_empty() && other.is_empty()) || (self.item == other.item && self.count == other.count)
    }
}
#[allow(non_snake_case)]
impl ItemStack {
    pub fn EMPTY() -> ItemStack {
        ItemStack { item: ItemType::default(), count: 0 }
    }
    pub fn new(item: ItemType, count: i32) -> ItemStack {
        ItemStack { item, count }
    }
    pub fn from_host(stack: Option<&HostStack>) -> ItemStack {
        stack.filter(|s| s.count() > 0).map_or_else(ItemStack::EMPTY, |s| ItemStack::new(ItemType::from_host(s), s.count() as i32))
    }
    pub fn is_empty(&self) -> bool {
        self.item.is_empty() || self.count <= 0
    }
    pub fn is_full(&self) -> bool {
        self.count >= self.item.max_count()
    }
    pub fn overstacked(&self) -> bool {
        self.count > self.item.max_count()
    }
    pub fn room(&self) -> i32 {
        self.item.max_count() - self.count
    }
    pub fn stackable_with(&self, b: &ItemStack) -> bool {
        self.item.max_count() > 1 && self.item == b.item || self.is_empty() || b.is_empty()
    }
    pub fn set_empty(&mut self) {
        *self = ItemStack::EMPTY();
    }
    fn normalize(&mut self) {
        if self.is_empty() {
            self.set_empty();
        }
    }
    pub fn transfer_to(&mut self, another: &mut ItemStack) {
        self.transfer_n_to(another, self.count);
    }
    pub fn transfer_n_to(&mut self, another: &mut ItemStack, n: i32) {
        if !self.stackable_with(another) || (self.overstacked() && !another.is_empty()) || self.is_empty() {
            return;
        }
        if another.is_empty() {
            another.item = self.item.clone();
            another.count = 0;
        }
        let count = if self.overstacked() { self.count } else { n.min(self.count.min(another.room())).max(0) };
        if count == 0 {
            return;
        }
        self.count -= count;
        another.count += count;
        self.normalize();
        another.normalize();
    }
    /// For an odd count the cursor gets more
    pub fn split_half_to(&mut self, cursor: &mut ItemStack) {
        self.transfer_n_to(cursor, self.count - self.count / 2);
    }
}

// ---- NbtUtils ----

pub fn number(t: &Tag) -> Option<f64> {
    Some(match t {
        Tag::Byte(v) => f64::from(*v),
        Tag::Short(v) => f64::from(*v),
        Tag::Int(v) => f64::from(*v),
        Tag::Long(v) => *v as f64,
        Tag::Float(v) => f64::from(f32::from_bits(*v)),
        Tag::Double(v) => f64::from_bits(*v),
        _ => return None,
    })
}
pub fn text(t: &Tag) -> Option<String> {
    if let Tag::String(s) = t { Some(s.to_string_lossy()) } else { None }
}
/// The elements of a list or an array
pub fn elements(t: &Tag) -> Option<Vec<Tag>> {
    Some(match t {
        Tag::List(l) => l.clone(),
        Tag::ByteArray(a) => a.iter().map(|v| Tag::Byte(*v as i8)).collect(),
        Tag::IntArray(a) => a.iter().map(|v| Tag::Int(*v)).collect(),
        Tag::LongArray(a) => a.iter().map(|v| Tag::Long(*v)).collect(),
        _ => return None,
    })
}
/// `Tag.toString`; a string without quotes (`asString`)
pub fn as_string(t: &Tag) -> String {
    text(t).unwrap_or_else(|| snbt(t))
}
pub fn snbt(t: &Tag) -> String {
    let float = |v: f64, suffix: &str| if v == v.trunc() && v.abs() < 1e7 { format!("{v:.1}{suffix}") } else { format!("{v}{suffix}") };
    let join = |items: Vec<String>| items.join(",");
    match t {
        Tag::End => String::new(),
        Tag::Byte(v) => format!("{v}b"),
        Tag::Short(v) => format!("{v}s"),
        Tag::Int(v) => v.to_string(),
        Tag::Long(v) => format!("{v}L"),
        Tag::Float(v) => {
            let v = f32::from_bits(*v);
            if v == v.trunc() && v.abs() < 1e7 { format!("{v:.1}f") } else { format!("{v}f") }
        }
        Tag::Double(v) => float(f64::from_bits(*v), "d"),
        Tag::String(s) => quote(&s.to_string_lossy()),
        Tag::ByteArray(a) => format!("[B;{}]", join(a.iter().map(|v| format!("{}B", *v as i8)).collect())),
        Tag::IntArray(a) => format!("[I;{}]", join(a.iter().map(i32::to_string).collect())),
        Tag::LongArray(a) => format!("[L;{}]", join(a.iter().map(|v| format!("{v}L")).collect())),
        Tag::List(l) => format!("[{}]", join(l.iter().map(snbt).collect())),
        Tag::Compound(c) => {
            let key = |k: &str| if !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b)) { k.to_owned() } else { quote(k) };
            format!("{{{}}}", join(c.iter().map(|(k, v)| format!("{}:{}", key(&k.to_string_lossy()), snbt(v))).collect()))
        }
    }
}
fn quote(s: &str) -> String {
    let q = if s.contains('"') && !s.contains('\'') { '\'' } else { '"' };
    let mut out = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}
/// Kotlin's `List.compareTo` of the mod: the first difference, else the shorter first
pub fn compare_lists<T>(a: &[T], b: &[T], compare: impl Fn(&T, &T) -> Ordering) -> Ordering {
    a.iter().zip(b).map(|(a, b)| compare(a, b)).find(|o| o.is_ne()).unwrap_or_else(|| a.len().cmp(&b.len()))
}
pub fn compare_compounds(a: &Compound, b: &Compound) -> Ordering {
    let (a, b): (Vec<_>, Vec<_>) = (a.iter().collect(), b.iter().collect());
    compare_lists(&a, &b, |(k1, t1), (k2, t2)| k1.cmp(k2).then_with(|| compare_tags(t1, t2)))
}
pub fn compare_tags(a: &Tag, b: &Tag) -> Ordering {
    if let (Some(a), Some(b)) = (number(a), number(b)) {
        return a.total_cmp(&b);
    }
    if let (Tag::Compound(a), Tag::Compound(b)) = (a, b) {
        return compare_compounds(a, b);
    }
    if let (Some(a), Some(b)) = (elements(a), elements(b)) {
        return compare_lists(&a, &b, compare_tags);
    }
    let bare = |s: String| s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).map(str::to_owned).unwrap_or(s);
    match (text(a), text(b)) {
        (Some(a), Some(b)) => bare(a).cmp(&bare(b)),
        _ => as_string(a).cmp(&as_string(b)),
    }
}
/// `matchNbt`, `matchNbtNoExtra`: `b` holds what `a` asks for
pub fn match_nbt(a: Option<&Tag>, b: Option<&Tag>, extra: bool) -> bool {
    let Some(a) = a else { return true };
    let Some(b) = b else { return false };
    if let (Some(a), Some(b)) = (number(a), number(b)) {
        return a == b;
    }
    if let (Some(a), Some(b)) = (text(a), text(b)) {
        return a == b;
    }
    if let (Some(a), Some(b)) = (elements(a), elements(b)) {
        return if extra { a.iter().all(|x| b.contains(x)) } else { a.len() == b.len() && b.iter().all(|x| a.contains(x)) };
    }
    match (a, b) {
        (Tag::Compound(a), Tag::Compound(b)) if !extra => a == b,
        (Tag::Compound(x), Tag::Compound(y)) => (x.is_empty() && y.is_empty()) || (!y.is_empty() && holds(a, b)),
        _ => false,
    }
}
/// Minecraft's `NbtUtils.compareNbt(a, b, true)`
fn holds(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Compound(a), Tag::Compound(b)) => a.iter().all(|(k, v)| b.get(k).is_some_and(|w| holds(v, w))),
        (Tag::List(a), Tag::List(b)) => (a.is_empty() && b.is_empty()) || (!a.is_empty() && b.len() >= a.len() && a.iter().all(|x| b.iter().any(|y| holds(x, y)))),
        _ => a == b,
    }
}

// ---- ComponentUtils ----

/// Enchantments with their levels, in the component's order
pub fn levels(t: Option<&Tag>) -> Option<Vec<(String, i32)>> {
    let Tag::Compound(c) = t? else { return Some(Vec::new()) };
    Some(c.iter().map(|(k, v)| (k.to_string_lossy(), number(v).unwrap_or(0.0) as i32)).collect())
}
fn score(levels: &[(String, i32)]) -> f64 {
    let all = mc::host(|h| h.enchantments()).unwrap_or_default();
    let one = |(id, level): &(String, i32)| {
        let info = all.iter().find(|e| e.id == *id);
        if info.is_some_and(|i| i.curse) { -0.001 } else { f64::from(*level) / f64::from(info.map_or(1, |i| i.max_level)) }
    };
    levels.iter().map(one).sum()
}
fn potion_id(contents: &Tag) -> Option<String> {
    text(contents).or_else(|| contents.get("potion").and_then(text))
}
fn potion_score(contents: &Tag) -> f64 {
    let one = |(effect, amplifier, duration): &(String, i32, i32)| {
        let mut res = native::effect_category(effect) * 5.0;
        res += f64::from(*duration / 20) / 1000.0;
        res += f64::from(*amplifier) * 5.0;
        res += if *duration == -1 { 5.0 } else { 0.0 };
        -res
    };
    native::potion_effects(contents).iter().map(one).sum()
}
/// `ComponentContents.toString`, as far as an order needs it
fn text_contents(t: &Tag) -> String {
    match t {
        Tag::String(s) => format!("literal{{{}}}", s.to_string_lossy()),
        Tag::List(l) => l.first().map(text_contents).unwrap_or_default(),
        t => {
            if let Some(key) = t.get("translate").and_then(text) {
                let args = t.get("with").and_then(elements).unwrap_or_default();
                return format!("translation{{key='{key}', args=[{}]}}", args.iter().map(as_string).collect::<Vec<_>>().join(", "));
            }
            t.get("text").and_then(text).map_or_else(|| snbt(t), |s| format!("literal{{{s}}}"))
        }
    }
}
fn siblings(t: &Tag) -> Vec<Tag> {
    match t {
        Tag::List(l) => l.iter().skip(1).cloned().collect(),
        t => t.get("extra").and_then(elements).unwrap_or_default(),
    }
}
fn compare_text(a: &Tag, b: &Tag) -> Ordering {
    let (sa, sb) = (siblings(a), siblings(b));
    text_contents(a).cmp(&text_contents(b)).then(sa.len().cmp(&sb.len())).then_with(|| compare_lists(&sa, &sb, compare_text))
}
/// Enums are compared by their place, not their name.
const ORDERS: &[&[&str]] = &[
    &["common", "uncommon", "rare", "epic"],
    &[
        "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
    ],
];
fn compare_plain(a: &Tag, b: &Tag) -> Ordering {
    if let (Some(a), Some(b)) = (number(a), number(b)) {
        return a.total_cmp(&b);
    }
    let (Some(a), Some(b)) = (text(a), text(b)) else { return Ordering::Equal };
    let place = |s: &str| ORDERS.iter().enumerate().find_map(|(o, names)| Some((o, names.iter().position(|n| *n == s)?)));
    match (place(&a), place(&b)) {
        (Some(a), Some(b)) if a.0 == b.0 => a.1.cmp(&b.1),
        _ => a.cmp(&b),
    }
}
/// The stacks of `minecraft:charged_projectiles`
fn projectiles(t: &Tag) -> Vec<ItemType> {
    let one = |t: &Tag| {
        let Tag::Compound(c) = t else { return None };
        mc::host(|h| HostStack::from_nbt(h, c)).flatten().map(|s| ItemType::from_host(&s))
    };
    let mut all: Vec<_> = elements(t).unwrap_or_default().iter().filter_map(one).collect();
    all.sort_by(compare_types);
    all
}
fn compare_types(a: &ItemType, b: &ItemType) -> Ordering {
    a.id().cmp(b.id()).then_with(|| compare_components(a, b))
}
fn compare_component(id: &str, a: &Tag, b: &Tag) -> Ordering {
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "block_entity_data" | "entity_data" | "custom_data" | "bucket_entity_data" => match (a, b) {
            (Tag::Compound(a), Tag::Compound(b)) => {
                let without = |c: &Compound| c.iter().filter(|(k, _)| k.to_string_lossy() != "id" || !id.ends_with("entity_data")).map(|(k, v)| (k.clone(), v.clone())).collect();
                compare_compounds(&without(a), &without(b))
            }
            _ => compare_tags(a, b),
        },
        "custom_name" | "item_name" => compare_text(a, b),
        "dyed_color" => {
            let rgb = |t: &Tag| number(t).or_else(|| t.get("rgb").and_then(number)).unwrap_or(0.0);
            rgb(a).total_cmp(&rgb(b))
        }
        "charged_projectiles" => {
            let (a, b) = (projectiles(a), projectiles(b));
            b.len().cmp(&a.len()).then_with(|| compare_lists(&a, &b, compare_types))
        }
        "enchantments" => {
            let of = |t: &Tag| -score(&levels(Some(t)).unwrap_or_default());
            of(a).total_cmp(&of(b))
        }
        "potion_contents" => potion_score(a).total_cmp(&potion_score(b)),
        _ => compare_plain(a, b),
    }
}
/// `ComponentUtils.compareComponents`: the components both have, by name, then the number of components
pub fn compare_components(a: &ItemType, b: &ItemType) -> Ordering {
    let same_item = a.item() == b.item();
    let mut ids: Vec<String> = [a, b].iter().filter_map(|t| t.patch()).flat_map(|p| p.keys().map(|k| k.to_string_lossy())).collect();
    if !same_item {
        ids.extend(crate::components::IDS.iter().map(|s| (*s).to_owned()));
    }
    for id in &mut ids {
        if let Some(removed) = id.strip_prefix('!') {
            *id = removed.to_owned();
        }
    }
    ids.sort();
    ids.dedup();
    let (mut count_a, mut count_b) = (0, 0);
    for id in &ids {
        let (x, y) = (a.get(id), b.get(id));
        count_a += i32::from(x.is_some());
        count_b += i32::from(y.is_some());
        if let (Some(x), Some(y)) = (x, y)
            && x != y
        {
            let order = compare_component(id, &x, &y);
            if order.is_ne() {
                return order;
            }
        }
    }
    count_a.cmp(&count_b)
}
/// `toFilteredNbtOrNull`
pub fn filtered_component(t: &ItemType, id: &str) -> Option<Tag> {
    let value = t.get(id)?;
    match id {
        "minecraft:enchantments" => Some(Tag::List(levels(Some(&value))?.into_iter().map(|(k, _)| Tag::String(k.as_str().into())).collect())),
        "minecraft:damage" | "minecraft:custom_name" => None,
        _ => Some(value),
    }
}

// ---- the creative tabs ----

thread_local! {
    /// Item ids in the search tab, and per tab the items it has in their plain form
    static CATALOG: RefCell<Option<Catalog>> = const { RefCell::new(None) };
}
struct Catalog {
    search: HashMap<ItemKey, i32>,
    /// Translation key of the name, items
    tabs: Vec<(String, std::collections::HashSet<ItemKey>)>,
}
/// After a resource reload, a new world or a changed option.
pub fn forget_catalog() {
    CATALOG.set(None);
}
/// The category tabs in the order of the screen (row, column), which is `allTabs`' order too
const TABS: &[(&str, &str)] = &[
    ("building_blocks", "itemGroup.buildingBlocks"),
    ("colored_blocks", "itemGroup.coloredBlocks"),
    ("natural_blocks", "itemGroup.natural"),
    ("functional_blocks", "itemGroup.functional"),
    ("redstone_blocks", "itemGroup.redstone"),
    ("tools_and_utilities", "itemGroup.tools"),
    ("combat", "itemGroup.combat"),
    ("food_and_drinks", "itemGroup.foodAndDrink"),
    ("ingredients", "itemGroup.ingredients"),
    ("spawn_eggs", "itemGroup.spawnEggs"),
    ("op_blocks", "itemGroup.op"),
];
fn catalog<R>(f: impl FnOnce(&Catalog) -> R) -> R {
    CATALOG.with_borrow_mut(|c| {
        f(c.get_or_insert_with(|| {
            let tabs = mc::host(|h| h.creative_tabs().ok()).flatten();
            let mut search = HashMap::new();
            let tab = |id: &str| tabs.as_ref().and_then(|t| t.tabs.iter().find(|t| t.id.to_string() == format!("minecraft:{id}")));
            for (i, stack) in tab("search").map(|t| &t.display_items[..]).unwrap_or_default().iter().enumerate() {
                search.entry(stack.item()).or_insert(i as i32);
            }
            let plain = |s: &&HostStack| s.components().is_none_or(|c| c.as_nbt().is_empty());
            let of = |id: &str| tab(id).map(|t| t.display_items.iter().filter(plain).map(|s| s.item()).collect()).unwrap_or_default();
            Catalog { search, tabs: TABS.iter().map(|(id, key)| ((*key).to_owned(), of(id))).collect() }
        }))
    })
}
impl ItemType {
    pub fn search_tab_index(&self) -> i32 {
        let index = self.item().and_then(|i| catalog(|c| c.search.get(&i).copied()));
        index.unwrap_or_else(|| {
            log::warn(format_args!("Item {} not present in the Creative Inventory Search Tab!", self.id()));
            -1
        })
    }
    pub fn group_index(&self) -> i32 {
        let Some(item) = self.item() else { return i32::MAX };
        catalog(|c| {
            let mut tabs: Vec<_> = c.tabs.iter().collect();
            if config::CREATIVE_SORT_ORDER_TYPE.choice() != "SEARCH_TAB" {
                let order = config::CATEGORY_PRIORITY_LIST.text();
                let order: Vec<&str> = order.split(',').map(str::trim).collect();
                tabs.sort_by_key(|(key, _)| order.iter().position(|o| o == key).unwrap_or(usize::MAX));
            }
            tabs.iter().position(|(_, items)| items.contains(&item)).map_or(i32::MAX, |i| i as i32)
        })
    }
}
