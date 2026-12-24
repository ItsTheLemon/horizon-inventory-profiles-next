//! `ContainerTypes`, `AreaTypes`, `ItemArea` and `AdvancedContainer`.

use crate::diff::{Planner, Sandbox, Tracker};
use crate::mc::{Menu, Slot};
use crate::{clicker, config, hints, lock, log, mc};
use mod_api::MenuSlotKind;

pub mod types {
    pub const PLAYER: u32 = 1;
    pub const CREATIVE: u32 = 1 << 1;
    /// Opened with 'e'
    pub const PURE_BACKPACK: u32 = 1 << 2;
    pub const TEMP_SLOTS: u32 = 1 << 3;
    pub const NO_SORTING_STORAGE: u32 = 1 << 4;
    pub const SORTABLE_STORAGE: u32 = 1 << 5;
    /// The first two slots are no storage
    pub const HORSE_STORAGE: u32 = 1 << 6;
    pub const CRAFTING: u32 = 1 << 7;
    pub const STONECUTTER: u32 = 1 << 8;
    pub const TRADER: u32 = 1 << 9;
    pub const ANVIL: u32 = 1 << 10;
    pub const RECTANGULAR: u32 = 1 << 11;
    pub const WIDTH_9: u32 = 1 << 12;
    pub const HEIGHT_3: u32 = 1 << 13;
}
use types::*;

/// `ContainerTypes.getTypes`
pub fn types_of(menu: &Menu) -> u32 {
    if menu.slots.is_empty() {
        return TEMP_SLOTS;
    }
    let hint = hints::get(&hints::menu_class(&menu.kind, menu.creative));
    if hint.ignore && !known(&menu.kind) {
        return TEMP_SLOTS;
    }
    if menu.creative {
        return PURE_BACKPACK | CREATIVE;
    }
    match menu.kind.as_str() {
        "inventory" => PURE_BACKPACK | PLAYER | CRAFTING,
        "enchantment" | "cartography_table" | "smithing" | "furnace" | "blast_furnace" | "smoker" | "grindstone" | "crafter_3x3" => PURE_BACKPACK,
        "anvil" => PURE_BACKPACK | ANVIL,
        "stonecutter" => PURE_BACKPACK | STONECUTTER,
        "beacon" | "lectern" | "loom" | "brewing_stand" => TEMP_SLOTS,
        "merchant" => TRADER,
        "crafting" => CRAFTING,
        "hopper" => NO_SORTING_STORAGE | PURE_BACKPACK,
        "generic_3x3" => SORTABLE_STORAGE | RECTANGULAR | HEIGHT_3,
        k if k.starts_with("horizon:mount") => SORTABLE_STORAGE | RECTANGULAR | HEIGHT_3 | HORSE_STORAGE,
        _ if hint.player_side_only && !known(&menu.kind) => PURE_BACKPACK | PLAYER | CRAFTING,
        _ => SORTABLE_STORAGE | RECTANGULAR | WIDTH_9,
    }
}
fn known(kind: &str) -> bool {
    !kind.contains(':') || kind.starts_with("horizon:mount")
}

// ---- areas ----

/// `ItemArea`: slot indices, row by row when the slots lie in a rectangle
#[derive(Clone, Debug, Default)]
pub struct Area {
    pub slots: Vec<usize>,
    /// Width and height
    pub rectangle: Option<(usize, usize)>,
}
impl Area {
    fn new(menu: &Menu, slots: Vec<usize>) -> Area {
        let mut out = Area { slots, rectangle: None };
        if let Some((size, order)) = rectangle(menu, &out.slots) {
            out = Area { slots: order, rectangle: Some(size) };
        } else if out.slots.len().is_multiple_of(9) {
            out.rectangle = Some((9, out.slots.len() / 9));
        }
        out
    }
    pub fn plus(&self, menu: &Menu, other: &Area) -> Area {
        let mut slots = self.slots.clone();
        slots.extend(other.slots.iter().filter(|i| !self.slots.contains(i)));
        Area::new(menu, slots)
    }
    pub fn minus(&self, menu: &Menu, other: &Area) -> Area {
        Area::new(menu, self.slots.iter().copied().filter(|i| !other.slots.contains(i)).collect())
    }
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}
fn rectangle(menu: &Menu, slots: &[usize]) -> Option<((usize, usize), Vec<usize>)> {
    let mut rows: std::collections::BTreeMap<i32, Vec<usize>> = Default::default();
    for i in slots {
        rows.entry(menu.slots[*i].y).or_default().push(*i);
    }
    let height = rows.len();
    if height == 0 || !slots.len().is_multiple_of(height) {
        return None;
    }
    let width = slots.len() / height;
    if width == 1 || height == 1 || rows.values().any(|r| r.len() != width) {
        return None;
    }
    let x = |i: &usize| menu.slots[*i].x;
    rows.values_mut().for_each(|r| r.sort_by_key(x));
    let first: Vec<i32> = rows.values().next()?.iter().map(x).collect();
    if rows.values().any(|r| r.iter().map(x).ne(first.iter().copied())) {
        return None;
    }
    Some(((width, height), rows.into_values().flatten().collect()))
}

/// The parts of a menu
pub struct Areas<'a> {
    pub menu: &'a Menu,
    pub types: u32,
}
impl<'a> Areas<'a> {
    pub fn new(menu: &'a Menu) -> Areas<'a> {
        Areas { menu, types: types_of(menu) }
    }
    pub fn matching(&self, f: impl Fn(&Slot) -> bool) -> Area {
        Area::new(self.menu, self.menu.slots.iter().filter(|s| f(s)).map(|s| s.id).collect())
    }
    /// `playerInvSlots`, in the order asked for
    pub fn player_slots(&self, wanted: impl IntoIterator<Item = usize>) -> Area {
        let find = |i: usize| self.menu.slots.iter().rev().find(|s| s.player_slot() == Some(i)).map(|s| s.id);
        Area::new(self.menu, wanted.into_iter().filter_map(find).collect())
    }
    pub fn focused(&self) -> Area {
        let focused = mc::focused_slot().map(|s| s.id);
        self.matching(|s| Some(s.id) == focused)
    }
    pub fn player_storage(&self) -> Area {
        self.player_slots(9..36)
    }
    pub fn player_hotbar(&self) -> Area {
        self.player_slots(0..9)
    }
    pub fn player_offhand(&self) -> Area {
        self.player_slots([40])
    }
    pub fn player_hands(&self) -> Area {
        self.player_slots([mc::selected_slot()]).plus(self.menu, &self.player_offhand())
    }
    pub fn locked(&self) -> Area {
        self.player_slots(lock::locked_slots())
    }
    fn storage(&self, wanted: u32) -> Area {
        if self.types & wanted == 0 {
            return Area::default();
        }
        let horse = self.types & HORSE_STORAGE != 0;
        self.matching(|s| s.player_slot().is_none() && !(horse && s.kind != MenuSlotKind::Storage))
    }
    pub fn item_storage(&self) -> Area {
        self.storage(SORTABLE_STORAGE | NO_SORTING_STORAGE)
    }
    pub fn sortable_storage(&self) -> Area {
        self.storage(SORTABLE_STORAGE)
    }
    pub fn crafting(&self) -> Area {
        self.matching(|s| s.kind == MenuSlotKind::CraftingGrid)
    }
    pub fn disabled(&self) -> Area {
        let hint = hints::get(&hints::menu_class(&self.menu.kind, self.menu.creative));
        let grid = |s: &Slot| matches!(s.kind, MenuSlotKind::CraftingGrid | MenuSlotKind::Result);
        self.matching(|s| s.hidden || s.x < 0 || s.y < 0 || (hint.ignore_crafting_grid && grid(s)))
    }
    pub fn plus(&self, areas: &[Area]) -> Area {
        areas.iter().fold(Area::default(), |a, b| a.plus(self.menu, b))
    }
    pub fn minus(&self, area: &Area, areas: &[Area]) -> Area {
        areas.iter().fold(Area::new(self.menu, area.slots.clone()), |a, b| a.minus(self.menu, b))
    }
    /// Storage, hotbar and offhand without the locked slots
    pub fn supplies(&self) -> Area {
        self.minus(&self.plus(&[self.player_storage(), self.player_hotbar(), self.player_offhand()]), &[self.locked()])
    }
}

// ---- AdvancedContainer ----

/// Plans clicks on the open menu and makes them.
pub struct Advanced {
    pub menu: Menu,
    planner: Planner,
}
impl Advanced {
    pub fn create() -> Option<Advanced> {
        let mut menu = mc::container()?;
        if menu.creative {
            // the player's own menu, whose slots are all there on every tab
            menu.creative = false;
            menu.slots.iter_mut().for_each(|s| s.hidden = false);
        }
        let planner = Planner::new(Tracker { cursor: mc::cursor_stack(), slots: menu.slots.iter().map(Slot::item).collect(), ..Tracker::default() });
        Some(Advanced { menu, planner })
    }
    fn report(done: Result<(), String>) {
        if let Err(e) = done {
            log::debug(format_args!("{e}"));
            mc::chat(&e);
        }
    }
    pub fn tracker(&mut self, f: impl FnOnce(&Areas<'_>, &mut Tracker) -> Result<(), String>) {
        let areas = Areas::new(&self.menu);
        let mut done = Ok(());
        let planned = self.planner.tracker(|t| {
            let before = t.clone();
            done = f(&areas, t);
            if done.is_err() {
                *t = before;
            }
        });
        Self::report(done.and(planned));
    }
    pub fn clean_cursor(&mut self) {
        let menu = &self.menu;
        let done = self.planner.sandbox(|s| {
            if s.items.cursor.is_empty() {
                return;
            }
            let a = Areas::new(menu);
            let locked = [a.locked()];
            put(menu, s, &a.minus(&a.focused(), &locked), false);
            let main = [a.player_hands(), a.player_hotbar(), a.player_storage()];
            put(menu, s, &a.minus(&a.plus(&main), &locked), true);
            let all = [a.player_storage(), a.player_hotbar(), a.player_offhand()];
            put(menu, s, &a.minus(&a.plus(&all), &locked), false);
            put(menu, s, &a.item_storage(), true);
            put(menu, s, &a.item_storage(), false);
        });
        Self::report(done);
    }
    pub fn arrange(mut self, instant: bool) {
        let interval = if instant { 0 } else { clicker::interval() };
        match self.planner.clicks() {
            Ok(clicks) => clicker::clicks(clicks, interval),
            Err(e) => Self::report(Err(e)),
        }
    }
}
fn put(menu: &Menu, s: &mut Sandbox, area: &Area, skip_empty: bool) {
    for i in &area.slots {
        if s.items.cursor.is_empty() {
            return;
        }
        let slot = s.items.slots[*i].clone();
        if (skip_empty && slot.is_empty()) || !mc::can_insert(menu, *i, &slot.item) {
            continue;
        }
        if s.items.cursor.stackable_with(&slot) && !slot.is_full() {
            s.left(*i);
        }
    }
}
/// `AdvancedContainer.tracker`
pub fn tracker(instant: bool, f: impl FnOnce(&Areas<'_>, &mut Tracker) -> Result<(), String>) {
    if !mc::in_game() {
        return;
    }
    let Some(mut c) = Advanced::create() else { return };
    if !config::FORCE_NO_CLEAN_CURSOR.bool() {
        c.clean_cursor();
    }
    c.tracker(f);
    c.arrange(instant);
}
