//! `AutoRefillHandler`

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::BTreeSet;

use crate::canvas::{Canvas, Sprite};
use crate::containers::Areas;
use crate::item::{ItemStack, ItemType};
use crate::overlay::{self, LOCK, Places};
use crate::{actions, clicker, config, item, loader, lock, log, mc, rules};

const PICTURE: Sprite = LOCK.step(0, 2);

#[derive(Clone)]
struct Monitor {
    /// The slot in the inventory; `None` is the one in the main hand
    slot: Option<usize>,
    stored: ItemStack,
    stored_slot: Option<usize>,
    ticks: i32,
    last: ItemStack,
    current: ItemStack,
    current_slot: usize,
    noted: i32,
    noted_break: i32,
}
thread_local! {
    static MONITORS: RefCell<Vec<Monitor>> = const { RefCell::new(Vec::new()) };
    static DISABLED: RefCell<BTreeSet<usize>> = const { RefCell::new(BTreeSet::new()) };
    static SWAPPED: RefCell<BTreeSet<usize>> = const { RefCell::new(BTreeSet::new()) };
    static OPENING: Cell<bool> = const { Cell::new(false) };
    static SKIP: Cell<bool> = const { Cell::new(false) };
    static SINCE_KEY: Cell<i32> = const { Cell::new(16) };
    static CLICKED: Cell<bool> = const { Cell::new(false) };
    static CLEARS: Cell<bool> = const { Cell::new(false) };
}
pub fn skip_tick() {
    SKIP.set(true);
}
pub fn disabled() -> Vec<usize> {
    DISABLED.with_borrow(|d| d.iter().copied().collect())
}
pub fn store(slots: Vec<usize>) {
    DISABLED.set(slots.into_iter().collect());
}
/// A slot of the player's menu that a profile filled
pub fn profile_swapped(slot: usize) {
    SWAPPED.with_borrow_mut(|s| s.insert(slot));
}

pub fn init() {
    let hand = |slot| Monitor {
        slot,
        stored: ItemStack::EMPTY(),
        stored_slot: None,
        ticks: 0,
        last: ItemStack::EMPTY(),
        current: ItemStack::EMPTY(),
        current_slot: 0,
        noted: -1,
        noted_break: -1,
    };
    let mut all = vec![hand(None), hand(Some(40))];
    if config::REFILL_ARMOR.bool() {
        all.extend([39, 38, 37, 36].map(|s| hand(Some(s))));
    }
    MONITORS.set(all);
}
pub fn tick() {
    let screen = mc::screen();
    if SKIP.replace(false) {
    } else {
        if config::AUTO_REFILL_TEMP_DISABLE_REFILL_FOR_TOOLS.pressing() {
            SINCE_KEY.set(0);
        } else if SINCE_KEY.get() < 16 {
            SINCE_KEY.set(SINCE_KEY.get() + 1);
        }
        if screen.serial.is_some() || (config::DISABLE_FOR_DROP_ITEM.bool() && mc::drop_key_down()) {
            OPENING.set(true);
        } else {
            if OPENING.replace(false) {
                init();
            }
            let mut all = MONITORS.take();
            run(&mut all);
            MONITORS.set(all);
        }
    }
    if !screen.is_container() {
        CLICKED.set(false);
    } else if !config::AUTO_REFILL_GUI_TOGGLE_FOR_SLOT.pressing() {
        CLICKED.set(false);
        loader::save_refill();
    } else if CLICKED.get() {
        DISABLED.with_borrow_mut(|d| overlay::swipe(d, &places(), CLEARS.get()));
    }
}
fn run(all: &mut [Monitor]) {
    all.iter_mut().for_each(update);
    let before = all.to_vec();
    let mut handle = Vec::new();
    for (i, m) in all.iter_mut().enumerate() {
        // both hands may trade with each other and with the armour
        let swapped = i < 2
            && m.current != m.last
            && before.iter().enumerate().any(|(n, o)| n != i && m.current == o.last && m.last == o.current);
        handle.push(if m.stored_slot == Some(m.current_slot) && !swapped { to_refill(m) } else { None });
    }
    for (m, checked) in all.iter_mut().zip(handle) {
        if let Some(checked) = checked {
            if m.ticks < config::AUTO_REFILL_WAIT_TICK.int() {
                m.ticks += 1;
                continue;
            }
            refill(m, &checked);
            update(m);
            done(m);
            lock::init_keeper();
        } else {
            done(m);
        }
    }
}
fn update(m: &mut Monitor) {
    m.current_slot = m.slot.unwrap_or_else(mc::selected_slot);
    m.last = std::mem::replace(&mut m.current, mc::inventory_stack(m.current_slot));
}
fn done(m: &mut Monitor) {
    m.stored = m.current.clone();
    m.stored_slot = Some(m.current_slot);
    m.ticks = 0;
    m.noted = m.stored.item.durability();
    m.noted_break = m.noted;
}

// ---- what is to be refilled ----

fn is_bucket(id: &str) -> bool {
    id == "minecraft:bucket" || (id.ends_with("_bucket") && id != "minecraft:milk_bucket")
}
fn is_fluid_bucket(id: &str) -> bool {
    id == "minecraft:water_bucket" || id == "minecraft:lava_bucket"
}
fn is_solid_bucket(id: &str) -> bool {
    id == "minecraft:powder_snow_bucket"
}
fn is_mob_bucket(id: &str) -> bool {
    is_bucket(id) && !is_fluid_bucket(id) && !is_solid_bucket(id) && id != "minecraft:bucket"
}
fn is_stew(i: &ItemType) -> bool {
    let left = i.get("minecraft:use_remainder");
    let bowl = left.as_ref().and_then(|r| r.get("id")).and_then(item::text).is_some_and(|id| id == "minecraft:bowl" || id == "bowl");
    i.is_food() && bowl && left.and_then(|r| r.get("count").and_then(item::number)).unwrap_or(1.0) == 1.0
}
/// `shouldHandleItem`: the stack to find another of
fn to_refill(m: &mut Monitor) -> Option<ItemStack> {
    if config::AUTO_REFILL_ENABLE_PER_SLOT_CONFIG.bool() && DISABLED.with_borrow(|d| d.contains(&m.current_slot)) {
        return None;
    }
    if SWAPPED.with_borrow_mut(|s| s.remove(&lock::menu_slot(m.current_slot))) {
        return None;
    }
    let (stored, current) = (&m.stored, &m.current);
    // Horizon's mod registry: replacing a used totem stays off on servers.
    if stored.item.id() == "minecraft:totem_of_undying" && !mc::own_world() {
        return None;
    }
    let blacklist = config::AUTOREFILL_BLACKLIST.text();
    if blacklist.split(',').any(|i| i.trim() == stored.item.id()) || stored.is_empty() {
        return None;
    }
    if current.is_empty() {
        let loyal = item::levels(stored.item.get("minecraft:enchantments").as_ref()).is_some_and(|l| l.iter().any(|(e, _)| e == "minecraft:loyalty"));
        return if config::DISABLE_FOR_LOYALTY_ITEMS.bool() && loyal { None } else { Some(stored.clone()) };
    }
    let (stored, current) = (stored.clone(), current.clone());
    let item = &current.item;
    if item.is_damageable() {
        if config::REFILL_BEFORE_TOOL_BREAK.bool() && SINCE_KEY.get() >= 15 {
            let plain = item::levels(item.get("minecraft:enchantments").as_ref()).is_none_or(|l| l.is_empty());
            let may_break = config::ALLOW_BREAK_FOR_NON_ENCHANTED.bool() && plain && item.max_damage() < config::TOOL_MAX_DURABILITY_THRESHOLD.int();
            if !may_break {
                let threshold = threshold(item);
                note_durability(m, item, threshold, true);
                if item.durability() <= threshold {
                    return Some(current);
                }
            }
        } else if config::ALLOW_ALERTS_WITHOUT_TOOL_PROTECTION.bool() {
            note_durability(m, item, 0, false);
        }
    }
    let (s, c) = (stored.item.id(), item.id());
    let full = |id: &str| is_fluid_bucket(id) || is_solid_bucket(id) || is_mob_bucket(id);
    let used = (full(s) && c == "minecraft:bucket")
        || (s == "minecraft:bucket" && full(c))
        || (is_bucket(s) && ((is_solid_bucket(s) && c == "minecraft:bucket") || (is_mob_bucket(s) && is_bucket(c) && !is_solid_bucket(c) && !is_mob_bucket(c))))
        || (is_bucket(s) && !is_mob_bucket(s) && is_mob_bucket(c))
        || (matches!(s, "minecraft:potion" | "minecraft:honey_bottle") && c == "minecraft:glass_bottle")
        || (is_stew(&stored.item) && c == "minecraft:bowl")
        || (item.max_count() > 1 && current.count <= config::STACKABLE_THRESHOLD.int());
    used.then_some(stored)
}
fn threshold(item: &ItemType) -> i32 {
    if !item.is_damageable() {
        return 0;
    }
    let n = config::TOOL_DAMAGE_THRESHOLD.int();
    if config::THRESHOLD_UNIT.choice() == "ABSOLUTE" { n } else { n * item.max_damage() / 100 }.max(0)
}
fn refill(m: &mut Monitor, checked: &ItemStack) {
    actions::clean_cursor();
    let to = lock::menu_slot(m.stored_slot.unwrap_or_default()) as i32;
    let Some(found) = find(checked, &m.current) else {
        if checked.item.is_damageable() {
            note_failure(m);
        }
        return;
    };
    if checked.item.is_damageable() {
        note_success(&checked.item, found);
    }
    let found = found as i32;
    if m.current.item.max_count() > 1 && !m.current.is_empty() {
        clicker::shift(to);
    }
    if (36..45).contains(&to) {
        clicker::swap(found, to - 36);
    } else {
        clicker::left(found);
        clicker::left(to);
        if !mc::cursor_stack().is_empty() {
            clicker::left(found);
        }
    }
}

// ---- finding another ----

const TOOLS: [&str; 9] = ["leg_armor", "foot_armor", "head_armor", "chest_armor", "swords", "shovels", "pickaxes", "axes", "hoes"];
fn find(checked: &ItemStack, current: &ItemStack) -> Option<usize> {
    let menu = mc::container()?;
    let a = Areas::new(&menu);
    let area = if config::IGNORE_LOCKED_SLOTS.bool() { a.player_storage() } else { a.minus(&a.player_storage(), &[a.locked()]) };
    let mut all: Vec<(usize, ItemStack)> = area.slots.iter().map(|i| (*i, menu.slots[*i].item())).collect();
    let item = &checked.item;
    if item.is_damageable() {
        let threshold = if config::REFILL_BEFORE_TOOL_BREAK.bool() { threshold(item) } else { -1 };
        all.retain(|(_, s)| !s.is_empty() && s.item.is_damageable() && s.item.durability() > threshold);
        if let Some(tag) = TOOLS.iter().map(|t| format!("minecraft:{t}")).find(|t| mc::in_tag(item, t)) {
            all.retain(|(_, s)| mc::in_tag(&s.item, &tag));
        } else if item.id() == "minecraft:fishing_rod" {
            all.retain(|(_, s)| s.item.id() == "minecraft:fishing_rod");
        } else {
            default_match(&mut all, item);
        }
    } else if !item.potion_effects().is_empty() {
        let wanted: Vec<_> = item.potion_effects().into_iter().map(|e| e.0).collect();
        all.retain(|(_, s)| {
            let has: Vec<_> = s.item.potion_effects().into_iter().map(|e| e.0).collect();
            wanted.iter().all(|w| has.contains(w))
        });
    } else {
        default_match(&mut all, item);
        if item.max_count() > 1 && item.id() == current.item.id() {
            all.retain(|(_, s)| s.count > current.count);
        }
    }
    let saturation = |i: &ItemType| i.get("minecraft:food").and_then(|f| f.get("saturation").and_then(item::number)).unwrap_or(0.0);
    let best = rules::custom_rule_or_empty("auto_refill_best");
    let small = config::AUTO_REFILL_PREFER_SMALLER_STACKS.bool();
    all.sort_by(|(_, a), (_, b)| {
        let (x, y) = (&a.item, &b.item);
        let food = || if x.is_food() && y.is_food() { saturation(y).total_cmp(&saturation(x)) } else { Ordering::Equal };
        let same = |i: &ItemType| i.id() == item.id();
        same(y)
            .cmp(&same(x))
            .then_with(|| y.max_damage().cmp(&x.max_damage()))
            .then_with(food)
            .then_with(|| best.compare(x, y, &|_| 0))
            .then_with(|| if small { a.count.cmp(&b.count) } else { b.count.cmp(&a.count) })
    });
    all.first().map(|(i, _)| *i)
}
fn default_match(all: &mut Vec<(usize, ItemStack)>, item: &ItemType) {
    if all.iter().any(|(_, s)| same_item(&s.item, item)) {
        all.retain(|(_, s)| same_item(&s.item, item));
        return;
    }
    let harmful = |i: &ItemType| {
        let effects = i.get("minecraft:consumable").and_then(|c| c.get("on_consume_effects").and_then(item::elements)).unwrap_or_default();
        let applied = effects.iter().filter(|e| e.get("type").and_then(item::text).is_some_and(|t| t == "minecraft:apply_effects"));
        applied.filter_map(|e| e.get("effects").and_then(item::elements)).flatten().filter_map(|e| e.get("id").and_then(item::text)).any(|id| crate::native::effect_category(&id) < 0.0)
    };
    let any = config::AUTO_REFILL_MATCH_ANY_FOOD.bool() && item.is_food();
    all.retain(|(_, s)| any && s.item.is_food() && (config::AUTO_REFILL_MATCH_HARMFUL_FOOD.bool() || !harmful(&s.item)));
}
fn same_item(other: &ItemType, item: &ItemType) -> bool {
    if other.id() != item.id() {
        return false;
    }
    let named = item.has_custom_name() || other.has_custom_name();
    if named && config::AUTO_REFILL_MATCH_CUSTOM_NAME.bool() && other.custom_name() != item.custom_name() {
        return false;
    }
    if !config::AUTO_REFILL_MATCH_NBT.bool() || (is_bucket(item.id()) && config::AUTO_REFILL_IGNORE_NBT_FOR_BUCKETS.bool()) {
        return true;
    }
    let changes = |i: &ItemType| {
        let mut c = i.patch().cloned().unwrap_or_default();
        c.retain(|k, _| k.to_string_lossy() != item::DAMAGE);
        c
    };
    let (wanted, has) = (changes(item), changes(other));
    if config::AUTO_REFILL_MATCH_NBT_TYPE.choice() == "EXACT" {
        return wanted == has;
    }
    // an item with changes never matches one without
    wanted.is_empty() && has.is_empty() || !wanted.is_empty() && !has.is_empty() && wanted.iter().all(|(k, v)| has.get(k) == Some(v))
}

// ---- messages ----

fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
/// Each kind of message has its own line break in the chat.
fn tell(place: &str, message: impl Fn(&str) -> String) {
    let text = message(if place == "CHAT" { r#"{"text": "\n"},"# } else { r##"{"text": " - ", "color": "#FFFFFF"},"## });
    mc::show_json(&text, place);
}
const PING: &str = "inventoryprofiles.config.notification.tool_replace_ping";
fn note_success(item: &ItemType, found: usize) {
    if config::VISUAL_REPLACE_SUCCESS_NOTIFICATION.bool() {
        let with = mc::container().map_or_else(String::new, |m| m.slots[found].item().item.custom_or_translated_name());
        let (old, new) = (quoted(&item.custom_or_translated_name()), quoted(&with));
        tell(config::TYPE_VISUAL_REPLACE_SUCCESS_NOTIFICATION.choice(), |line| {
            format!(
                r##"[{{"translate":"{PING}.ipn","color":"#3584E4"}},{line}{{"text":"\"{old}\" ","color":"#FF8484"}},{{"translate":"inventoryprofiles.config.notification.tool_replace_success","color":"#FFFFFF"}},{{"text":" \"{new}\"","color":"#8484FF"}}]"##
            )
        });
    }
    if config::AUDIO_REPLACE_SUCCESS_NOTIFICATION.bool() {
        mc::ping(0.2, 0);
        mc::ping(1.5, 5);
    }
}
fn note_failure(m: &Monitor) {
    let (seen, heard) = (config::VISUAL_REPLACE_FAILED_NOTIFICATION.bool(), config::AUDIO_REPLACE_FAILED_NOTIFICATION.bool());
    let item = &m.current.item;
    if m.current.is_empty() || item.durability() > threshold(item) || item.durability() == m.noted_break {
        return;
    }
    if seen {
        let name = quoted(&item.custom_or_translated_name());
        tell(config::TYPE_VISUAL_REPLACE_FAILED_NOTIFICATION.choice(), |line| {
            format!(
                r##"[{{"translate":"{PING}.ipn","color":"#3584E4"}},{{"translate":"{PING}.warning","color":"#FF8484"}},{line}{{"translate":"inventoryprofiles.config.notification.tool_replace_failed.replacing","color":"#E5A50A","with":["{name}"]}}]"##
            )
        });
    }
    if heard {
        mc::ping(1.2, 0);
        mc::ping(1.5, 5);
    }
}
fn note_durability(m: &mut Monitor, item: &ItemType, threshold: i32, protects: bool) {
    let (seen, heard) = (config::VISUAL_DURABILITY_NOTIFICATION.bool(), config::AUDIO_DURABILITY_NOTIFICATION.bool());
    if !(seen || heard) || !notify_step(m, item.durability(), threshold) {
        return;
    }
    if seen {
        let (name, left) = (quoted(&item.custom_or_translated_name()), item.durability());
        let replaces = if protects { format!(r##",{{"translate":"{PING}.replacing","color":"#FF4545","with":["{threshold}"]}}"##) } else { String::new() };
        tell(config::TYPE_VISUAL_DURABILITY_NOTIFICATION.choice(), |line| {
            format!(r##"[{{"text":""}},{{"translate":"{PING}.ipn","color":"#3584E4"}},{line}{{"translate":"{PING}.durability","color":"#E5A50A","with":["{name}","{left}"]}}{replaces}]"##)
        });
    }
    if heard {
        mc::ping(1.0, 0);
    }
}
fn notify_step(m: &mut Monitor, durability: i32, threshold: i32) -> bool {
    if m.stored.item != m.last.item {
        m.noted = -1;
    }
    let (count, step) = (config::NUMBER_OF_NOTIFICATIONS.int(), config::NOTIFICATION_STEP.int().max(1));
    let over = durability - threshold;
    if m.noted == durability || over <= 0 || over > count * step || over % step != 0 {
        return false;
    }
    m.noted = durability;
    true
}

// ---- slots without refill ----

fn icons() -> bool {
    config::ENABLE_AUTO_REFILL.bool() && config::AUTO_REFILL_ENABLE_INDICATOR_ICONS.bool() && config::AUTO_REFILL_ENABLE_PER_SLOT_CONFIG.bool()
}
fn places() -> Places {
    let Some(menu) = overlay::open_menu() else { return Places::new() };
    let own = menu.kind == "inventory" && !menu.creative;
    let wanted = |i: &usize| *i < 9 || (own && (36..=40).contains(i));
    menu.slots.iter().filter(|s| !s.hidden).filter_map(|s| Some((s.player_slot().filter(wanted)?, (s.x, s.y)))).collect()
}
pub fn foreground(c: &mut Canvas) {
    if !icons() {
        return;
    }
    let (left, top) = overlay::corner();
    for (slot, (x, y)) in places() {
        if !DISABLED.with_borrow(|d| d.contains(&slot)) {
            c.sprite_centered(PICTURE, left + x + 8, top + y + 8);
        }
    }
}
pub fn hotbar(c: &mut Canvas, x: i32, y: i32) {
    if !icons() || !config::AUTO_REFILL_ENABLE_HORBAR_INDICATOR_ICONS.bool() {
        return;
    }
    for i in (0..9).filter(|i| !DISABLED.with_borrow(|d| d.contains(i))) {
        c.sprite_centered(PICTURE, x + i as i32 * 20 + 8, y + 8);
    }
}
pub fn on_input() -> bool {
    if !icons() {
        return false;
    }
    let screen = mc::screen();
    if !screen.is_container() {
        if mc::in_game() && config::AUTO_REFILL_GAME_TOGGLE_FOR_SLOT.activated() {
            let slot = mc::selected_slot();
            DISABLED.with_borrow_mut(|d| {
                if !d.remove(&slot) {
                    d.insert(slot);
                }
            });
            loader::save_refill();
            init();
            return true;
        }
        return false;
    }
    if config::AUTO_REFILL_GUI_TOGGLE_FOR_SLOT.pressing() == CLICKED.get() {
        return false;
    }
    let Some(slot) = overlay::place_under_mouse(&places()) else { return false };
    CLICKED.set(true);
    CLEARS.set(DISABLED.with_borrow(|d| d.contains(&slot)));
    log::trace(format_args!("refill toggle at {slot}"));
    true
}
