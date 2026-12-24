//! `LockSlotsHandler`, and `LockedSlotKeeper`, which keeps picked up items out of locked empty slots.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use crate::canvas::Canvas;
use crate::containers::Areas;
use crate::item::ItemStack;
use crate::mc::Slot;
use crate::overlay::{self, LOCK, Places};
use crate::{actions, autorefill, clicker, config, loader, log, mc};

thread_local! {
    static LOCKED: RefCell<BTreeSet<usize>> = const { RefCell::new(BTreeSet::new()) };
    static LAST_CLICK: Cell<Option<i32>> = const { Cell::new(None) };
    static SHOWS_CONFIG: Cell<bool> = const { Cell::new(false) };
    static CLICKED: Cell<bool> = const { Cell::new(false) };
    static CLEARS: Cell<bool> = const { Cell::new(false) };
}
/// Menu slot numbers of the player's own menu, in the order of the inventory
pub fn menu_slot(inventory: usize) -> usize {
    match inventory {
        0..=8 => inventory + 36,
        36..=39 => 44 - inventory,
        40 => 45,
        i => i,
    }
}
fn inventory_slot(menu: i32) -> Option<usize> {
    Some(match menu {
        36..=44 => menu as usize - 36,
        5..=8 => 44 - menu as usize,
        45 => 40,
        9..=35 => menu as usize,
        _ => return None,
    })
}

fn enabled() -> bool {
    config::ENABLE_LOCK_SLOTS.bool() && !config::LOCK_SLOTS_QUICK_DISABLE.pressing()
}
/// `lockedInvSlots`
pub fn locked_slots() -> Vec<usize> {
    if enabled() { stored() } else { Vec::new() }
}
pub fn stored() -> Vec<usize> {
    LOCKED.with_borrow(|l| l.iter().copied().collect())
}
pub fn store(slots: impl IntoIterator<Item = usize>) {
    LOCKED.set(slots.into_iter().collect());
}
pub fn is_locked(inventory: usize) -> bool {
    enabled() && LOCKED.with_borrow(|l| l.contains(&inventory))
}
pub fn is_locked_slot(slot: &Slot) -> bool {
    slot.player_slot().is_some_and(is_locked)
}
/// The slot a click of the player's own is on, `None` when no such click is going on
pub fn set_last_click(slot: Option<i32>) {
    LAST_CLICK.set(slot);
}
pub fn click_running() -> bool {
    LAST_CLICK.get().is_some()
}
fn allowed(slot: i32, otherwise: impl FnOnce() -> bool) -> bool {
    if slot == -1 || slot == -999 {
        return true;
    }
    let clicked = LAST_CLICK.get().and_then(|i| mc::container()?.slots.get(usize::try_from(i).ok()?).map(is_locked_slot));
    let locked = clicked.unwrap_or_else(|| inventory_slot(slot).is_some_and(is_locked));
    !locked || otherwise()
}
/// `isQMoveActionAllowed`
pub fn quick_move_allowed(slot: i32) -> bool {
    allowed(slot, || !(config::LOCK_SLOTS_DISABLE_USER_INTERACTION.bool() || config::LOCKED_SLOTS_DISABLE_QUICK_MOVE_THROW.bool()))
}
/// `isHotbarQMoveActionAllowed` for the drop key
pub fn drop_allowed(hotbar: usize) -> bool {
    allowed(hotbar as i32 + 36, || {
        !config::LOCKED_SLOTS_DISABLE_THROW_FOR_NON_STACKABLE.bool() || player_stack(hotbar + 36).item.max_count() > 1
    })
}
/// The mixin on `slotClicked`: false when the click is not to be made
pub fn click_allowed(slot: Option<i32>, button: i32, swap: bool) -> bool {
    set_last_click(slot);
    if slot.is_none() || !config::LOCK_SLOTS_DISABLE_USER_INTERACTION.bool() {
        return true;
    }
    let on = mc::container().and_then(|m| m.slots.get(usize::try_from(slot?).ok()?).map(is_locked_slot)).unwrap_or(false);
    !(on || (swap && usize::try_from(button).is_ok_and(is_locked)))
}

fn places() -> Places {
    let Some(menu) = overlay::open_menu() else { return Places::new() };
    menu.slots.iter().filter(|s| !s.hidden).filter_map(|s| Some((s.player_slot()?, (s.x, s.y)))).collect()
}
pub fn tick() {
    if !enabled() {
        return;
    }
    if !mc::screen().is_container() {
        show_config(false);
        CLICKED.set(false);
    } else if CLICKED.get() {
        LOCKED.with_borrow_mut(|l| overlay::swipe(l, &places(), CLEARS.get()));
    }
}
fn show_config(on: bool) {
    if SHOWS_CONFIG.replace(on) && !on {
        loader::save_locked();
    }
}
/// `onCancellableInput`
pub fn on_input() -> bool {
    if !enabled() || !mc::screen().is_container() {
        return false;
    }
    if config::LOCK_SLOTS_CONFIG_SWITCH_TYPE.choice() == "TOGGLE" {
        if config::LOCK_SLOTS_SWITCH_CONFIG_MODIFIER.activated() {
            show_config(!SHOWS_CONFIG.get());
        }
    } else {
        show_config(config::LOCK_SLOTS_SWITCH_CONFIG_MODIFIER.pressing() || config::LOCK_SLOTS_QUICK_CONFIG_KEY.pressing());
    }
    let now = (SHOWS_CONFIG.get() && config::LOCK_SLOTS_CONFIG_KEY.pressing()) || config::LOCK_SLOTS_QUICK_CONFIG_KEY.pressing();
    if now == CLICKED.get() {
        return false;
    }
    if !now {
        CLICKED.set(false);
        return true;
    }
    let Some(slot) = overlay::place_under_mouse(&places()) else { return false };
    CLICKED.set(true);
    CLEARS.set(LOCKED.with_borrow(|l| l.contains(&slot)));
    true
}

// ---- drawing ----

fn each(mut f: impl FnMut(bool, i32, i32)) {
    let (left, top) = overlay::corner();
    LOCKED.with_borrow(|l| places().iter().for_each(|(i, (x, y))| f(l.contains(i), left + x, top + y)));
}
fn fill_slot(c: &mut Canvas, x: i32, y: i32) {
    c.fill(x, y, x + 16, y + 16, config::SHOW_LOCKED_SLOTS_BG_COLOR.color());
}
fn picture() -> crate::canvas::Sprite {
    LOCK.step(1, config::LOCKED_SLOTS_FOREGROUND_STYLE.int() - 1)
}
pub fn background(c: &mut Canvas) {
    if !config::ENABLE_LOCK_SLOTS.bool() || !config::SHOW_LOCKED_SLOTS_BACKGROUND.bool() || SHOWS_CONFIG.get() || mc::screen_hint().ignore {
        return;
    }
    each(|locked, x, y| {
        if locked {
            fill_slot(c, x, y);
        }
    });
}
pub fn foreground(c: &mut Canvas) {
    if !enabled() {
        return;
    }
    if SHOWS_CONFIG.get() {
        each(|locked, x, y| {
            if locked {
                fill_slot(c, x, y);
            } else {
                c.sprite_centered(LOCK.step(-1, 0), x + 8, y + 8);
            }
        });
    }
    if config::SHOW_LOCKED_SLOTS_FOREGROUND.bool() && !mc::screen_hint().ignore {
        each(|locked, x, y| {
            if locked {
                c.sprite_centered(picture(), x + 8, y + 8);
            }
        });
    }
}
/// The frames in the hotbar; `x` and `y` are its first slot's item
pub fn hotbar(c: &mut Canvas, x: i32, y: i32) {
    if !config::ALSO_SHOW_LOCKED_SLOTS_IN_HOTBAR.bool() || !enabled() {
        return;
    }
    let (selected, color) = (mc::selected_slot() as i32, config::SHOW_LOCKED_SLOTS_HOTBAR_COLOR.color());
    for i in stored().into_iter().filter(|i| *i < 9).map(|i| i as i32) {
        let x = x + i * 20;
        let mut fill = |l: i32, t: i32, r: i32, b: i32| c.fill(x + l, y + t, x + r, y + b, color);
        match i - selected {
            -1 => {
                fill(-2, -2, 16, 0);
                fill(-2, 16, 16, 18);
                fill(-2, 0, 0, 16);
            }
            1 => {
                fill(0, -2, 16, 0);
                fill(0, 16, 16, 18);
                fill(16, -2, 18, 18);
            }
            0 => {
                fill(-4, -4, 20, 0);
                fill(-4, 0, 0, 16);
                fill(-4, 16, 20, 20);
                fill(16, 0, 20, 16);
            }
            _ => {
                fill(-2, -2, 16, 0);
                fill(-2, 16, 16, 18);
                fill(-2, 0, 0, 16);
                fill(16, -2, 18, 18);
            }
        }
        if config::SHOW_LOCKED_SLOTS_FOREGROUND.bool() {
            c.sprite_centered(picture(), x + 8, y + 8);
        }
    }
}

// ---- LockedSlotKeeper ----

type Set = BTreeSet<usize>;
#[derive(Default)]
struct Keeper {
    screen_opening: bool,
    joined: bool,
    ticks_after_join: i32,
    /// Slots of the player's own menu
    empty_locked: Set,
    empty_free: Set,
    empty_free_hotbar: Set,
    ignored: Set,
    keep_empty: Set,
}
thread_local! {
    static KEEPER: RefCell<Keeper> = RefCell::default();
    static WORKING: Cell<bool> = const { Cell::new(false) };
    static PICKING: Cell<bool> = const { Cell::new(false) };
}
pub fn keeper_working() -> bool {
    WORKING.get()
}
pub fn set_picking(on: bool) {
    PICKING.set(on);
}
/// `isMultiPlayer`: in one's own world the game itself passes the locked slots by
pub fn multiplayer() -> bool {
    config::FORCE_SERVER_METHOD_FOR_LOCKED_SLOTS.bool() || !mc::own_world()
}
/// A stack of the player's own menu
pub fn player_stack(slot: usize) -> ItemStack {
    inventory_slot(slot as i32).map_or_else(ItemStack::EMPTY, mc::inventory_stack)
}
fn is_empty(slot: usize) -> bool {
    player_stack(slot).is_empty()
}
fn own_menu() -> Option<crate::mc::Menu> {
    mc::container().filter(|m| m.kind == "inventory" && !m.creative)
}

/// `emptyLockedSlots`, `emptyNonLockedSlots`
pub fn empty_slots() -> (Vec<usize>, Vec<usize>) {
    KEEPER.with_borrow(|k| (k.empty_locked.iter().copied().collect(), k.empty_free.iter().copied().collect()))
}
pub fn on_join() {
    if multiplayer() {
        KEEPER.with_borrow_mut(|k| (k.ticks_after_join, k.joined) = (0, true));
    }
}
pub fn keeper_tick() {
    if !config::ENABLE_LOCK_SLOTS.bool() || config::LOCKED_SLOTS_ALLOW_PICKUP_INTO_EMPTY.bool() || !multiplayer() {
        return;
    }
    let (joined, ticks) = KEEPER.with_borrow(|k| (k.joined, k.ticks_after_join));
    if joined {
        let empty = mc::container().is_none_or(|m| m.creative || m.slots.iter().all(|s| s.stack.is_none()));
        if ticks > config::LOCKED_SLOTS_DELAY_KEEPER_REINIT_TICKS.int() || !empty {
            init_keeper();
            KEEPER.with_borrow_mut(|k| (k.ticks_after_join, k.joined) = (0, false));
            return;
        }
        KEEPER.with_borrow_mut(|k| k.ticks_after_join += 1);
    }
    if mc::screen().serial.is_some() {
        KEEPER.with_borrow_mut(|k| k.screen_opening = true);
    } else if KEEPER.with_borrow_mut(|k| std::mem::take(&mut k.screen_opening)) {
        init_keeper();
    } else if own_menu().is_some() {
        WORKING.set(true);
        let mut k = KEEPER.take();
        check_new_items(&mut k);
        KEEPER.set(k);
        WORKING.set(false);
    }
}
pub fn init_keeper() {
    if WORKING.get() || !multiplayer() {
        return;
    }
    let menu = mc::container();
    KEEPER.with_borrow_mut(|k| {
        k.empty_locked.clear();
        k.empty_free.clear();
        k.empty_free_hotbar.clear();
        let Some(menu) = menu.filter(|m| !m.creative) else { return };
        let a = Areas::new(&menu);
        let empty = |i: &usize| menu.slots[*i].stack.is_none();
        k.empty_locked.extend(a.locked().slots.into_iter().filter(empty));
        let free = a.minus(&a.plus(&[a.player_storage(), a.player_hotbar()]), &[a.locked()]);
        k.empty_free.extend(free.slots.into_iter().filter(empty));
        if config::LOCKED_SLOTS_EMPTY_HOTBAR_AS_SEMI_LOCKED.bool() {
            let hotbar = a.player_hotbar().slots.into_iter().filter(|i| empty(i) && !k.empty_locked.contains(i));
            k.empty_free_hotbar.extend(hotbar);
        }
    });
}
fn check_new_items(k: &mut Keeper) {
    let mut free: Vec<usize> = k.empty_free.iter().copied().collect();
    let mut filled = Set::new();
    for slot in k.empty_locked.clone() {
        if is_empty(slot) {
            continue;
        }
        if k.ignored.remove(&slot) {
            filled.insert(slot);
            continue;
        }
        autorefill::skip_tick();
        if free.is_empty() {
            log::trace(format_args!("Throwing away {slot} since there no free unlocked slots"));
            clicker::throw(slot as i32);
        } else {
            let target = free.remove(0);
            move_item(slot, target);
            k.empty_free_hotbar.remove(&target);
        }
    }
    if !filled.is_empty() {
        let keep = std::mem::take(&mut k.keep_empty);
        k.empty_locked.retain(|s| !filled.contains(s) || keep.contains(s));
    } else if config::LOCKED_SLOTS_EMPTY_HOTBAR_AS_SEMI_LOCKED.bool() && !k.empty_free.is_empty() && !k.empty_free_hotbar.is_empty() {
        k.empty_free_hotbar.extend(k.keep_empty.iter().copied());
        check_hotbar(k, &mut free);
        k.ignored.extend(k.keep_empty.iter().copied());
        if !free.is_empty() {
            check_hotbar(k, &mut free);
        }
        k.keep_empty.clear();
    }
    k.empty_free = free.into_iter().collect();
}
fn check_hotbar(k: &mut Keeper, free: &mut Vec<usize>) {
    if free.iter().all(|s| k.empty_free_hotbar.contains(s)) {
        return;
    }
    let mut filled = Set::new();
    for slot in k.empty_free_hotbar.clone() {
        let stack = player_stack(slot);
        if stack.is_empty() {
            continue;
        }
        if blacklisted(&stack) {
            filled.insert(slot);
            autorefill::skip_tick();
        } else if k.ignored.remove(&slot) {
            autorefill::skip_tick();
            filled.insert(slot);
        } else if !free.is_empty() {
            autorefill::skip_tick();
            clicker::swap(free.remove(0) as i32, slot as i32 - 36);
        }
    }
    k.empty_free_hotbar.retain(|s| !filled.contains(s) || k.keep_empty.contains(s));
}
fn move_item(slot: usize, target: usize) {
    actions::clean_cursor();
    if (36..45).contains(&slot) {
        clicker::swap(target as i32, slot as i32 - 36);
    } else {
        clicker::left(slot as i32);
        clicker::left(target as i32);
    }
}
fn blacklist() -> Vec<String> {
    config::LOCKED_SLOTS_EMPTY_HOTBAR_BLACKLIST.text().split(',').map(|s| s.trim().to_owned()).collect()
}
fn listed(list: &[String], id: &str) -> bool {
    let namespace = id.split(':').next().unwrap_or_default();
    list.iter().any(|s| s == namespace || s == id || (s.contains(['*', '?']) && wildcard(s, id)))
}
/// `isIgnored`: items that may be picked up into empty hotbar slots
pub fn blacklisted(stack: &ItemStack) -> bool {
    listed(&blacklist(), stack.item.id())
}
/// `JWildcard`
pub fn wildcard(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let mut row = vec![false; t.len() + 1];
    row[0] = true;
    for c in p {
        let old = row.clone();
        for i in 0..=t.len() {
            row[i] = match c {
                '*' => old[i] || (i > 0 && row[i - 1]),
                _ => i > 0 && old[i - 1] && (c == '?' || c == t[i - 1]),
            };
        }
    }
    row[t.len()]
}

/// `addIgnoredHotbarSlotId`
pub fn ignore_creative_slot(slot: usize) {
    if PICKING.get() && multiplayer() {
        KEEPER.with_borrow_mut(|k| k.ignored.insert(slot));
    }
}
/// `ignoredSelectedHotbarSlot`: a picked block goes to the hand, or the first empty hotbar slot
pub fn ignore_picked_slot() {
    if !PICKING.get() || !multiplayer() {
        return;
    }
    let hand = mc::selected_slot() + 36;
    let found = if is_empty(hand) { hand } else { (36..45).find(|s| *s != hand && is_empty(*s)).unwrap_or(hand) };
    KEEPER.with_borrow_mut(|k| k.ignored.insert(found));
}
/// `ignoreSelectedHotbarSlotForHandSwap`
pub fn ignore_hand_swap() {
    if !config::LOCKED_SLOTS_EMPTY_HOTBAR_AS_SEMI_LOCKED.bool() || !multiplayer() || mc::container().is_none_or(|m| m.creative) {
        return;
    }
    let hand = mc::selected_slot() + 36;
    let hand_empty = is_empty(hand);
    KEEPER.with_borrow_mut(|k| {
        if !is_empty(45) {
            if hand_empty {
                k.ignored.insert(hand);
                // the original asks with the menu's number here, which no locked slot has
                if is_locked(hand) {
                    k.empty_locked.insert(hand);
                } else if !k.empty_locked.contains(&hand) {
                    k.empty_free_hotbar.insert(hand);
                }
            }
        } else if !hand_empty {
            if is_locked(hand - 36) {
                k.empty_locked.insert(hand);
            }
            if !k.empty_locked.contains(&hand) {
                k.empty_free_hotbar.insert(hand);
                k.empty_free.insert(hand);
            }
            k.keep_empty.insert(hand);
            k.ignored.insert(hand);
        }
    });
}
/// What the game's server thread has to know for `getFreeSlot`
struct Shared {
    on: bool,
    player: Option<u128>,
    semi: bool,
    creative: bool,
    locked: Vec<usize>,
    blacklist: Vec<String>,
}
static SHARED: std::sync::Mutex<Shared> = std::sync::Mutex::new(Shared { on: false, player: None, semi: false, creative: false, locked: Vec::new(), blacklist: Vec::new() });
/// Once a tick on the client
pub fn share() {
    let on = config::ENABLE_LOCK_SLOTS.bool() && !config::LOCKED_SLOTS_ALLOW_PICKUP_INTO_EMPTY.bool() && !config::FORCE_SERVER_METHOD_FOR_LOCKED_SLOTS.bool();
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    shared.on = on;
    if on {
        shared.player = mc::player().and_then(|p| mc::host(|h| p.entity().known_uuid(h))).flatten();
        shared.semi = config::LOCKED_SLOTS_EMPTY_HOTBAR_AS_SEMI_LOCKED.bool();
        shared.creative = mc::container().is_some_and(|m| m.creative);
        shared.locked = locked_slots();
        shared.blacklist = blacklist();
    }
}
/// `inventoryPlayer.equals(Minecraft.getInstance().player)`
pub fn is_self(player: u128) -> bool {
    SHARED.lock().unwrap_or_else(|e| e.into_inner()).player == Some(player)
}
/// The mixin on `getFreeSlot`, for one's own world: `None` leaves it to the game, -1 is no slot
pub fn free_slot(empty: &dyn Fn(usize) -> bool, added: Option<&str>) -> Option<i32> {
    let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if !shared.on {
        return None;
    }
    let locked = |i: &usize| shared.locked.contains(i);
    let only_hotbar = !shared.creative && !(9..36).any(|i| empty(i) && !locked(&i));
    let ignored = added.is_some_and(|id| listed(&shared.blacklist, id));
    let semi = shared.semi && !only_hotbar && !ignored && !shared.creative;
    Some((0..36).find(|i| !(semi && *i < 9) && !locked(i) && empty(*i)).map_or(-1, |i| i as i32))
}
