//! `GeneralInventoryActions`

use crate::containers::{self, Advanced, Areas, types, types_of};
use crate::item::ItemStack;
use crate::mc::Menu;
use crate::rules::{self, Rule};
use crate::scrolling::{self, How};
use crate::{clicker, config, log, mc, sorting};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    Regular,
    Columns,
    Rows,
}
/// `SortingMethod.rule`
fn method(name: &str) -> Rc<Rule> {
    match name {
        "CUSTOM" => rules::parse_temporary(&config::CUSTOM_RULE.text()),
        name => rules::custom_rule_or_empty(&name.to_lowercase()),
    }
}
pub fn sort(order: Order, force_player: bool) {
    if !config::ENABLE_SORTING_AND_MOVING.bool() {
        return;
    }
    let (by, custom, post) = match order {
        Order::Regular => (config::REGULAR_SORT_ORDER, config::REGULAR_CUSTOM_RULE, config::REGULAR_POST_ACTION),
        Order::Columns => (config::IN_COLUMNS_SORT_ORDER, config::IN_COLUMNS_CUSTOM_RULE, config::IN_COLUMNS_POST_ACTION),
        Order::Rows => (config::IN_ROWS_SORT_ORDER, config::IN_ROWS_CUSTOM_RULE, config::IN_ROWS_POST_ACTION),
    };
    log::listen(log::Level::Warn, || {
        let rule = match by.choice() {
            "GLOBAL" => method(config::SORT_ORDER.choice()),
            "CUSTOM" => rules::parse_temporary(&custom.text()),
            name => method(name),
        };
        let post = post.choice();
        let focused = mc::focused_slot().is_some_and(|s| s.player_slot().is_some());
        let force = force_player || (config::SORT_AT_CURSOR.bool() && focused) || mc::screen_hint().player_side_only;
        containers::tracker(false, |a, t| {
            let target = if force || a.sortable_storage().is_empty() {
                let target = a.minus(&a.player_storage(), &[a.locked(), a.disabled()]);
                if config::RESTOCK_HOTBAR.bool() {
                    let hands = a.plus(&[a.player_hands(), a.player_hotbar()]);
                    sorting::restock_from(t, &hands.slots, &target.slots);
                }
                target
            } else {
                a.minus(&a.sortable_storage(), &[a.disabled()])
            };
            sorting::sort(t, &target.slots, &rule, post, target.rectangle)
        });
    });
}

fn can_move(menu: &Menu) -> bool {
    let t = types_of(menu);
    t & types::CREATIVE == 0 && t & (types::SORTABLE_STORAGE | types::NO_SORTING_STORAGE | types::CRAFTING) != 0
}
fn include_hotbar() -> bool {
    config::INCLUDE_HOTBAR_MODIFIER.pressing() != config::ALWAYS_INCLUDE_HOTBAR.bool()
}
/// `doMoveMatch()`
pub fn move_match_at_cursor() {
    if !config::ENABLE_SORTING_AND_MOVING.bool() || !mc::container().is_some_and(|m| can_move(&m)) {
        return;
    }
    let in_container = mc::focused_slot().is_some_and(|s| s.player_slot().is_none());
    move_match(config::MOVE_ALL_AT_CURSOR.bool() && in_container);
}
pub fn move_match(to_player: bool) {
    let Some(menu) = mc::container() else { return };
    let kind = types_of(&menu);
    if kind & types::CREATIVE != 0 {
        return;
    }
    if kind & types::CRAFTING != 0 {
        let hotbar = config::INCLUDE_HOTBAR_MODIFIER.pressing();
        containers::tracker(false, |a, t| {
            let player = if hotbar { a.supplies() } else { a.minus(&a.player_storage(), &[a.locked()]) };
            sorting::move_match_crafting(t, &a.minus(&player, &[a.disabled()]).slots, &a.crafting().slots);
            Ok(())
        });
        return;
    }
    let hotbar = include_hotbar();
    let all = config::MOVE_ALL_MODIFIER.pressing() != config::ALWAYS_MOVE_ALL.bool();
    let focus = config::MOVE_FOCUS_MACH_MODIFIER.pressing() || !mc::cursor_stack().is_empty();
    let refill = config::MOVE_JUST_REFILL_MODIFIER.pressing();
    containers::tracker(false, |a, t| {
        let player = if hotbar || (to_player && refill) { a.supplies() } else { a.minus(&a.player_storage(), &[a.locked()]) };
        let player = a.minus(&player, &[a.disabled()]);
        let storage = a.minus(&a.item_storage(), &[a.disabled()]);
        let (from, to) = if to_player { (storage, player) } else { (player, storage) };
        let (from, to) = (&from.slots, &to.slots);
        match () {
            () if all => sorting::move_all(t, from, to),
            () if focus => sorting::move_focus_match(t, from, to),
            () if refill => sorting::refill_stacks(t, from, to),
            () => sorting::move_match(t, from, to),
        }
        Ok(())
    });
}

/// `doThrowOfType`
pub fn throw_of_type(item: &ItemStack) {
    if let Some(menu) = mc::container().filter(can_move) {
        throw(&menu, true, false, false, Some(item));
    }
}
pub fn throw_match() {
    if !config::ENABLE_SORTING_AND_MOVING.bool() {
        return;
    }
    let Some(menu) = mc::container().filter(can_move) else { return };
    let from_container = config::MOVE_ALL_AT_CURSOR.bool() && mc::focused_slot().is_some_and(|s| s.player_slot().is_none());
    let all = config::MOVE_ALL_MODIFIER.pressing() != config::ALWAYS_THROW_ALL.bool();
    throw(&menu, include_hotbar(), from_container, all, None);
}
fn throw(menu: &Menu, hotbar: bool, from_container: bool, all: bool, item: Option<&ItemStack>) {
    let a = Areas::new(menu);
    let source = if from_container {
        a.item_storage()
    } else {
        let player = if hotbar { a.plus(&[a.player_storage(), a.player_hotbar()]) } else { a.player_storage() };
        a.minus(&player, &[a.locked()])
    };
    let source = a.minus(&source, &[a.disabled()]);
    let mut slots: Vec<usize> = source.slots.into_iter().filter(|i| menu.slots[*i].stack.is_some()).collect();
    if !all {
        let wanted = item.cloned().or_else(|| mc::focused_slot().map(|s| s.item())).unwrap_or_else(mc::cursor_stack);
        let ignore = config::IGNORE_DURABILITY.bool();
        wanted.item.set_ignore_durability(ignore);
        slots.retain(|i| {
            let stack = menu.slots[*i].item();
            stack.item.set_ignore_durability(ignore);
            !wanted.is_empty() && stack.item == wanted.item
        });
    }
    if !slots.is_empty() {
        clicker::throws(slots.into_iter().map(|i| i as i32).collect(), clicker::interval());
    }
}

// ---- items to chat and clipboard ----

fn pointed() -> ItemStack {
    mc::focused_slot().map_or_else(mc::cursor_stack, |s| s.item())
}
pub fn dump_item() {
    let stack = pointed();
    let json = stack.item.host_stack().and_then(|s| mc::host(|h| h.item_to_json(Some(s)).ok()).flatten()).unwrap_or_else(|| "{}".into());
    log::info(format_args!("{json}"));
    let slot = mc::focused_slot();
    let number = |n: Option<usize>| n.map_or("null".to_owned(), |n| n.to_string());
    mc::chat(&format!("Slot: {}, {} {json}", number(slot.as_ref().map(|s| s.player_slot().unwrap_or(s.id))), number(slot.map(|s| s.id))));
}
pub fn copy_components() {
    let stack = pointed();
    if stack.is_empty() {
        return;
    }
    let mut out = format!("{} => [\n", stack.item.id());
    for id in crate::components::IDS {
        if let Some(value) = stack.item.get(id) {
            let head = format!("{id} ->\n");
            let indent = format!("\t{}\t", " ".repeat(head.chars().count()));
            let text = pretty(&value, 0).lines().map(|l| format!("{indent}{l}")).collect::<Vec<_>>().join("\n");
            out += &format!("\t{head}{text}\n");
        }
    }
    mc::set_clipboard(&out);
    mc::chat("Copy Components.");
}
/// `NbtUtils.toPrettyComponent`
fn pretty(t: &mod_api::Tag, depth: usize) -> String {
    use mod_api::Tag;
    let (inner, outer) = ("    ".repeat(depth + 1), "    ".repeat(depth));
    match t {
        Tag::Compound(c) if !c.is_empty() => {
            let lines: Vec<_> = c.iter().map(|(k, v)| format!("{inner}{}: {}", k.to_string_lossy(), pretty(v, depth + 1))).collect();
            format!("{{\n{}\n{outer}}}", lines.join(",\n"))
        }
        Tag::List(l) if !l.is_empty() => {
            let lines: Vec<_> = l.iter().map(|v| format!("{inner}{}", pretty(v, depth + 1))).collect();
            format!("[\n{}\n{outer}]", lines.join(",\n"))
        }
        t => crate::item::snbt(t),
    }
}
pub fn copy_id() {
    let stack = pointed();
    if !stack.is_empty() {
        mc::set_clipboard(&format!("{}\n", stack.item.id()));
        mc::chat("Copy Item ID.");
    }
}

pub fn clean_cursor() {
    if mc::cursor_stack().is_empty() {
        return;
    }
    if let Some(mut c) = Advanced::create() {
        c.clean_cursor();
        c.arrange(true);
    }
}
/// The tweak that keeps the carried item in when a screen closes
pub fn on_close_container() {
    clean_cursor();
    if let Some(menu) = mc::container().filter(|m| m.kind == "beacon")
        && menu.slots.first().is_some_and(|s| s.stack.is_some())
    {
        clicker::shift(0);
    }
}

/// `scrollUp`, `scrollDown`
pub fn scroll(up: bool) {
    if !config::ITEM_SCROLLING.bool() {
        return;
    }
    let slot = mc::focused_slot();
    let in_player = slot.as_ref().is_some_and(|s| s.player_slot().is_some());
    let to_chest = if config::DIRECTION_ABSOLUTE.bool() { up } else { up == in_player };
    let bundle = config::DISABLE_FOR_NON_EMPTY_BUNDLES.bool() && slot.is_some_and(|s| s.item().item.is_filled_bundle());
    if bundle != config::TEMP_DISABLE.pressing() {
        return;
    }
    let how = match () {
        () if config::SCROLL_THROW.pressing() => How::Throw,
        () if config::SCROLL_SPREAD.pressing() => How::Spread,
        () if config::SCROLL_LEAVE_LAST.pressing() => How::LeaveLast,
        () => How::Plain,
    };
    scrolling::run(to_chest, config::SCROLL_FULL_STACK.pressing(), how);
}
