//! `ScrollingUtils`

use crate::containers::{Area, Areas, types};
use crate::diff::OUTSIDE;
use crate::item::{ItemStack, ItemType};
use crate::mc::{Menu, Slot};
use crate::{clicker, config, mc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum How {
    Plain,
    LeaveLast,
    Spread,
    Throw,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum To {
    Chest,
    Player,
    Both,
}

type Test<'a> = &'a mut dyn FnMut(&ItemStack) -> bool;
/// Which slots `findSlotOrEmpty` looks at, and in what order
#[derive(Clone, Copy, Default)]
struct Find {
    first: Option<usize>,
    last: Option<usize>,
    empty: bool,
    /// The last that fits, not the first
    not_first: bool,
    empty_first: bool,
}
fn find(menu: &Menu, area: &Area, how: Find, test: Test<'_>) -> Option<usize> {
    let item = |i: usize| menu.slots[i].item();
    let (mut found, mut empty) = (None, None);
    if let Some(first) = how.first.filter(|i| test(&item(*i)) && area.slots.contains(i)) {
        found = Some(first);
    } else {
        for i in area.slots.iter().copied().filter(|i| Some(*i) != how.last) {
            let stack = item(i);
            if test(&stack) {
                found = Some(i);
                if !how.not_first {
                    break;
                }
            } else if empty.is_none() && stack.is_empty() {
                empty = Some(i);
            }
        }
        if let Some(last) = how.last.filter(|i| found.is_none() && !how.empty && area.slots.contains(i))
            && test(&item(last))
        {
            found = Some(last);
        }
    }
    if how.empty_first && empty.is_some() {
        return empty;
    }
    found.or(if how.empty { empty } else { None })
}
/// `findTargetAndDo`
fn target(menu: &Menu, area: &Area, item: &ItemType) -> Option<usize> {
    find(menu, area, Find { empty: true, ..Find::default() }, &mut |s| !s.is_full() && s.item == *item)
}
/// `findTargetSpreadingAndDo`: an empty slot, else the least filled one
fn spread_target(menu: &Menu, area: &Area, item: &ItemType) -> Option<usize> {
    let (mut found, mut least) = (None, 64);
    for i in &area.slots {
        let s = menu.slots[*i].item();
        if !s.is_full() && s.item == *item && s.count < least {
            least = s.count;
            found = Some(*i);
        } else if s.is_empty() {
            return Some(*i);
        }
    }
    found
}
fn left(i: usize) {
    clicker::left(i as i32);
}
fn right(i: usize) {
    clicker::right(i as i32);
}

/// Where items come from and go to
struct Env {
    menu: Menu,
    player: Area,
    chest: Area,
    target: Area,
    /// Storage, hotbar and offhand, locked or not
    full_player: Area,
}
impl Env {
    fn new(to: To) -> Option<Env> {
        let menu = mc::container()?;
        let a = Areas::new(&menu);
        if a.types & types::CREATIVE != 0 || a.types & (types::SORTABLE_STORAGE | types::NO_SORTING_STORAGE | types::CRAFTING) == 0 {
            return None;
        }
        let hotbar = config::INCLUDE_HOTBAR_MODIFIER.pressing() != config::ALWAYS_INCLUDE_HOTBAR.bool();
        let full_player = a.plus(&[a.player_storage(), a.player_hotbar(), a.player_offhand()]);
        let player = a.minus(&if hotbar { full_player.clone() } else { a.player_storage() }, &[a.locked()]);
        let chest = a.item_storage();
        let target = a.minus(if to == To::Player { &player } else { &chest }, &[a.disabled()]);
        Some(Env { player, chest, target, full_player, menu })
    }
    fn source(&self, to: To) -> Area {
        match to {
            To::Chest => self.player.clone(),
            To::Player => self.chest.clone(),
            To::Both => self.player.plus(&self.menu, &self.chest),
        }
    }
    /// Source and target of `withFocusedStackSingleItemDo`: a locked slot takes part when it is the one pointed at
    fn single(&self, to: To, slot: usize) -> (Area, Area) {
        let (mut source, mut target) = (self.source(to), self.target.clone());
        if !config::LOCK_SLOTS_DISABLE_USER_INTERACTION.bool() && self.full_player.slots.contains(&slot) {
            let focused = Area { slots: vec![slot], rectangle: None };
            if to == To::Player {
                target = target.plus(&self.menu, &focused);
            } else {
                source = source.plus(&self.menu, &focused);
            }
        }
        (source, target)
    }
    fn refresh(&mut self) {
        if let Some(menu) = mc::container() {
            self.menu = menu;
        }
    }
    /// `pickUpNewStackIfEmpty`
    fn pick_up_next(&mut self, item: &ItemType, to: To, leave_last: bool) {
        self.refresh();
        if !mc::cursor_stack().item.is_empty() {
            return;
        }
        let source = if leave_last && to == To::Both { self.chest.clone() } else { self.source(to) };
        let least = if leave_last { 2 } else { 1 };
        let fits = |i: &&usize| {
            let s = self.menu.slots[**i].item();
            s.count >= least && !s.is_empty() && s.item == *item
        };
        if let Some(i) = source.slots.iter().find(fits) {
            left(*i);
            if leave_last {
                right(*i);
            }
        }
    }
}
pub fn run(to_chest: bool, full: bool, how: How) {
    let to = match how {
        How::Throw => To::Both,
        _ if to_chest => To::Chest,
        _ => To::Player,
    };
    let Some(mut env) = Env::new(to) else { return };
    let cursor = mc::cursor_stack().item;
    if cursor.is_empty() {
        if let Some(slot) = mc::focused_slot() {
            from_slot(&mut env, &slot, to, full, how);
        }
        return;
    }
    match how {
        How::Throw => (if full { clicker::left } else { clicker::right })(OUTSIDE),
        How::Spread => spread_target(&env.menu, &env.target, &cursor).into_iter().for_each(right),
        _ => target(&env.menu, &env.target, &cursor).into_iter().for_each(if full { left } else { right }),
    }
    let next = full || matches!(how, How::Throw | How::Spread) || config::SCROLL_AUTO_PICKUP_NEXT_FOR_SINGLE.bool();
    if next {
        env.pick_up_next(&cursor, to, how == How::LeaveLast);
    }
}
fn from_slot(env: &mut Env, slot: &Slot, to: To, full: bool, how: How) {
    let stack = slot.item();
    // single items of things that don't stack go as whole stacks
    let single = !full && how != How::Spread && (how == How::Throw || stack.item.max_count() > 1);
    let how = if !full && !single && how == How::LeaveLast { How::Plain } else { how };
    if single {
        let (source, target_area) = env.single(to, slot.id);
        let item = stack.item;
        let order = Find { first: Some(slot.id), ..Find::default() };
        let least = if how == How::LeaveLast { 2 } else { 1 };
        // an empty slot has no type, so without a count test it would match an empty item
        let from = find(&env.menu, &source, order, &mut |s| s.item == item && (least == 1 || s.count >= least));
        if how == How::Throw {
            if let Some(from) = from {
                left(from);
                clicker::right(OUTSIDE);
                left(from);
            }
            return;
        }
        let onto = find(&env.menu, &target_area, Find { empty: true, ..order }, &mut |s| !s.is_full() && s.item == item);
        if let (Some(from), Some(onto)) = (from, onto) {
            left(from);
            right(onto);
            if how == How::Plain || !mc::cursor_stack().is_empty() {
                left(from);
            }
        }
        return;
    }
    let item = if config::IGNORE_DURABILITY.bool() {
        stack.item.ignoring_durability()
    } else {
        let item = ItemType::clone(&stack.item);
        item.set_ignore_durability(false);
        item
    };
    let source = env.source(to);
    let order = Find { last: Some(slot.id), ..Find::default() };
    let onto = match how {
        How::Throw => None,
        How::Spread => {
            let mut least = 65;
            find(&env.menu, &env.target, Find { empty: true, not_first: true, empty_first: true, ..Find::default() }, &mut |s| {
                let fits = s.count < least && s.item == item;
                least = if fits { s.count } else { least };
                fits
            })
        }
        _ => target(&env.menu, &env.target, &item),
    };
    let mut count = stack.count - 1;
    let from = find(&env.menu, &source, order, &mut |s| {
        let fits = s.item == item && (how != How::LeaveLast || s.count > 1);
        count = if fits { s.count } else { count };
        fits
    });
    let Some(from) = from else { return };
    if how == How::Throw {
        clicker::throw(from as i32);
        return;
    }
    let Some(onto) = onto else { return };
    left(from);
    match how {
        How::Plain => {
            left(onto);
            left(from);
        }
        How::LeaveLast => {
            right(from);
            left(onto);
            if !mc::cursor_stack().is_empty() {
                left(from);
            }
        }
        How::Spread if !full => {
            right(onto);
            left(from);
        }
        _ => {
            right(onto);
            for _ in 1..count {
                env.refresh();
                spread_target(&env.menu, &env.target, &item).into_iter().for_each(right);
            }
            if !mc::cursor_stack().is_empty() {
                left(from);
            }
        }
    }
}
