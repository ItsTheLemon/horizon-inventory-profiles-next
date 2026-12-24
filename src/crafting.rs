//! `ContinuousCraftingHandler`, `CuttersDispatcher` and `AnvilHandler`: they put used up items back.

use std::cell::{Cell, RefCell};

use crate::containers::{self, Areas, types, types_of};
use crate::diff::Bucket;
use crate::item::{ItemStack, ItemType};
use crate::{actions, clicker, config, input, log, mc, native, timers};

fn enabled() -> bool {
    config::CONTINUOUS_CRAFTING_SAVED_VALUE.bool()
}

// ---- crafting grids ----

#[derive(Default)]
struct Grid {
    screen: Option<u64>,
    crafting: bool,
    old_way: bool,
    /// Grid slots and what lay in them
    stored: Vec<(usize, ItemStack)>,
    /// Counts down after a click on the result
    crafted_ticks: i32,
    crafted: bool,
    after_refill: bool,
    retry: i32,
    next_craft: i32,
}
thread_local! {
    static GRID: RefCell<Grid> = RefCell::default();
    static PROCESSING: Cell<bool> = const { Cell::new(false) };
}
pub fn set_processing(on: bool) {
    if enabled() {
        PROCESSING.set(on);
    }
}
pub fn on_crafted() {
    GRID.with_borrow_mut(|g| {
        if g.crafting {
            g.crafted_ticks = 2;
            g.crafted = true;
        }
    });
}
pub fn grid_tick() {
    let screen = mc::screen();
    if !enabled() || !screen.is_container() {
        return;
    }
    let Some(menu) = mc::container() else { return };
    let mut g = GRID.take();
    if g.screen != screen.serial {
        let grid = |s: &&mc::Slot| s.kind == mod_api::MenuSlotKind::CraftingGrid;
        g = Grid {
            screen: screen.serial,
            crafting: types_of(&menu) & types::CRAFTING != 0,
            old_way: config::CONTINUOUS_CRAFTING_METHOD.int() == 2,
            stored: menu.slots.iter().filter(grid).map(|s| (s.id, ItemStack::EMPTY())).collect(),
            ..Grid::default()
        };
        PROCESSING.set(false);
    }
    let mut craft = false;
    if g.crafting {
        craft = handle(&mut g);
    }
    // a refill clicks, and a click on the result sets `crafted` again
    let again = GRID.replace(g).crafted;
    if again {
        on_crafted();
    }
    if craft {
        timers::after(0, || clicker::shift(0));
    }
}
fn handle(g: &mut Grid) -> bool {
    let mut craft = false;
    if !PROCESSING.get() && g.crafted_ticks > 0 {
        g.crafted_ticks -= 1;
    }
    if g.next_craft > 0 {
        g.next_craft -= 1;
        craft = g.next_craft == 0;
    }
    if std::mem::take(&mut g.after_refill) && input::gui_shift() && config::INCLUDE_HOTBAR_MODIFIER.pressing() {
        g.next_craft = config::AUTO_CRAFT_DELAY.int();
    }
    if g.crafted && !PROCESSING.get() && g.crafted_ticks <= 0 {
        let done = refill(g);
        if done || g.retry >= 6 {
            g.crafted = false;
            g.after_refill = done;
            g.retry = 0;
        } else {
            g.retry += 1;
        }
    }
    if !g.crafted {
        for (slot, stored) in &mut g.stored {
            *stored = grid_stack(*slot, g.old_way);
        }
    }
    craft
}
fn grid_stack(slot: usize, old_way: bool) -> ItemStack {
    let stack = mc::container().and_then(|m| m.slots.get(slot).map(mc::Slot::item)).unwrap_or_else(ItemStack::EMPTY);
    if !old_way {
        stack.item.set_ignore_durability(true);
    }
    stack
}
fn refill(g: &Grid) -> bool {
    let mut wanted: Vec<(ItemType, Vec<usize>)> = Vec::new();
    for (slot, stored) in &g.stored {
        let now = grid_stack(*slot, g.old_way);
        if stored.is_empty() {
            continue;
        }
        if !g.old_way && now.item.id() == "minecraft:glass_bottle" && stored.item.id() == "minecraft:honey_bottle" {
            clicker::shift(*slot as i32);
        }
        if !now.is_empty() {
            continue;
        }
        match wanted.iter_mut().find(|(i, _)| i.same_key(&stored.item)) {
            Some((_, slots)) => slots.push(*slot),
            None => wanted.push((stored.item.clone(), vec![*slot])),
        }
    }
    if wanted.is_empty() {
        return false;
    }
    let old_way = g.old_way;
    containers::tracker(true, |a, t| {
        let supplies = a.supplies().slots;
        if !old_way {
            supplies.iter().for_each(|i| t.slots[*i].item.set_ignore_durability(true));
        }
        let all = Bucket::collect(supplies.iter().map(|i| &t.slots[*i]));
        let each: Vec<i32> = wanted.iter().map(|(i, s)| (all.count(i) / s.len() as i32).min(i.max_count())).collect();
        for source in supplies {
            let Some(n) = wanted.iter().position(|(i, _)| i.same_key(&t.slots[source].item)) else { continue };
            for to in &wanted[n].1 {
                let has = t.slots[*to].count;
                if has >= each[n] {
                    continue;
                }
                if t.slots[source].is_empty() {
                    break;
                }
                t.transfer(source, *to, Some(each[n] - has));
            }
        }
        Ok(())
    });
    if old_way {
        return true;
    }
    g.stored.iter().filter(|(_, s)| !s.is_empty()).all(|(slot, _)| !grid_stack(*slot, false).is_empty())
}

// ---- the stonecutter ----

struct Cutter {
    new_screen: bool,
    craft_click: bool,
    crafting: bool,
    refill: bool,
    waited: i32,
    open: bool,
    input: ItemStack,
    recipe: i32,
    last_input: ItemStack,
    last_recipe: i32,
}
thread_local! {
    static CUTTER: RefCell<Option<Cutter>> = const { RefCell::new(None) };
}
fn cutter<R>(f: impl FnOnce(&mut Cutter) -> R) -> R {
    CUTTER.with_borrow_mut(|c| {
        f(c.get_or_insert_with(|| Cutter {
            new_screen: true,
            craft_click: false,
            crafting: false,
            refill: false,
            waited: 0,
            open: false,
            input: ItemStack::EMPTY(),
            recipe: -1,
            last_input: ItemStack::EMPTY(),
            last_recipe: -1,
        }))
    })
}
pub fn cutter_blocks() -> bool {
    cutter(|c| c.refill || c.crafting)
}
pub fn on_cutter_click() {
    cutter(|c| {
        if !c.new_screen && !c.crafting {
            c.refill = true;
            c.crafting = true;
        }
    });
}
fn cutter_menu() -> Option<mc::Menu> {
    mc::container().filter(|m| m.kind == "stonecutter")
}
fn cutter_input() -> ItemStack {
    cutter_menu().and_then(|m| m.slots.first().map(mc::Slot::item)).unwrap_or_else(ItemStack::EMPTY)
}
fn cutter_init() {
    if cutter_menu().is_none() {
        return;
    }
    let (input, recipe) = (cutter_input(), native::stonecutter(None));
    cutter(|c| (c.new_screen, c.open, c.input, c.recipe) = (false, true, input, recipe));
}
pub fn cutter_tick() {
    let screen = mc::screen();
    if screen.serial.is_none() {
        cutter(|c| (c.new_screen, c.open, c.input, c.recipe) = (true, false, ItemStack::EMPTY(), -1));
        return;
    }
    if !enabled() || !screen.is_container() {
        return;
    }
    let (crafting, refill, click, new) = cutter(|c| (c.crafting, c.refill, c.craft_click, c.new_screen));
    if crafting && !refill {
        cutter_init();
        let go = config::INCLUDE_HOTBAR_MODIFIER.pressing() && input::gui_shift();
        cutter(|c| {
            c.craft_click = c.open && go && !c.input.is_empty();
            c.crafting = false;
        });
    } else if click {
        clicker::shift(1);
        cutter(|c| c.craft_click = false);
    } else if refill {
        if let Some(menu) = cutter_menu() {
            let input = cutter_input();
            cutter(|c| c.input = input.clone());
            if input.is_empty() {
                let last = cutter(|c| {
                    c.waited = 0;
                    c.last_input.clone()
                });
                let supplies = Areas::new(&menu).supplies().slots;
                if let Some(i) = supplies.into_iter().find(|i| menu.slots[*i].item().item == last.item) {
                    clicker::shift(i as i32);
                }
            } else if cutter(|c| {
                c.waited = if c.waited >= 2 { 0 } else { c.waited + 1 };
                c.waited != 0
            }) {
                return;
            }
            native::stonecutter(Some(cutter(|c| c.last_recipe)));
        }
        cutter(|c| c.refill = false);
    } else if new {
        cutter_init();
    } else {
        let (input, recipe) = (cutter_input(), if cutter_menu().is_some() { native::stonecutter(None) } else { -1 });
        cutter(|c| {
            c.last_input = std::mem::replace(&mut c.input, input);
            c.last_recipe = std::mem::replace(&mut c.recipe, recipe);
        });
    }
}

// ---- the anvil: fast rename ----

#[derive(Default)]
struct Anvil {
    before: Option<Rename>,
    busy: bool,
    since_packet: i32,
    on_tick: Vec<Rename>,
}
#[derive(Clone)]
struct Rename {
    screen: Option<u64>,
    menu: mod_api::MenuRef,
    name: String,
    items: Vec<(usize, ItemType)>,
}
thread_local! {
    static ANVIL: RefCell<Anvil> = RefCell::new(Anvil { since_packet: 2, ..Anvil::default() });
}
pub fn on_inventory_packet() {
    if mc::container().is_some_and(|m| m.kind == "anvil") {
        ANVIL.with_borrow_mut(|a| a.since_packet = 0);
    }
}
/// `onTakeOutPre`: true when the result is not to be taken
pub fn before_anvil_take() -> bool {
    if !config::FAST_RENAME_SAVED_VALUE.bool() {
        return false;
    }
    if ANVIL.with_borrow(|a| a.busy) {
        return true;
    }
    if let Some(menu) = mc::container().filter(|m| m.kind == "anvil") {
        let items = (0..2).filter_map(|i| Some((i, menu.slots.get(i)?.item()))).filter(|(_, s)| !s.is_empty()).map(|(i, s)| (i, s.item));
        let before = Rename { screen: mc::screen().serial, menu: menu.handle, name: native::anvil_name(None).unwrap_or_default(), items: items.collect() };
        ANVIL.with_borrow_mut(|a| a.before = Some(before));
    }
    false
}
/// The click left the result where it was
pub fn forget_anvil_take() {
    ANVIL.with_borrow_mut(|a| a.before = None);
}
pub fn after_anvil_take() {
    if !config::FAST_RENAME_SAVED_VALUE.bool() || ANVIL.with_borrow(|a| a.busy) {
        return;
    }
    let Some(job) = ANVIL.with_borrow_mut(|a| a.before.take()) else { return };
    ANVIL.with_borrow_mut(|a| a.busy = true);
    if ANVIL.with_borrow(|a| a.since_packet < 2) {
        ANVIL.with_borrow_mut(|a| a.on_tick.push(job));
    } else {
        timers::after(0, move || restore(job));
    }
}
/// Still too soon after the server's answer: one tick later once more
fn too_soon(job: &Rename) -> bool {
    ANVIL.with_borrow_mut(|a| {
        if a.since_packet >= 2 {
            return false;
        }
        a.since_packet += 1;
        a.on_tick.push(job.clone());
        true
    })
}
fn restore(job: Rename) {
    if ANVIL.with_borrow(|a| a.since_packet < 2) {
        actions::clean_cursor();
    }
    if too_soon(&job) {
        return;
    }
    let menu = mc::container().filter(|m| m.handle == job.menu && mc::screen().serial == job.screen);
    let Some(menu) = menu else {
        ANVIL.with_borrow_mut(|a| a.busy = false);
        return;
    };
    let supplies = Areas::new(&menu).supplies().slots;
    for (input, item) in &job.items {
        let now = mc::container().unwrap_or_else(|| menu.clone());
        if let Some(from) = supplies.iter().find(|i| now.slots[**i].item().item == *item) {
            clicker::left(*from as i32);
            clicker::left(*input as i32);
            actions::clean_cursor();
        }
    }
    timers::after(0, move || {
        if too_soon(&job) {
            return;
        }
        log::trace(format_args!("Setting name field to {}", job.name));
        native::anvil_name(Some(&job.name));
        timers::after(0, move || {
            if !too_soon(&job) {
                ANVIL.with_borrow_mut(|a| a.busy = false);
            }
        });
    });
}
pub fn anvil_tick() {
    ANVIL.with_borrow_mut(|a| std::mem::take(&mut a.on_tick)).into_iter().for_each(restore);
}
