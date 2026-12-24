//! `GUIDEEditorScreen` with `HintManagementRenderer`: moves the buttons of the container screen it is over, which
//! stays open below it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::canvas::{Canvas, Op};
use crate::config_screen::{Rect, centered, inside, or_empty, paint_button, tr};
use crate::hints::{self, Hint};
use crate::{config, gui, input, mc, overlay};

const ROOT: &str = "inventoryprofiles.gui.editor";
const HUD_TEXT: u32 = 0xffe0_e0e0;
const HUD_LABEL: u32 = 0xff20_c0e0;
const HUD_TEXT_BG: u32 = 0x9050_5050;
const KEY_SPACE: i32 = 44;
/// Left, right, up, down: the arrow and its letter
const MOVES: [[i32; 2]; 4] = [[80, 4], [79, 7], [82, 26], [81, 22]];

/// `HintManagementRenderer`
#[derive(Clone, Copy)]
struct Pulse {
    tick: i32,
    alpha: i32,
    step: i32,
    ping: i32,
}
const PULSE: Pulse = Pulse { tick: 0, alpha: 0, step: 5, ping: 50 };

/// An option of the list; `true`: of the container, not the screen
type Row = (bool, &'static str);
#[derive(Clone, Copy)]
enum Act {
    Toggle(Row),
    Reset(Row),
}
struct Editor {
    /// The chosen button's place in `ORDER`
    selected: usize,
    screen: String,
    menu: String,
    /// `dirty` of either class's hints
    changed: bool,
    /// Ticks each arrow is held
    held: [i32; 4],
    pulses: HashMap<usize, Pulse>,
    hits: Vec<(Rect, Act)>,
}
thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static OPEN: Cell<bool> = const { Cell::new(false) };
}
pub fn is_open() -> bool {
    OPEN.get()
}
/// `f` with this screen as the open one, for all that asks what kind of screen it is
pub fn over<R>(f: impl FnOnce() -> R) -> R {
    if !is_open() {
        return f();
    }
    let real = mc::screen();
    let serial = real.serial.map(|s| s | 1 << 32);
    mc::set_screen(mc::Screen { id: "inventoryprofilesnext:editor".into(), menu: None, serial, ..real.clone() });
    let out = f();
    mc::set_screen(real);
    out
}

/// The buttons as the widgets list them (`hintableList`)
const ORDER: [&str; 17] = [
    "SHOW_EDITOR",
    "SETTINGS",
    "SORT_PLAYER",
    "SORT_COLUMNS_PLAYER",
    "SORT_ROWS_PLAYER",
    "SORT",
    "SORT_COLUMNS",
    "SORT_ROWS",
    "MOVE_TO_CONTAINER",
    "MOVE_TO_PLAYER",
    "CONTINUOUS_CRAFTING",
    "PROFILE_SELECTOR",
    "VILLAGER_DO_GLOBAL_TRADES",
    "VILLAGER_DO_GLOBAL_TRADES1",
    "VILLAGER_DO_GLOBAL_TRADES2",
    "VILLAGER_DO_LOCAL_TRADES",
    "VILLAGER_GLOBAL_BOOKMARK",
];
struct Target {
    place: usize,
    hint: &'static str,
    corner: gui::Corner,
    rect: Rect,
}
/// `allHintable`, those that show
fn targets() -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    for b in gui::buttons().iter().filter(|b| b.movable) {
        let Some(at) = ORDER.iter().position(|n| *n == b.hint) else { continue };
        // three groups of trades share a hint
        let place = at * 4 + out.iter().filter(|t| t.hint == b.hint).count();
        out.push(Target { place, hint: b.hint, corner: b.corner, rect: b.rect });
    }
    if let Some(rect) = gui::profile_bounds() {
        let place = ORDER.iter().position(|n| *n == "PROFILE_SELECTOR").unwrap_or(0) * 4;
        out.push(Target { place, hint: "PROFILE_SELECTOR", corner: gui::Corner::TopLeft, rect });
    }
    out.sort_by_key(|t| t.place);
    out
}
fn next(all: &[Target], now: usize, forward: bool) -> usize {
    let place = |t: &Target| t.place;
    if forward {
        all.iter().map(place).find(|p| *p > now).or(all.first().map(place)).unwrap_or(now)
    } else {
        // the first one is never reached going back
        let mut back = all.iter().map(place).rev().filter(|p| *p > 0);
        back.clone().find(|p| *p < now).or(back.next()).unwrap_or(now)
    }
}

pub fn open() {
    let menu = mc::container().map(|m| hints::menu_class(&m.kind, m.creative)).unwrap_or_default();
    let selected = next(&targets(), 0, true);
    EDITOR.set(Some(Editor { selected, screen: mc::screen_class(), menu, changed: false, held: [0; 4], pulses: HashMap::new(), hits: Vec::new() }));
    OPEN.set(true);
}
/// The screen went away without being closed
pub fn forget() {
    OPEN.set(false);
    EDITOR.set(None);
}
/// `closeScreen`
fn close() {
    let Some(e) = EDITOR.take() else { return };
    OPEN.set(false);
    if e.changed {
        let ids = (hints::get(&e.screen).id, hints::get(&e.menu).id);
        let screen = ids.0.or_else(|| ids.1.clone()).unwrap_or_else(|| "player-defined".into());
        let menu = ids.1.unwrap_or_else(|| screen.clone());
        hints::change(&e.screen, |h| h.id = Some(screen.clone()));
        hints::change(&e.menu, |h| h.id = Some(menu.clone()));
        let mut both = vec![screen, menu];
        both.dedup();
        hints::save(&both);
    }
    // the screen below starts anew
    gui::on_screen_open();
}

// ---- the options ----

const SCREEN_ROWS: [Row; 5] =
    [(false, "screen.ignore"), (false, "screen.player_side"), (false, "screen.disable_fast_swipe"), (false, "screen.force"), (false, "screen.profile")];
const MENU_ROWS: [Row; 3] = [(true, "screen.ignore"), (true, "screen.player_side"), (true, "screen.force")];
fn read(e: &Editor, (menu, key): Row) -> bool {
    let h = hints::get(if menu { &e.menu } else { &e.screen });
    match key {
        "screen.ignore" => h.ignore,
        "screen.player_side" => h.player_side_only,
        "screen.disable_fast_swipe" => h.disable_fast_swipe,
        "screen.force" => h.force,
        _ => !h.button("PROFILE_SELECTOR").hide,
    }
}
fn write(e: &mut Editor, row: Row, v: bool) {
    if read(e, row) == v {
        return;
    }
    e.changed = true;
    let set = |h: &mut Hint| match row.1 {
        "screen.ignore" => h.ignore = v,
        "screen.player_side" => h.player_side_only = v,
        "screen.disable_fast_swipe" => h.disable_fast_swipe = v,
        "screen.force" => h.force = v,
        _ => h.buttons.entry("PROFILE_SELECTOR".into()).or_default().hide = !v,
    };
    hints::change(if row.0 { &e.menu } else { &e.screen }, set);
}

// ---- painting ----

/// `HintManagementRenderer.renderUnderManagement` of each button, once it is drawn
pub fn mark(c: &mut Canvas) {
    if !is_open() {
        return;
    }
    let all = targets();
    EDITOR.with_borrow_mut(|e| {
        let Some(e) = e else { return };
        for t in &all {
            let p = e.pulses.entry(t.place).or_insert(PULSE);
            if t.place != e.selected {
                p.ping = 50;
                continue;
            }
            let [x, y, w, h] = t.rect;
            p.tick += 1;
            if p.tick == 3 {
                p.tick = 0;
                p.alpha += p.step;
                if p.alpha >= 150 || p.alpha <= 0 {
                    p.step = !p.step; // ~5 is -6, as there
                }
                if p.ping > 0 {
                    for by in [p.ping, p.ping + 2, p.ping + 4] {
                        c.outline(x - by, y - by, w + 2 * by, h + 2 * by, 0xff00_ff00);
                    }
                    p.ping -= 5;
                }
            }
            c.fill(x, y, x + w, y + h, overlay::alpha(235 << 8, p.alpha));
        }
    });
}
fn labeled(c: &mut Canvas, label: &str, text: &str, right: bool, y: i32) {
    if text.is_empty() {
        return;
    }
    let label = format!("{label}: ");
    let width = 2 + mc::text_width(&format!("{label}{text}"));
    let x = if right { mc::gui_size().0 - 5 - width } else { 5 };
    c.fill(x, y, x + width, y + 9, HUD_TEXT_BG);
    c.text(label.as_str(), x + 1, y + 1, HUD_LABEL, true);
    c.text(text, x + mc::text_width(&label), y + 1, HUD_TEXT, true);
}
pub fn draw(c: &mut Canvas) {
    let ((w, h), mouse) = (mc::gui_size(), mc::mouse());
    let player = overlay::open_menu().is_some_and(|m| crate::containers::types_of(&m) & crate::containers::types::PLAYER != 0);
    EDITOR.with_borrow_mut(|e| {
        let Some(e) = e else { return };
        for (i, (name, class)) in [("screen", &e.screen), ("container", &e.menu)].iter().enumerate() {
            labeled(c, &mc::translate(&format!("{ROOT}.name.class.{name}")), class, true, 5 + 10 * i as i32);
        }
        for (i, key) in ["help.select.prev", "help.select.next", "help.move.speed", "help.move.keys"].iter().enumerate() {
            let (label, text) = (mc::translate(&format!("{ROOT}.name.{key}")), mc::translate(&format!("{ROOT}.description.{key}")));
            labeled(c, &label, &text, false, h - 5 - 10 * i as i32 - 9);
        }
        list(c, e, player, mouse);
        gui::draw_tooltip(c);
        c.fill(mouse.0, 1, mouse.0 + 1, h - 1, u32::MAX);
        c.fill(1, mouse.1, w - 1, mouse.1 + 1, u32::MAX);
        if config::DEBUG_RENDER.bool() {
            c.outline(0, 0, w, h, 0xffff_00ff);
        }
    });
}
/// `ConfigListWidget` with the smaller rows; it always fits
fn list(c: &mut Canvas, e: &mut Editor, player: bool, mouse: (i32, i32)) {
    let (w, h) = mc::gui_size();
    let bounds = mc::screen().rect.map(|v| v as i32);
    let width = w - bounds[2] - bounds[0] - 3;
    let view = [w - width + 3, 28 + 3, width - 3 - 3 - 3, h - 28 - 5 - 6];
    let mut y = view[1];
    let mut tip = None;
    e.hits.clear();
    c.ops.push(Op::Clip(view));
    for (menu, name) in [(false, "screen"), (true, "container")] {
        centered(c, &mc::translate(&format!("{ROOT}.category.{name}")), view[0] + view[2] / 2, y + 6, u32::MAX);
        y += 20;
        let rows: &[Row] = if menu { &MENU_ROWS } else { &SCREEN_ROWS };
        // vanilla's own screens are not to be changed
        let active = !(if menu { &e.menu } else { &e.screen }).starts_with("net.minecraft.");
        for row in rows.iter().filter(|r| r.1 != "screen.profile" || player) {
            let value = read(e, *row);
            let left = view[0] + (f64::from(view[2]) * 0.60).round() as i32;
            let reset_width = mc::text_width("R") + 9;
            let reset = [view[0] + view[2] - reset_width, y, reset_width, 16];
            let button = [left, y, reset[0] - 1 - left, 16];
            let hovered = |r: Rect| inside(view, mouse) && inside(r, mouse);
            paint_button(c, button, &tr(if value { "yes" } else { "no" }), active, hovered(button));
            let modified = value != (row.1 == "screen.profile");
            paint_button(c, reset, "R", modified, hovered(reset));
            if active {
                e.hits.push((button, Act::Toggle(*row)));
                if modified {
                    e.hits.push((reset, Act::Reset(*row)));
                }
            }
            let name = mc::translate(&format!("{ROOT}.name.{}", row.1));
            c.text(name.as_str(), view[0] + 2, y + 3, u32::MAX, true);
            if hovered([view[0], y + 1, mc::text_width(&name) + 4, 13]) {
                tip = Some(or_empty(format!("{ROOT}.description.{}", row.1))).filter(|t| !t.is_empty());
            }
            y += 16;
        }
    }
    c.ops.push(Op::Unclip);
    if let Some(text) = tip {
        gui::tooltip(c, &mc::wrap(&text, w * 2 / 3), mouse.0, mouse.1);
    }
}

// ---- input ----

/// Moves the chosen button: steps to the right and down
fn shift(e: &mut Editor, x: i32, y: i32) {
    let by = if input::gui_shift() { 10 } else { 1 };
    let Some(t) = targets().into_iter().find(|t| t.place == e.selected) else { return };
    let (w, h) = mc::gui_size();
    let limits = match t.hint {
        "SHOW_EDITOR" => Some((config::EDITOR_LEFT.int(), config::EDITOR_TOP.int(), 20)),
        "SETTINGS" => Some((config::SETTINGS_LEFT.int(), config::SETTINGS_TOP.int(), 25)),
        _ => None,
    };
    hints::change(&e.screen, |all| {
        let hint = all.buttons.entry(t.hint.to_owned()).or_default();
        hint.horizontal += if t.corner.right() { -x } else { x } * by;
        if t.hint == "PROFILE_SELECTOR" {
            hint.bottom += y * by;
        } else if t.corner.bottom() {
            hint.bottom -= y * by;
        } else {
            hint.top += y * by;
        }
        if let Some((left, top, room)) = limits {
            hint.top = hint.top.max(-top).min(h - 20);
            hint.horizontal = hint.horizontal.max(-left).min(w - room);
        }
    });
    e.changed = true;
}
const WAYS: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
fn with(f: impl FnOnce(&mut Editor)) {
    let Some(mut e) = EDITOR.take() else { return };
    f(&mut e);
    EDITOR.set(Some(e));
}
pub fn key(code: i32, pressed: bool) {
    if pressed && code == input::ESCAPE {
        close();
        return;
    }
    let way = MOVES.iter().position(|m| m.contains(&code));
    with(|e| match way {
        Some(i) if pressed => e.held[i] = e.held[i].max(1),
        Some(i) => {
            shift(e, WAYS[i].0, WAYS[i].1);
            e.held[i] = 0;
        }
        None if code == KEY_SPACE && !pressed => e.selected = next(&targets(), e.selected, !input::gui_shift()),
        None => {}
    });
}
/// `updateHints`
pub fn tick() {
    with(|e| {
        for held in &mut e.held {
            if (1..=9).contains(held) {
                *held += 1;
            }
        }
        for (i, (x, y)) in WAYS.into_iter().enumerate() {
            if e.held[i] >= 10 {
                shift(e, x, y);
            }
        }
    });
}
pub fn click(button: i32) {
    let mouse = mc::mouse();
    with(|e| {
        let Some(act) = e.hits.iter().find(|h| inside(h.0, mouse)).map(|h| h.1) else { return };
        if button != input::MOUSE_LEFT && !(button == input::MOUSE_RIGHT && matches!(act, Act::Toggle(_))) {
            return;
        }
        mc::click_sound();
        match act {
            Act::Toggle(row) => {
                let v = !read(e, row);
                write(e, row, v);
            }
            Act::Reset(row) => write(e, row, row.1 == "screen.profile"),
        }
    });
}
