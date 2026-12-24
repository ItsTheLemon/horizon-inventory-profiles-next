//! `ContainerClicker`

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::native::{self, Action};
use crate::{actions, config, crafting, lock, log, mc, timers};

thread_local! {
    /// Slots shown while clicks are made one after another
    static HIGHLIGHTS: RefCell<BTreeMap<u64, Vec<i32>>> = const { RefCell::new(BTreeMap::new()) };
}
pub fn highlighted() -> Vec<i32> {
    HIGHLIGHTS.with_borrow(|h| h.values().flatten().copied().collect())
}
pub fn interval() -> u64 {
    if config::ADD_INTERVAL_BETWEEN_CLICKS.bool() { config::INTERVAL_BETWEEN_CLICKS_MS.int().max(0) as u64 } else { 0 }
}

/// `genericClick`, with what the mixins on `handleContainerInput` do
pub fn click_with(slot: i32, button: i32, action: Action) {
    log::trace(format_args!("Clicking: on slot: {slot} with button: {button}, and action type: {action:?}"));
    let creative = mc::screen().id == "creative";
    if !creative && !before_click(slot, action) {
        return;
    }
    native::click(slot, button, action);
    if !creative {
        after_click(slot);
    }
}
/// False: the click is not to be made
pub fn before_click(slot: i32, action: Action) -> bool {
    if slot == 1 && crafting::cutter_blocks() {
        return false;
    }
    if matches!(action, Action::QuickMove | Action::Throw) && !lock::keeper_working() && !lock::quick_move_allowed(slot) {
        return false;
    }
    crafting::set_processing(true);
    true
}
pub fn after_click(slot: i32) {
    crafting::set_processing(false);
    match slot {
        0 => crafting::on_crafted(),
        1 => crafting::on_cutter_click(),
        _ => {}
    }
}
pub fn left(slot: i32) {
    click_with(slot, 0, Action::Pickup);
}
pub fn right(slot: i32) {
    click_with(slot, 1, Action::Pickup);
}
pub fn shift(slot: i32) {
    click_with(slot, 0, Action::QuickMove);
}
pub fn throw(slot: i32) {
    click_with(slot, 1, Action::Throw);
}
pub fn swap(slot: i32, hotbar: i32) {
    click_with(slot, hotbar, Action::Swap);
}
fn swap_click(to: i32, from: i32) {
    actions::clean_cursor();
    if (0..9).contains(&(to - 36)) {
        swap(from, to - 36);
    } else {
        left(from);
        left(to);
        if !mc::cursor_stack().is_empty() {
            left(from);
        }
    }
}

/// `run` for each item: at once, or one every `interval` ms for as long as the menu stays open
fn execute<T: 'static>(items: Vec<T>, interval: u64, shown: impl Fn(&T) -> Vec<i32> + 'static, run: impl Fn(&T) + 'static) {
    if interval == 0 {
        items.iter().for_each(run);
        return;
    }
    let menu = mc::container().map(|m| m.handle);
    let mut screen = mc::screen().serial;
    let mut items = items.into_iter();
    let key = HIGHLIGHTS.with_borrow_mut(|h| {
        let key = h.last_key_value().map_or(0, |(k, _)| k + 1);
        h.insert(key, Vec::new());
        key
    });
    timers::every(0, interval, move || {
        let now = mc::screen().serial;
        let stop = if mc::container().map(|m| m.handle) != menu {
            log::debug(format_args!("Click cancelled due to container changed"));
            true
        } else if config::STOP_AT_SCREEN_CLOSE.bool() && now != screen {
            // opening a screen changes nothing, only closing one
            let closed = screen.is_some();
            screen = now;
            if closed {
                log::debug(format_args!("Click cancelled due to screen closed"));
            }
            closed
        } else {
            false
        };
        let next = if stop { None } else { items.next() };
        HIGHLIGHTS.with_borrow_mut(|h| match &next {
            Some(item) => h.insert(key, shown(item)),
            None => h.remove(&key),
        });
        next.as_ref().map(&run).is_some()
    });
}
/// `executeClicks`: slot and button
pub fn clicks(clicks: Vec<(i32, i32)>, interval: u64) {
    let left = clicks.iter().filter(|c| c.1 == 0).count();
    let total = clicks.len();
    let seconds = total as f64 * interval as f64 / 1000.0;
    log::debug(format_args!("Click count total {total}. {left} left. {} right. Time = {seconds}s", total - left));
    execute(clicks, interval, |c| vec![c.0], |c| click_with(c.0, c.1, Action::Pickup));
}
/// `executeQClicks`
pub fn throws(slots: Vec<i32>, interval: u64) {
    execute(slots, interval, |s| vec![*s], |s| {
        lock::set_last_click(Some(*s));
        throw(*s);
        lock::set_last_click(None);
    });
}
/// `executeSwapClicks`: to, from
pub fn swaps(pairs: Vec<(i32, i32)>, interval: u64) {
    execute(pairs, interval, |p| vec![p.0, p.1], |p| {
        lock::set_last_click(Some(p.0));
        swap_click(p.0, p.1);
        lock::set_last_click(None);
    });
}
