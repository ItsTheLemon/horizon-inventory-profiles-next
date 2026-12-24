//! `ContainerScreenEventHandler` and its widgets: the buttons on container screens, and what the hint editor moves.

use std::cell::Cell;
use std::rc::Rc;

use crate::canvas::{BUTTONS, Canvas, Sprite};
use crate::config::options::{Opt, friendly_name};
use crate::containers::{types, types_of};
use crate::hints::{ButtonHint, Hint};
use crate::mc::Menu;
use crate::{actions, config, editor, input, mc, overlay, profiles, villagers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}
impl Corner {
    pub fn right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }
    pub fn bottom(self) -> bool {
        matches!(self, Corner::BottomLeft | Corner::BottomRight)
    }
}
/// What a button does, given the mouse button or a scroll code
type Action = Rc<dyn Fn(i32)>;
#[derive(Clone)]
pub struct Button {
    /// `IPNButton`: its name in the hint files
    pub hint: &'static str,
    pub corner: Corner,
    pub rect: [i32; 4],
    /// In `hintableList`: the editor can choose it
    pub movable: bool,
    look: Look,
    tooltip: String,
    action: Action,
}
#[derive(Clone)]
enum Look {
    /// Place in the sheet; the hovered picture is 10 lower
    Plain(i32, i32),
    /// Picture, picture on top of the colour, colour
    Marked([i32; 2], Option<[i32; 2]>, u32),
    /// The profile's name on a vanilla button
    Text(String),
}
impl Button {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        let [l, t, w, h] = self.rect;
        x >= l && y >= t && x < l + w && y < t + h
    }
    fn draw(&self, c: &mut Canvas, mouse: (i32, i32)) {
        let [x, y, w, h] = self.rect;
        let over = self.contains(mouse.0, mouse.1);
        match &self.look {
            Look::Plain(tx, ty) => c.sprite(Sprite::new(BUTTONS, *tx, ty + if over { 10 } else { 0 }, w, h), x, y),
            Look::Marked(at, top, color) => {
                c.sprite(Sprite::new(BUTTONS, at[0], at[1], w, h), x, y);
                c.fill(x, y, x + w, y + h, *color);
                if let Some([tx, ty]) = top {
                    c.sprite(Sprite::new(BUTTONS, *tx, *ty, w, h), x, y);
                }
            }
            Look::Text(text) => {
                let sprite = if over { "minecraft:widget/button_highlighted" } else { "minecraft:widget/button" };
                c.ops.push(crate::canvas::Op::Nine(sprite, self.rect, u32::MAX));
                let color = if over { 0xffff_ffa0 } else { 0xffe0_e0e0 };
                c.text(text.clone(), x + (w - mc::text_width(text)) / 2, y + (h - 8) / 2, color, true);
            }
        }
    }
}

struct Maker {
    out: Vec<Button>,
    hint: Hint,
    /// The window
    rect: [i32; 4],
}
impl Maker {
    fn add(&mut self, name: &'static str, corner: Corner, at: (i32, i32), size: (i32, i32), look: Look, tooltip: String, action: impl Fn(i32) + 'static) {
        let ButtonHint { horizontal, top, bottom, .. } = self.hint.button(name);
        let [l, t, w, h] = self.rect;
        let (across, along) = (at.0 + horizontal, at.1 + if corner.bottom() { bottom } else { top });
        let x = if corner.right() { l + w - across - size.0 } else { l + across };
        let y = if corner.bottom() { t + h - along - size.1 } else { t + along };
        self.out.push(Button { hint: name, corner, rect: [x, y, size.0, size.1], movable: true, look, tooltip, action: Rc::new(action) });
    }
}
const SMALL: (i32, i32) = (10, 10);

/// Key of an option as the tooltips have it
fn key_text(option: Opt) -> Option<String> {
    let (keys, _) = option.keybinds().into_iter().next()?;
    (!keys.is_empty()).then(|| keys.iter().map(|k| friendly_name(*k)).collect::<Vec<_>>().join(" + ").to_uppercase())
}
fn move_tooltip() -> String {
    let all = config::ALWAYS_MOVE_ALL.bool();
    let lines = [
        (if all { "title_move_all" } else { "title_move_matching" }, None),
        (if config::ALWAYS_INCLUDE_HOTBAR.bool() { "exclude_hotbar" } else { "include_hotbar" }, Some(config::INCLUDE_HOTBAR_MODIFIER)),
        (if all { "move_matching_only" } else { "move_all" }, Some(config::MOVE_ALL_MODIFIER)),
        ("move_focused_only", Some(config::MOVE_FOCUS_MACH_MODIFIER)),
        ("move_just_refill", Some(config::MOVE_JUST_REFILL_MODIFIER)),
    ];
    let line = |(name, key): &(&str, Option<Opt>)| {
        let key = match key {
            Some(k) => key_text(*k)?,
            None => String::new(),
        };
        Some(mc::translate_with(&format!("inventoryprofiles.tooltip.move_all_button.{name}"), &[&key]))
    };
    lines.iter().filter_map(line).collect::<Vec<_>>().join("\n")
}
fn save() {
    config::save_file();
}

/// `SortingButtonCollectionWidget`
fn sorting(m: &mut Maker, menu: &Menu) {
    let mut kind = types_of(menu);
    if m.hint.player_side_only {
        kind = kind & !types::SORTABLE_STORAGE | types::PURE_BACKPACK;
    }
    let is = |t: u32| kind & t != 0;
    let on = config::ENABLE_SORTING_AND_MOVING.bool() && !(menu.kind == "anvil" && mc::anvil_cost() != 0);
    let (player, chest) = (is(types::PLAYER), is(types::SORTABLE_STORAGE));
    let first = if is(types::CREATIVE) { 7 + 18 } else { 7 };
    let mut right = first;
    if config::SHOW_MOVE_ALL_BUTTON.bool() && is(types::SORTABLE_STORAGE | types::NO_SORTING_STORAGE | types::CRAFTING) {
        let tip = move_tooltip();
        if on {
            let bottom = if player { 97 } else { 85 };
            m.add("MOVE_TO_CONTAINER", Corner::BottomRight, (right, bottom), SMALL, Look::Plain(50, 0), tip.clone(), |_| actions::move_match(false));
            if !is(types::CRAFTING) {
                m.add("MOVE_TO_PLAYER", Corner::TopRight, (right, 5), SMALL, Look::Plain(60, 0), tip, |_| actions::move_match(true));
            }
        }
        if !player {
            right += 12;
        }
    }
    let both = config::SHOW_BUTTONS_BOTH_SIDES.bool() && !player && chest;
    let shown = on && (chest || is(types::PURE_BACKPACK)) && (!menu.creative || mc::creative_inventory_tab());
    let row = |m: &mut Maker, own: bool, top: bool, mut right: i32| {
        let rows = [
            (config::SHOW_SORT_IN_ROWS_BUTTON, 30, actions::Order::Rows, ["SORT_ROWS", "SORT_ROWS_PLAYER"]),
            (config::SHOW_SORT_IN_COLUMNS_BUTTON, 20, actions::Order::Columns, ["SORT_COLUMNS", "SORT_COLUMNS_PLAYER"]),
            (config::SHOW_REGULAR_SORT_BUTTON, 10, actions::Order::Regular, ["SORT", "SORT_PLAYER"]),
        ];
        for (option, tx, order, names) in rows {
            if !option.bool() || !shown {
                continue;
            }
            let wheel = config::CHANGE_SORT_ORDER_WITH_SCROLL_WHEEL.bool();
            let tip = match order {
                actions::Order::Rows => mc::translate("inventoryprofiles.tooltip.sort_rows_button"),
                actions::Order::Columns => mc::translate("inventoryprofiles.tooltip.sort_columns_button"),
                actions::Order::Regular => {
                    let order = config::SORT_ORDER.shown_value();
                    let current = mc::translate_with("inventoryprofiles.tooltip.sort_button.current_order", &[&order]);
                    let help = if wheel { mc::translate("inventoryprofiles.tooltip.sort_button.key_help") } else { String::new() };
                    mc::translate("inventoryprofiles.tooltip.sort_button") + &current + &help
                }
            };
            let (corner, along) = if top { (Corner::TopRight, 5) } else { (Corner::BottomRight, 85) };
            m.add(names[usize::from(own)], corner, (right, along), SMALL, Look::Plain(tx, 0), tip, move |button| match button {
                input::MOUSE_LEFT => actions::sort(order, own),
                input::SCROLL_UP if wheel && order == actions::Order::Regular => config::SORT_ORDER.step(-1),
                input::SCROLL_DOWN if wheel && order == actions::Order::Regular => config::SORT_ORDER.step(1),
                _ => {}
            });
            right += 12;
        }
    };
    if both {
        row(m, false, true, right);
        row(m, true, false, first + 12);
    } else {
        row(m, false, chest, right);
    }
    let anvil = is(types::ANVIL);
    if !anvil && !is(types::CRAFTING | types::STONECUTTER) {
        return;
    }
    let (value, show) = if anvil {
        (config::FAST_RENAME_SAVED_VALUE, config::SHOW_FAST_RENAME_CHECKBOX)
    } else {
        (config::CONTINUOUS_CRAFTING_SAVED_VALUE, config::SHOW_CONTINUOUS_CRAFTING_CHECKBOX)
    };
    if !show.bool() {
        return;
    }
    let checked = value.bool();
    let key = key_text(config::INCLUDE_HOTBAR_MODIFIER).unwrap_or_default();
    let (tx, tip) = if anvil {
        (if checked { 80 } else { 70 }, mc::translate("inventoryprofiles.tooltip.fast_rename"))
    } else if config::INCLUDE_HOTBAR_MODIFIER.pressing() {
        (if checked { 120 } else { 70 }, mc::translate_with("inventoryprofiles.tooltip.auto_crafting_checkbox", &[&key]))
    } else {
        (if checked { 80 } else { 70 }, mc::translate_with("inventoryprofiles.tooltip.continuous_crafting_checkbox", &[&key]))
    };
    let at = match () {
        () if player => (31, 113),
        () if is(types::STONECUTTER) => (27, 100),
        () if anvil => (13, 110),
        () => (81, 96),
    };
    m.add("CONTINUOUS_CRAFTING", Corner::BottomRight, at, SMALL, Look::Plain(tx, 0), tip, move |_| {
        value.toggle();
        save();
    });
}

/// `ProfilesUICollectionWidget`, which moves as a whole
fn profile_bar(m: &mut Maker) {
    if !config::ENABLE_PROFILES.bool() || !config::ENABLE_PROFILES_UI.bool() {
        return;
    }
    let hint = m.hint.button("PROFILE_SELECTOR");
    let [l, t, w, h] = m.rect;
    let (x, y) = (l + hint.horizontal, t + h + 3 + hint.bottom);
    let mut add = |rect: [i32; 4], look: Look, tip: &str, action: fn()| {
        let tooltip = mc::translate(&format!("inventoryprofiles.tooltip.{tip}"));
        m.out.push(Button { hint: "PROFILE_SELECTOR", corner: Corner::TopLeft, rect, movable: false, look, tooltip, action: Rc::new(move |_| action()) });
    };
    let name = profiles::active_name().unwrap_or_else(|| "§cNONE§r".into());
    add([x + 15, y + 1, w - 30, 15], Look::Text(name), "apply_profile_button", profiles::apply_current);
    add([x, y + 3, 10, 10], Look::Plain(60, 20), "prev_profile_button", profiles::previous);
    add([x + w - 10, y + 3, 10, 10], Look::Plain(50, 20), "next_profile_button", profiles::next);
}

thread_local! {
    static LAST_SELECT: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}
/// `VillagerOverlayWidget`
fn villager(m: &mut Maker) {
    let who = villagers::current();
    let only_local = who.as_ref().is_some_and(villagers::Villager::only_local);
    let local = who.as_ref().is_some_and(villagers::Villager::local_available);
    let groups = [
        (true, config::VILLAGER_TRADING_GLOBAL_COLOR, config::VILLAGER_TRADING_LOCAL_COLOR, ""),
        (config::VILLAGER_TRADING_GROUP_1.bool(), config::VILLAGER_TRADING_GLOBAL_COLOR1, config::VILLAGER_TRADING_LOCAL_COLOR1, "1"),
        (config::VILLAGER_TRADING_GROUP_2.bool(), config::VILLAGER_TRADING_GLOBAL_COLOR2, config::VILLAGER_TRADING_LOCAL_COLOR2, "2"),
    ];
    let all_names = ["VILLAGER_DO_GLOBAL_TRADES", "VILLAGER_DO_GLOBAL_TRADES1", "VILLAGER_DO_GLOBAL_TRADES2"];
    let mut top = 5;
    for (i, (on, all, own, n)) in groups.iter().enumerate().filter(|(_, g)| g.0) {
        debug_assert!(on);
        for (is_local, shown, color) in [(false, !only_local, all), (true, local, own)] {
            if !shown {
                continue;
            }
            let (name, tip) = if is_local { ("VILLAGER_DO_LOCAL_TRADES", "local") } else { (all_names[i], "global") };
            let tip = mc::translate(&format!("inventoryprofiles.tooltip.do_{tip}_trades_button{n}"));
            m.add(name, Corner::TopRight, (4, top), (30, 10), Look::Marked([150, 0], Some([150, 10]), color.color()), tip, move |_| {
                villagers::trade_all(i, is_local);
            });
            top += 12;
        }
    }
    let now = std::time::Instant::now();
    if LAST_SELECT.get().is_none_or(|t| now - t > std::time::Duration::from_millis(250)) {
        if let Some(i) = villagers::hovered() {
            villagers::set_selected(i);
        }
        LAST_SELECT.set(Some(now));
    }
    let row = villagers::selected() - mc::merchant_scroll();
    if !(0..=6).contains(&row) {
        return;
    }
    let mut left = -10;
    for (i, (_, all, own, n)) in groups.iter().enumerate().filter(|(_, g)| g.0) {
        let mut top = if local || who.is_none() { 17 } else { 23 } + 20 * row;
        for (is_local, shown, color) in [(false, !only_local, all), (true, local, own)] {
            if !shown {
                continue;
            }
            let tip = mc::translate(&format!("inventoryprofiles.tooltip.set_{}_bookmark{n}", if is_local { "local" } else { "global" }));
            m.add("VILLAGER_GLOBAL_BOOKMARK", Corner::TopLeft, (left, top), SMALL, Look::Marked([0, 0], None, color.color()), tip, move |_| {
                if let Ok(index) = usize::try_from(villagers::selected()) {
                    villagers::toggle(i, is_local, index);
                }
            });
            if let Some(b) = m.out.last_mut() {
                b.movable = is_local;
            }
            top += 12;
        }
        left -= 12;
    }
}

/// `SettingsWidget`, `EditorWidget`: placed on the whole screen, kept inside of it
fn corner_button(m: &mut Maker, name: &'static str, at: (i32, i32), room: i32, look: Look, tip: &str, action: fn()) {
    let (w, h) = mc::gui_size();
    let hint = m.hint.button(name);
    let (left, top) = (hint.horizontal.max(-at.0).min(w - room), hint.top.max(-at.1).min(h - 20));
    let rect = [at.0 + left, at.1 + top, 10, 10];
    m.out.push(Button { hint: name, corner: Corner::TopLeft, rect, movable: true, look, tooltip: mc::translate(tip), action: Rc::new(move |_| action()) });
}

/// All the buttons of the open screen, in the order the editor goes through them
pub fn buttons() -> Vec<Button> {
    let Some(menu) = overlay::open_menu() else { return Vec::new() };
    if !config::INVENTORY_OVERLAY_BUTTONS_VISIBLE.bool() {
        return Vec::new();
    }
    let hint = mc::screen_hint();
    let ignore = hint.ignore;
    let r = mc::screen().rect;
    let mut m = Maker { out: Vec::new(), hint, rect: r.map(|v| v as i32) };
    if config::ENABLE_INVENTORY_EDITOR_BUTTON.bool() {
        let at = (config::EDITOR_LEFT.int(), config::EDITOR_TOP.int());
        corner_button(&mut m, "SHOW_EDITOR", at, 20, Look::Plain(160, 40), "inventoryprofiles.tooltip.editor_toggle", show_editor);
    }
    if config::ENABLE_INVENTORY_SETTINGS_BUTTON.bool() {
        let at = (config::SETTINGS_LEFT.int(), config::SETTINGS_TOP.int());
        corner_button(&mut m, "SETTINGS", at, 25, Look::Plain(140, 0), "inventoryprofiles.tooltip.settings_open", || request(Request::Config));
    }
    if ignore {
        return m.out;
    }
    if config::ENABLE_INVENTORY_BUTTONS.bool() {
        sorting(&mut m, &menu);
    }
    if types_of(&menu) & types::PLAYER != 0 && !m.hint.button("PROFILE_SELECTOR").hide {
        profile_bar(&mut m);
    }
    if menu.kind == "merchant" && config::VILLAGER_TRADING_ENABLE.bool() {
        villager(&mut m);
    }
    m.out
}
/// `onScreenInit`: what the check boxes start as
pub fn on_screen_open() {
    for (choice, saved) in [
        (config::CONTINUOUS_CRAFTING_CHECKBOX_VALUE, config::CONTINUOUS_CRAFTING_SAVED_VALUE),
        (config::FAST_RENAME_CHECKBOX_VALUE, config::FAST_RENAME_SAVED_VALUE),
    ] {
        let want = match choice.choice() {
            "CHECKED" => true,
            "UNCHECKED" => false,
            _ => continue,
        };
        if saved.bool() != want {
            saved.toggle();
            save();
        }
    }
}
pub fn draw(c: &mut Canvas) {
    let mouse = mc::mouse();
    for b in buttons() {
        b.draw(c, mouse);
    }
    editor::mark(c);
    if config::DEBUG_RENDER.bool() {
        debug_bounds(c);
    }
}
/// `DEBUG_RENDER`: where the widgets are
fn debug_bounds(c: &mut Canvas) {
    const YELLOW: u32 = 0xffff_ff00;
    let ((w, h), r) = (mc::gui_size(), mc::screen().rect.map(|v| v as i32));
    c.outline(0, 0, w, h, YELLOW);
    if !mc::screen_hint().ignore {
        c.outline(r[0] - 1, r[1] - 1, r[2] + 2, r[3] + 2, YELLOW);
        if let Some([x, y, w, h]) = profile_bounds() {
            c.outline(x - 1, y - 1, w + 2, h + 2, YELLOW);
        }
    }
}
/// The profile bar as a whole, when it shows
pub fn profile_bounds() -> Option<[i32; 4]> {
    let shown = buttons().iter().any(|b| b.hint == "PROFILE_SELECTOR");
    let (hint, [l, t, w, h]) = (mc::screen_hint().button("PROFILE_SELECTOR"), mc::screen().rect.map(|v| v as i32));
    shown.then_some([l + hint.horizontal, t + h + 3 + hint.bottom, w, 20])
}
/// `TooltipsManager`, for the button under the mouse
pub fn draw_tooltip(c: &mut Canvas) {
    let (x, y) = mc::mouse();
    if !config::SHOW_BUTTON_TOOLTIPS.bool() {
        return;
    }
    if let Some(b) = buttons().iter().rev().find(|b| b.contains(x, y) && !b.tooltip.is_empty()) {
        tooltip(c, &b.tooltip, x, y);
    }
}
pub fn tooltip(c: &mut Canvas, text: &str, x: i32, y: i32) {
    let lines: Vec<&str> = text.split('\n').collect();
    let width = lines.iter().map(|l| mc::text_width(l)).max().unwrap_or(0);
    let (w, h) = (width + 8, lines.len() as i32 * 10 + 6);
    // at least 5 from the sides and 2 from the top
    let most = mc::gui_size().0 - 5 - w;
    let left = if x <= most {
        x
    } else if x - w + 1 >= 5 {
        x - w + 1
    } else {
        most
    };
    let top = (y - 2 - h).max(2);
    const GROUND: u32 = 0xf010_0010;
    c.fill(left + 1, top, left + w - 1, top + 1, GROUND);
    c.fill(left + 1, top + h - 1, left + w - 1, top + h, GROUND);
    c.fill(left, top + 1, left + w, top + h - 1, GROUND);
    let (light, dark) = (0x5050_00ff, 0x5028_007f);
    let (l, t, w, h) = (left + 1, top + 1, w - 2, h - 2);
    c.fill(l, t, l + w, t + 1, light);
    c.fill(l, t + h - 1, l + w, t + h, dark);
    c.gradient(l, t + 1, 1, h - 2, light, dark);
    c.gradient(l + w - 1, t + 1, 1, h - 2, light, dark);
    for (i, line) in lines.iter().enumerate() {
        c.text(*line, left + 4, top + 4 + 10 * i as i32, u32::MAX, true);
    }
}
/// A press or a turn of the wheel: true when a button took it
pub fn click(button: i32) -> bool {
    let (x, y) = mc::mouse();
    let Some(b) = buttons().into_iter().find(|b| b.contains(x, y)) else { return false };
    if button == input::MOUSE_LEFT {
        mc::click_sound();
    }
    (b.action)(button);
    true
}

// ---- other screens ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    Config,
}
thread_local! {
    static REQUEST: Cell<Option<Request>> = const { Cell::new(None) };
    static OPEN: Cell<Option<Request>> = const { Cell::new(None) };
}
pub fn request(screen: Request) {
    REQUEST.set(Some(screen));
}
pub fn take_request() -> Option<Request> {
    REQUEST.take()
}
pub fn show_editor() {
    if overlay::open_menu().is_some() {
        editor::open();
    }
}
pub fn set_open(screen: Option<Request>) {
    OPEN.set(screen);
}
pub fn open_screen() -> Option<Request> {
    OPEN.get()
}
pub fn config_screen_open() -> bool {
    OPEN.get() == Some(Request::Config)
}
