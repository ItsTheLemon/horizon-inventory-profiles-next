//! `InventoryOverlay`, `MouseTracer`, `SlotHighlightHandler`, `MiscHandler` and the clicker's highlight.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use crate::canvas::{Canvas, OVERLAY, Sprite};
use crate::containers::{types, types_of};
use crate::item::ItemType;
use crate::mc::Menu;
use crate::{autorefill, clicker, config, input, lock, mc};
use mod_api::MenuSlotKind;

pub const LOCK: Sprite = Sprite::new(OVERLAY, 40, 8, 32, 32);

/// Slot number (of the player's inventory, or of the menu) and where it is in the window
pub type Places = BTreeMap<usize, (i32, i32)>;
pub fn alpha(color: u32, alpha: i32) -> u32 {
    (color & 0xff_ffff) | ((alpha as u32 & 0xff) << 24)
}
/// Left and top of the open container screen
pub fn corner() -> (i32, i32) {
    let r = mc::screen().rect;
    (r[0] as i32, r[1] as i32)
}

// ---- MouseTracer ----

thread_local! {
    static TRACE: Cell<[i32; 4]> = const { Cell::new([-1; 4]) };
}
/// Last tick's place and this one's
pub fn trace() -> [i32; 4] {
    TRACE.get()
}
pub fn trace_tick() {
    let [_, _, x, y] = TRACE.get();
    let m = mc::mouse();
    TRACE.set([x, y, m.0, m.1]);
}
/// `Line.intersects(Rectangle)`
pub fn line_hits([x1, y1, x2, y2]: [i32; 4], x: i32, y: i32, w: i32, h: i32) -> bool {
    let inside = |px: i32, py: i32| px >= x && py >= y && px < x + w && py < y + h;
    if inside(x1, y1) || inside(x2, y2) {
        return true;
    }
    let ccw = |a: (i32, i32), b: (i32, i32), c: (i32, i32)| {
        (i64::from(c.1 - a.1) * i64::from(b.0 - a.0)) > (i64::from(b.1 - a.1) * i64::from(c.0 - a.0))
    };
    let cross = |a, b, c, d| ccw(a, c, d) != ccw(b, c, d) && ccw(a, b, c) != ccw(a, b, d);
    let (a, b) = ((x1, y1), (x2, y2));
    let (l, t, r, d) = (x, y, x + w - 1, y + h - 1);
    [((l, t), (r, t)), ((r, t), (r, d)), ((r, d), (l, d)), ((l, d), (l, t))].iter().any(|(c, e)| cross(a, b, *c, *e))
}
/// `processSwipe`: sets or clears each slot the mouse went over
pub fn swipe(set: &mut BTreeSet<usize>, places: &Places, clear: bool) {
    let (left, top) = corner();
    for (slot, (x, y)) in places {
        if clear == set.contains(slot) && line_hits(trace(), left + x - 1, top + y - 1, 18, 18) {
            if clear {
                set.remove(slot);
            } else {
                set.insert(*slot);
            }
        }
    }
}
pub fn place_under_mouse(places: &Places) -> Option<usize> {
    let ((left, top), [_, _, mx, my]) = (corner(), trace());
    places.iter().find(|(_, (x, y))| mx >= left + x - 1 && my >= top + y - 1 && mx < left + x + 17 && my < top + y + 17).map(|(i, _)| *i)
}
/// The open container screen's menu
pub fn open_menu() -> Option<Menu> {
    if mc::screen().is_container() { mc::container() } else { None }
}

// ---- items like the one under the mouse ----

struct Highlight {
    item: Option<ItemType>,
    wait: i32,
    alpha: i32,
    step: i32,
}
thread_local! {
    static HIGHLIGHT: RefCell<Highlight> = const { RefCell::new(Highlight { item: None, wait: 3, alpha: 10, step: 10 }) };
}
fn highlight_tick() {
    if !config::HIGHLIGHT_FOUSED_ITEMS.bool() || !mc::screen().is_container() {
        return;
    }
    HIGHLIGHT.with_borrow_mut(|h| {
        let Some(slot) = mc::focused_slot() else {
            h.item = None;
            return;
        };
        let item = slot.item().item;
        let wait = config::HIGHLIGHT_FOCUSED_WAIT_TICKS.int();
        if h.item.as_ref().is_none_or(|i| *i != item) {
            h.wait -= 1;
            if h.wait < 0 {
                h.item = Some(item.ignoring_durability());
                h.wait = wait;
            }
        } else {
            h.wait = wait;
        }
    });
}
fn highlight(c: &mut Canvas, front: bool) {
    let in_front = config::HIGHLIGHT_FOCUSED_ITEMS_FOREGROUND.bool();
    if !config::HIGHLIGHT_FOUSED_ITEMS.bool() || front != in_front {
        return;
    }
    let Some(menu) = open_menu() else { return };
    let color = if in_front { config::HIGHLIGHT_FOCUSED_ITEMS_COLOR } else { config::HIGHLIGHT_FOCUSED_ITEMS_BG_COLOR }.color();
    HIGHLIGHT.with_borrow_mut(|h| {
        let like = |s: &&crate::mc::Slot| {
            let i = s.item();
            !i.is_empty() && h.item.as_ref().is_some_and(|t| i.item.ignoring_durability() == *t)
        };
        let found: Vec<_> = menu.slots.iter().filter(like).map(|s| (s.x, s.y)).collect();
        if found.is_empty() {
            (h.alpha, h.step) = (10, 10);
            return;
        }
        let full = (color >> 24) as i32;
        if config::HIGHLIGHT_FOCUSED_ITEMS_ANIMATED.bool() {
            h.alpha += h.step;
            h.step = if h.alpha > full { -10 } else if h.alpha < 10 { 10 } else { h.step };
        } else {
            h.alpha = full;
        }
        let (left, top) = corner();
        for (x, y) in found {
            c.fill(left + x, top + y, left + x + 16, top + y + 16, alpha(color, h.alpha));
        }
    });
}

// ---- moving items by dragging over them ----

pub fn swipe_moving() {
    let chord = |keys: &[i32], key: i32| input::both(keys, key);
    let throwing = if chord(&input::SHIFTS, input::MOUSE_LEFT) {
        false
    } else if chord(&input::CONTROLS, input::KEY_Q) {
        true
    } else {
        return;
    };
    let Some(menu) = open_menu() else { return };
    let kind = types_of(&menu);
    let only = if mc::screen_hint().disable_fast_swipe { Some(mc::focused_slot().map(|s| s.id)) } else { None };
    if !mc::cursor_stack().is_empty() {
        return;
    }
    let ((left, top), line) = (corner(), trace());
    let storage = types::NO_SORTING_STORAGE | types::SORTABLE_STORAGE;
    let free = !config::LOCKED_SLOTS_DISABLE_QUICK_MOVE_THROW.bool() && !config::LOCK_SLOTS_DISABLE_USER_INTERACTION.bool();
    for slot in menu.slots.iter().filter(|s| only.as_ref().is_none_or(|o| *o == Some(s.id))) {
        let crafting = matches!(slot.kind, MenuSlotKind::CraftingGrid | MenuSlotKind::Result);
        if !config::SWIPE_MOVE_CRAFTING_RESULT_SLOT.bool() {
            if kind & (storage | types::PURE_BACKPACK) == 0 && slot.player_slot().is_none() || crafting {
                continue;
            }
        } else if kind & types::STONECUTTER != 0 && crafting {
            continue;
        }
        if !line_hits(line, left + slot.x, top + slot.y, 16, 16) || slot.item().is_empty() || (lock::is_locked_slot(slot) && !free) {
            continue;
        }
        let id = slot.id as i32;
        if throwing && (kind & storage == 0 || kind & types::CREATIVE != 0) {
            continue;
        }
        lock::set_last_click(Some(id));
        if throwing {
            clicker::throw(id);
        } else {
            clicker::shift(id);
        }
        lock::set_last_click(None);
    }
}

// ---- all of them ----

pub fn tick() {
    if config::CONTAINER_SWIPE_MOVING_ITEMS.bool() {
        swipe_moving();
    }
    lock::tick();
    highlight_tick();
}
/// `onBackgroundRender`: over the highlight behind the items
pub fn background() -> Canvas {
    let mut c = Canvas::default();
    lock::background(&mut c);
    highlight(&mut c, false);
    c
}
/// `onForegroundRender`: over the items
pub fn foreground() -> Canvas {
    let mut c = Canvas::default();
    lock::foreground(&mut c);
    highlight(&mut c, true);
    autorefill::foreground(&mut c);
    c
}
/// The slot a slow run of clicks is at
pub fn clicked(c: &mut Canvas) {
    if !config::HIGHLIGHT_CLICKING_SLOT.bool() {
        return;
    }
    let Some(menu) = open_menu() else { return };
    let (left, top) = corner();
    for slot in clicker::highlighted().iter().filter_map(|i| menu.slots.get(usize::try_from(*i).ok()?)) {
        c.fill(left + slot.x, top + slot.y, left + slot.x + 16, top + slot.y + 16, 0x80ff_ffff);
    }
}
