//! `GlobalInputHandler`: the keys held, in the order they went down, and the hotkeys on them.

use std::cell::{Cell, RefCell};

use crate::config::options::{Kind, Opt, Settings};
use crate::{actions, autorefill, config, gui, lock, mc, profiles, villagers};

pub const PRESS: i32 = 1;
pub const RELEASE: i32 = 0;
pub const MOUSE_LEFT: i32 = -100;
pub const MOUSE_RIGHT: i32 = -98;
pub const SCROLL_UP: i32 = -10000;
pub const SCROLL_DOWN: i32 = -10001;
pub const SCROLL_LEFT: i32 = -10002;
pub const SCROLL_RIGHT: i32 = -10003;
pub const ESCAPE: i32 = 41;
pub const SHIFTS: [i32; 2] = [225, 229];
pub const CONTROLS: [i32; 2] = [224, 228];
pub const ALTS: [i32; 2] = [226, 230];
pub const KEY_Q: i32 = 20;

thread_local! {
    static HELD: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static BEFORE: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static LAST: Cell<(i32, i32)> = const { Cell::new((-1, i32::MIN)) };
    static ASSIGNING: RefCell<Option<Assigning>> = const { RefCell::new(None) };
}

/// The code of a key by vanilla's name (`key.keyboard.left.shift`)
pub fn named(name: &str) -> i32 {
    let name = name.strip_prefix("key.keyboard.").unwrap_or(name);
    let name = name.replace("keypad.", "kp.").replace("win", "super").replace('.', "_").to_uppercase();
    config::options::key_code(&name).unwrap_or(0)
}
/// GLFW's mouse button to the config's number
pub fn mouse_code(glfw: i32) -> i32 {
    match glfw {
        0 => MOUSE_LEFT,
        1 => MOUSE_RIGHT,
        2 => -99,
        n => n - 100,
    }
}

fn valid_screen(settings: &Settings) -> bool {
    settings.context.valid(mc::screen().id.is_empty())
}
fn activated(keys: &[i32], settings: &Settings) -> bool {
    let (_, action) = LAST.get();
    if keys.is_empty() || !settings.activate_on.valid(action) || !valid_screen(settings) {
        return false;
    }
    let held = if action == PRESS { &HELD } else { &BEFORE };
    held.with_borrow(|h| settings.validates(h, keys, true))
}
fn pressing(keys: &[i32], settings: &Settings) -> bool {
    !keys.is_empty() && valid_screen(settings) && HELD.with_borrow(|h| settings.validates(h, keys, false))
}
impl Opt {
    pub fn activated(self) -> bool {
        self.keybinds().iter().any(|(k, s)| activated(k, s))
    }
    pub fn pressing(self) -> bool {
        self.keybinds().iter().any(|(k, s)| pressing(k, s))
    }
}
/// `MainKeybind("LEFT_SHIFT", GUI_EXTRA)`
pub fn gui_shift() -> bool {
    !mc::screen().id.is_empty() && any(&SHIFTS)
}
pub fn any(keys: &[i32]) -> bool {
    HELD.with_borrow(|h| keys.iter().any(|k| h.contains(k)))
}
/// `shiftKey.isPressing()` and the like: that key alone
pub fn only(keys: &[i32]) -> bool {
    HELD.with_borrow(|h| !h.is_empty() && h.iter().all(|k| keys.contains(k)))
}
pub fn forget_all() {
    HELD.with_borrow_mut(Vec::clear);
}
pub fn last() -> (i32, i32) {
    LAST.get()
}

// ---- assigning a key ----

struct Assigning {
    set: Box<dyn FnMut(Vec<i32>)>,
    normal_modifiers: bool,
    pressed_first: bool,
    ignore_left: bool,
    id: u64,
}
/// `currentAssigningKeybind = …`; `id` tells the button if it is still its turn
pub fn assign(id: u64, normal_modifiers: bool, set: impl FnMut(Vec<i32>) + 'static) {
    ASSIGNING.set(Some(Assigning { set: Box::new(set), normal_modifiers, pressed_first: false, ignore_left: true, id }));
}
pub fn assigning() -> Option<u64> {
    ASSIGNING.with_borrow(|a| a.as_ref().map(|a| a.id))
}
pub fn stop_assigning() {
    ASSIGNING.set(None);
}
fn handle_assign() -> bool {
    let Some(mut a) = ASSIGNING.take() else { return false };
    let held = HELD.with_borrow(Clone::clone);
    let keys = if a.normal_modifiers { config::options::normal_modifiers(&held) } else { held };
    let (key, action) = LAST.get();
    let mut keep = true;
    if action == PRESS {
        if !(key == MOUSE_LEFT && a.ignore_left) {
            a.pressed_first = true;
            keep = key != ESCAPE;
            (a.set)(if keep { keys } else { Vec::new() });
        }
    } else {
        if key == MOUSE_LEFT {
            a.ignore_left = false;
        }
        keep = !(keys.is_empty() && a.pressed_first);
    }
    if keep {
        ASSIGNING.set(Some(a));
    }
    true
}

/// `onKey`, `onMouseButton`: true when the game is not to have it
pub fn on_key(key: i32, action: i32) -> bool {
    HELD.with_borrow(|h| BEFORE.set(h.clone()));
    let pressed = action == PRESS;
    let repeat = HELD.with_borrow_mut(|h| {
        let has = h.contains(&key);
        if pressed && !has {
            h.push(key);
        } else if !pressed {
            h.retain(|k| *k != key);
        }
        pressed && has
    });
    if repeat {
        return false;
    }
    LAST.set((key, action));
    if handle_assign() {
        return true;
    }
    if gui::config_screen_open() {
        return false;
    }
    if lock::on_input() || profiles::on_input() || villagers::on_input() || autorefill::on_input() {
        return true;
    }
    on_hotkey();
    check_toggles();
    if config::OPEN_CONFIG_MENU.activated() {
        gui::request(gui::Request::Config);
    }
    false
}
/// `BaseConfigScreenSettings.checkAll`: the options switched by a key
fn check_toggles() {
    let mut any = false;
    for opt in (0..config::ROWS.len()).map(|i| Opt(i as u16)) {
        let kind = &opt.row().kind;
        if !matches!(kind, Kind::Toggle(..)) || opt.state().main.keys == kind.default_keybind().keys || !opt.activated() {
            continue;
        }
        any = true;
        opt.toggle();
        let (word, color) = if opt.bool() { ("on", "#1f9716") } else { ("off", "#c60926") };
        let name = format!(r##"{{"translate":"inventoryprofiles.config.name.{}","color":"#20fdf6"}}"##, opt.key());
        let value = format!(r##"{{"translate":"libipn.common.gui.config.{word}","color":"{color}"}}"##);
        mc::show_json(&format!(r##"[{name},{{"text":" : ","color":"#FFFFFF"}},{value}]"##), "HOTBAR");
    }
    if any {
        config::save_file();
    }
}

/// `InputHandler` and `InventoryInputHandler`
fn on_hotkey() {
    if config::FOR_MODPACK_DEVS.bool() && config::GEN_TEST_ARENA.activated() {
        crate::developer::arena();
        return;
    }
    if config::RELOAD_CUSTOM_CONFIGS.activated() && mc::in_game() {
        crate::loader::reload(true);
    }
    if config::OPEN_GUI_EDITOR.activated() {
        gui::show_editor();
        return;
    }
    if inventory_hotkeys() {
        return;
    }
    if config::DEBUG.bool() && config::CLEAN_CURSOR.activated() {
        actions::clean_cursor();
    }
}
fn inventory_hotkeys() -> bool {
    if !mc::in_game() || !mc::screen().is_container() || mc::screen_hint().ignore || mc::menu_hint().ignore || crate::native::typing() {
        return false;
    }
    type Run = fn();
    let all: [(Opt, Run); 10] = [
        (config::SORT_INVENTORY, || actions::sort(actions::Order::Regular, false)),
        (config::SORT_INVENTORY_IN_COLUMNS, || actions::sort(actions::Order::Columns, false)),
        (config::SORT_INVENTORY_IN_ROWS, || actions::sort(actions::Order::Rows, false)),
        (config::MOVE_ALL_ITEMS, actions::move_match_at_cursor),
        (config::THROW_ALL_ITEMS, actions::throw_match),
        (config::DUMP_ITEM_NBT_TO_CHAT, actions::dump_item),
        (config::COPY_COMPONENTS, actions::copy_components),
        (config::COPY_ITEM_ID, actions::copy_id),
        (config::SCROLL_TO_CHEST, || actions::scroll(true)),
        (config::SCROLL_TO_INVENTORY, || actions::scroll(false)),
    ];
    match all.iter().find(|(key, _)| key.activated()) {
        Some((_, run)) => {
            run();
            true
        }
        None => false,
    }
}
/// `shiftAnd`, `ctrlAnd`: one of these keys and that one
pub fn both(keys: &[i32], key: i32) -> bool {
    HELD.with_borrow(|h| h.contains(&key) && h.iter().any(|k| keys.contains(k)))
}
