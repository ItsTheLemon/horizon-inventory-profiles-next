//! libIPN's `ConfigScreenBase` with its widgets, `ConfigOptionHotkeyDialog` and `ColorPickerDialog`.
//! Drawn anew each frame; what a click does is noted with where it was drawn.

use std::cell::{Cell, RefCell};

use crate::canvas::{Canvas, Op, Sprite};
use crate::config::options::{ACTIONS, CONTEXTS, Context, Decl, Entry, KeyAction, Keybind, Kind, MODIFIERS, ModifierKey, Opt, Settings, Value};
use crate::config::table::DECLARATIONS;
use crate::{autorefill, config, edit::Field, gui, input, mc};

const LIB: &str = "libipn:gui/widgets";
const WHITE: u32 = u32::MAX;
const TEXT: &str = "libipn.common.gui.config.";

pub type Rect = [i32; 4];
pub fn inside([x, y, w, h]: Rect, (mx, my): (i32, i32)) -> bool {
    mx >= x && my >= y && mx < x + w && my < y + h
}

/// What a number widget sets
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Number {
    Opt(Opt),
    /// alpha, red, green, blue in the colour dialog
    Channel(usize),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Box_ {
    Search,
    Number(Number),
    Text(Opt),
}
#[derive(Clone, Copy, Debug)]
enum Act {
    Nothing,
    Page(usize),
    ScrollTo(i32),
    Step(Opt),
    Reset(Opt),
    ResetKeys(Opt, usize),
    ResetSearch,
    ResetNumber(Number),
    SetKey(Opt, usize),
    KeySettings(Opt),
    Color(Opt),
    Slides(Number),
    Slide(Number, Rect),
    Type(Box_, Rect),
    Button(Opt, &'static str),
    /// A row of the key dialog
    Setting(usize),
    ResetSetting(usize),
    Track,
}
struct Hit {
    rect: Rect,
    clip: Option<Rect>,
    act: Act,
}
enum Dialog {
    Keys(Opt),
    /// The option, its colour when opened, and the colour now, as alpha, red, green, blue
    Color(Opt, [i32; 4], [i32; 4]),
}
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// Where the mouse and the thumb began
    Thumb(i32, i32),
    Slider(Number, Rect),
    Text,
}
#[derive(Default)]
struct State {
    page: usize,
    scroll: i32,
    search: Field,
    /// The number widgets that show a text field
    typed: Vec<Number>,
    field: Field,
    focus: Option<(Box_, Rect)>,
    dialog: Option<Dialog>,
    drag: Option<Drag>,
    hits: Vec<Hit>,
    expanded: bool,
    /// Until when "All reloaded!" shows
    reloaded: u64,
    list: List,
}
/// The list's measures of the last frame
#[derive(Default, Clone, Copy)]
struct List {
    view: Rect,
    height: i32,
}
impl List {
    fn max(&self) -> i32 {
        (self.height - self.view[3]).max(0)
    }
    fn thumb(&self) -> i32 {
        if self.max() > 0 { self.view[3] * self.view[3] / self.height } else { self.view[3] }
    }
    fn map(from: i32, to: i32, v: i32) -> i32 {
        if from == 0 { 0 } else { (f64::from(v) * f64::from(to) / f64::from(from)).round() as i32 }
    }
    fn thumb_y(&self, scroll: i32) -> i32 {
        Self::map(self.max(), self.view[3] - self.thumb(), scroll)
    }
    fn scroll_of(&self, y: i32) -> i32 {
        Self::map(self.view[3] - self.thumb(), self.max(), y).clamp(0, self.max())
    }
    fn track(&self) -> Rect {
        [self.view[0] + self.view[2], self.view[1], 6, self.view[3]]
    }
    fn thumb_rect(&self, scroll: i32) -> Rect {
        let [x, y, w, _] = self.track();
        [x, y + self.thumb_y(scroll), w, self.thumb()]
    }
}
thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    /// `storedSelectedIndex`
    static PAGE: Cell<usize> = const { Cell::new(0) };
}

pub fn opened() {
    STATE.set(State { page: PAGE.get(), ..State::default() });
}
/// `ConfigScreenBase.closeScreen`
pub fn closed() {
    forget_empty_keys();
    PAGE.set(STATE.with_borrow(|s| s.page));
    input::stop_assigning();
    config::save_file();
    if mc::in_game() {
        autorefill::init();
    }
}
/// `removed()` of the key dialog
fn forget_empty_keys() {
    STATE.with_borrow(|s| {
        if let Some(Dialog::Keys(opt)) = s.dialog {
            opt.edit(|s| s.alternatives.retain(|k| !k.keys.is_empty()));
        }
    });
}

fn pages() -> Vec<&'static Decl> {
    let (debug, pack) = (config::DEBUG.bool(), config::FOR_MODPACK_DEVS.bool());
    DECLARATIONS.iter().filter(|d| (d.key != "Debugs" || debug) && (d.key != "Modpacks" || pack)).collect()
}
pub fn tr(key: &str) -> String {
    mc::translate(&format!("{TEXT}{key}"))
}
pub fn or_empty(key: String) -> String {
    let text = mc::translate(&key);
    if text == key { String::new() } else { text }
}
fn name_of(opt: Opt) -> String {
    let key = format!("inventoryprofiles.config.name.{}", opt.key());
    let text = mc::translate(&key);
    if text == key { opt.key().to_owned() } else { text }
}

// ---- searching ----

fn words(s: &str) -> Vec<String> {
    s.split([' ', '_', '-']).filter(|w| !w.trim().is_empty()).map(str::to_owned).collect()
}
fn common_substring(a: &[char], b: &[char]) -> usize {
    let mut best = 0;
    for i in 0..a.len() {
        for j in 0..b.len() {
            best = best.max(a[i..].iter().zip(&b[j..]).take_while(|(x, y)| x == y).count());
        }
    }
    best
}
fn likeness(a: &[char], b: &[char]) -> f64 {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (row[j + 1] + 1).min(row[j] + 1).min(before + usize::from(x != y));
            before = std::mem::replace(&mut row[j + 1], next);
        }
    }
    1.0 - row[b.len()] as f64 / a.len().max(b.len()).max(1) as f64
}
/// `String.fuzzMatch`
fn fuzz(text: &str, term: &str) -> bool {
    if term.encode_utf16().count() <= 3 {
        return true;
    }
    let (wanted, words) = (words(term), words(&text.to_lowercase()));
    let like = |t: &String| {
        let t2: Vec<char> = t.chars().collect();
        words.iter().any(|w| {
            let w2: Vec<char> = w.chars().collect();
            w.starts_with(t.as_str()) || common_substring(&w2, &t2) > 3 || likeness(&w2, &t2) > 0.8
        })
    };
    !words.is_empty() && !wanted.is_empty() && wanted.iter().all(like)
}

// ---- painting ----

pub fn centered(c: &mut Canvas, text: &str, x: i32, y: i32, color: u32) {
    c.text(text, x - mc::text_width(text) / 2, y, color, true);
}
/// A label too long for its place runs to and fro
fn label(c: &mut Canvas, text: &str, [x, y, w, h]: Rect, color: u32) {
    let (width, room, top) = (mc::text_width(text), w - 4, y + (h - 8) / 2);
    if width <= room {
        return centered(c, text, x + w / 2, top, color);
    }
    let over = f64::from(width - room);
    let time = mc::millis() as f64 / 1000.0;
    let period = (over * 0.5).max(3.0);
    let at = ((std::f64::consts::FRAC_PI_2 * (std::f64::consts::TAU * time / period).cos()).sin() / 2.0 + 0.5) * over;
    c.ops.push(Op::Clip([x + 2, y, room, h]));
    c.text(text, x + 2 - at as i32, top, color, true);
    c.ops.push(Op::Unclip);
}
/// A vanilla button
pub fn paint_button(c: &mut Canvas, r: Rect, text: &str, active: bool, hovered: bool) {
    let name = match (active, hovered) {
        (false, _) => "minecraft:widget/button_disabled",
        (_, true) => "minecraft:widget/button_highlighted",
        _ => "minecraft:widget/button",
    };
    c.ops.push(Op::Nine(name, r, WHITE));
    label(c, text, r, if active { WHITE } else { 0xffa0_a0a0 });
}

struct Ui<'a> {
    c: Canvas,
    hits: Vec<Hit>,
    mouse: (i32, i32),
    clip: Option<Rect>,
    /// Off: a dialog is above, or the search left this row out
    live: bool,
    tips: Vec<(String, bool)>,
    s: &'a mut State,
}
impl Ui<'_> {
    fn over(&self, r: Rect) -> bool {
        inside(r, self.mouse) && self.clip.is_none_or(|c| inside(c, self.mouse))
    }
    fn hit(&mut self, rect: Rect, act: Act) {
        if self.live {
            self.hits.push(Hit { rect, clip: self.clip, act });
        }
    }
    fn tip(&mut self, text: String) {
        if self.live && !text.is_empty() {
            self.tips.push((text, true));
        }
    }
    fn centered(&mut self, text: &str, x: i32, y: i32, color: u32) {
        centered(&mut self.c, text, x, y, color);
    }
    fn label(&mut self, text: &str, r: Rect, color: u32) {
        label(&mut self.c, text, r, color);
    }
    fn button(&mut self, r: Rect, text: &str, active: bool, act: Act) {
        let hovered = self.over(r) && self.live;
        paint_button(&mut self.c, r, text, active, hovered);
        self.hit(r, if active { act } else { Act::Nothing });
    }
    fn text_box(&mut self, which: Box_, r: Rect, shown: &str) {
        let focused = self.s.focus.is_some_and(|f| f.0 == which);
        let name = if focused { "minecraft:widget/text_field_highlighted" } else { "minecraft:widget/text_field" };
        self.c.ops.push(Op::Nine(name, r, WHITE));
        let field = if which == Box_::Search { &mut self.s.search } else { &mut self.s.field };
        if focused || which == Box_::Search {
            field.draw(&mut self.c, r, focused);
        } else {
            let mut other = Field::new(shown);
            other.draw(&mut self.c, r, false);
        }
        self.hit(r, Act::Type(which, r));
    }
    fn number(&mut self, n: Number, [x, y, w, h]: Rect, changed: bool) {
        let reset = self.reset([x, y, w, h], changed, Act::ResetNumber(n));
        let typed = self.s.typed.contains(&n);
        let (value, min, max) = self.s.number(n);
        let mode = [reset - 16, y + 2, 16, 16];
        let hover = i32::from(self.over(mode));
        self.c.sprite(Sprite::new(LIB, 16 + 16 * hover, if typed { 0 } else { 16 }, 16, 16), mode[0], mode[1]);
        self.hit(mode, Act::Slides(n));
        let right = mode[0] - 2;
        if typed {
            self.text_box(Box_::Number(n), [x + 2, y + 1, right - 1 - x - 2, 18], &value.to_string());
            return;
        }
        let r = [x, y, right - x, 20];
        let on = self.s.drag.is_some_and(|d| matches!(d, Drag::Slider(m, _) if m == n));
        let hover = (self.over(r) && self.live) || on;
        self.c.ops.push(Op::Nine("minecraft:widget/slider", r, WHITE));
        let handle = if hover { "minecraft:widget/slider_handle_highlighted" } else { "minecraft:widget/slider_handle" };
        let at = f64::from(value - min) / f64::from(max - min);
        self.c.ops.push(Op::Nine(handle, [r[0] + (at * f64::from(r[2] - 8)) as i32, y, 8, 20], WHITE));
        self.label(&value.to_string(), r, WHITE);
        self.hit(r, Act::Slide(n, r));
    }
    /// The reset button at the right end; gives where the rest ends
    fn reset(&mut self, [x, y, w, h]: Rect, changed: bool, act: Act) -> i32 {
        let text = tr("reset");
        let width = mc::text_width(&text) + 15;
        self.button([x + w - width, y, width, h], &text, changed, act);
        x + w - width - 1
    }
    fn key_button(&mut self, r: Rect, opt: Opt, which: usize) {
        let state = opt.state();
        let keys = if which == 0 { Some(&state.main) } else { state.alternatives.get(which - 1) };
        let keys = keys.map(|k| k.keys.iter().map(|k| config::options::friendly_name(*k)).collect::<Vec<_>>().join(" + ")).unwrap_or_default();
        let text = if input::assigning() == Some(key_id(opt, which)) { format!("> §e{keys}§r <") } else { keys };
        self.button(r, &text, true, Act::SetKey(opt, which));
    }
    fn key_icon(&mut self, x: i32, y: i32, opt: Opt) {
        let state = opt.state();
        let now = state.main.settings.unwrap_or_else(|| default_settings(opt));
        let changed = now != default_settings(opt) || !state.alternatives.is_empty();
        let sprite = Sprite::new(LIB, 20, 160, 20, 20).step(i32::from(changed), now.activate_on as i32);
        self.c.sprite(sprite, x, y);
        let r = [x, y, 20, 20];
        self.hit(r, Act::KeySettings(opt));
        if self.over(r) && self.live {
            let yes = |v: bool| if v { tr("yes") } else { tr("no") };
            let text = format!(
                "§n{}\n{}: §9{}\n{}: §9{}\n{}: §6{}\n{}: §6{}\n{}: §9{}\n\n{}",
                tr("advanced_keybind_settings"),
                tr("activate_on"),
                setting_text(&now, 0),
                tr("context"),
                setting_text(&now, 1),
                tr("allow_extra_keys"),
                yes(now.allow_extra_keys),
                tr("order_sensitive"),
                yes(now.order_sensitive),
                tr("modifier_key"),
                setting_text(&now, 4),
                tr("keybind_settings_tips")
            );
            self.tips.push((text, false));
        }
    }
    fn color_square(&mut self, r: Rect, color: u32, act: Option<Act>) {
        let [x, y, w, h] = r;
        // `DynamicSizeSprite` without a border: the squares of the sheet side by side
        self.c.ops.push(Op::Clip([x + 1, y + 1, w - 2, h - 2]));
        for ty in (0..h - 2).step_by(10) {
            for tx in (0..w - 2).step_by(10) {
                self.c.sprite(Sprite::new(LIB, 0, 50, 10, 10), x + 1 + tx, y + 1 + ty);
            }
        }
        self.c.ops.push(Op::Unclip);
        self.c.fill(x + 1, y + 1, x + w - 1, y + h - 1, color);
        if self.over(r) && self.live {
            self.c.outline(x, y, w, h, WHITE);
        }
        self.centered(&config::options::html_color(color), x + w / 2, y + (h - 8) / 2, WHITE);
        if let Some(act) = act {
            self.hit(r, act);
        }
    }
    fn option(&mut self, opt: Opt, r: Rect) {
        let [x, y, w, h] = r;
        let bool_text = |v: bool| if v { tr("true") } else { tr("false") };
        match &opt.row().kind {
            Kind::Bool(_) => {
                let end = self.reset(r, opt.is_modified(), Act::Reset(opt));
                self.button([x, y, end - x, h], &bool_text(opt.bool()), true, Act::Step(opt));
            }
            Kind::Enum(..) => {
                let end = self.reset(r, opt.is_modified(), Act::Reset(opt));
                self.button([x, y, end - x, h], &opt.shown_value(), true, Act::Step(opt));
            }
            Kind::Int(..) => self.number(Number::Opt(opt), r, opt.is_modified()),
            Kind::Text(_) => {
                let end = self.reset(r, opt.is_modified(), Act::Reset(opt));
                self.text_box(Box_::Text(opt), [x + 2, y + 1, end - 2 - x - 2, 18], &opt.text());
            }
            Kind::Color(_) => {
                let end = self.reset(r, opt.is_modified(), Act::Reset(opt));
                self.color_square([x, y, end - x, h], opt.color(), Some(Act::Color(opt)));
            }
            Kind::Hotkey(..) => self.hotkey(opt, r),
            Kind::Toggle(..) => {
                let end = self.reset(r, opt.is_modified(), Act::Reset(opt));
                self.button([x, y, 44, h], &bool_text(opt.bool()), true, Act::Step(opt));
                self.key_icon(x + 46, y, opt);
                self.key_button([x + 68, y, end - x - 68, h], opt, 0);
            }
            Kind::Button(name) => {
                let reloaded = *name == "ReloadRuleFileButtonInfo" && mc::millis() < self.s.reloaded;
                let end = x + w - mc::text_width(&tr("reset")) - 16;
                self.button([x + 2, y, end - x - 4, h], &button_text(name, reloaded), !reloaded, Act::Button(opt, name));
            }
        }
    }
    fn hotkey(&mut self, opt: Opt, r: Rect) {
        let [x, y, _, h] = r;
        let changed = opt.state().main.keys != opt.row().kind.default_keybind().keys;
        let end = self.reset(r, changed, Act::ResetKeys(opt, 0));
        self.key_icon(x, y, opt);
        self.key_button([x + 22, y, end - x - 22, h], opt, 0);
    }
    fn page(&mut self, decl: &Decl, [x, y, w, h]: Rect) {
        let view = [x + 3, y + 14 + 3, w - 12, h - 14 - 6];
        let term = self.s.search.text().to_lowercase();
        let scroll = self.s.scroll;
        let mut anchors: Vec<(String, i32)> = Vec::new();
        let mut at = 0;
        let header = [x, y, w, 14];
        self.clip = Some(view);
        self.c.ops.push(Op::Clip(view));
        let mut hidden = false;
        for entry in decl.entries {
            let top = view[1] + at - scroll;
            let seen = |h: i32| top + h >= view[1] && top <= view[1] + view[3];
            match entry {
                Entry::Category(key) => {
                    hidden = key.starts_with("§§hide");
                    if hidden {
                        continue;
                    }
                    if let Some(gap) = key.strip_prefix("§§vgap:") {
                        at += gap.parse::<i32>().unwrap_or(0);
                        continue;
                    }
                    let name = mc::translate(key);
                    let name = if name == *key { key.rsplit('.').next().unwrap_or_default().to_owned() } else { name };
                    if name.is_empty() {
                        continue;
                    }
                    if !name.trim().is_empty() {
                        anchors.push((name.clone(), at));
                    }
                    if seen(20) {
                        self.centered(&name, view[0] + view[2] / 2, top + (20 - 8) / 2, WHITE);
                    }
                    at += 20;
                }
                Entry::Option(_) if hidden => {}
                Entry::Option(opt) => {
                    let (opt, height) = (*opt, 21);
                    at += height;
                    if !seen(height) {
                        continue;
                    }
                    let name = name_of(opt);
                    let left = (f64::from(view[2]) * 0.60).round() as i32;
                    let shown = fuzz(&widget_text(opt), &term) || fuzz(&name, &term) || fuzz(opt.key(), &term);
                    let live = self.live;
                    self.live = live && shown;
                    self.option(opt, [view[0] + left, top, view[2] - left, height]);
                    self.c.text(&name, view[0] + 2, top + 6, WHITE, true);
                    let label = [view[0], top + 4, mc::text_width(&name) + 4, 13];
                    if self.over(label) && !inside(header, self.mouse) {
                        self.tip(or_empty(format!("inventoryprofiles.config.description.{}", opt.key())));
                    }
                    if !shown {
                        self.c.fill(view[0], top, view[0] + view[2], top + height, 210 << 24);
                    }
                    self.live = live;
                }
            }
        }
        self.c.ops.push(Op::Unclip);
        self.clip = None;
        self.s.list = List { view, height: at };
        self.s.scroll = scroll.clamp(0, self.s.list.max());
        let (list, scroll) = (self.s.list, self.s.scroll);
        if list.max() > 0 {
            let [tx, ty, tw, th] = list.track();
            self.c.fill(tx, ty, tx + tw, ty + th, 0x8000_0000);
            let [bx, by, bw, bh] = list.thumb_rect(scroll);
            let hover = self.over([bx, by, bw, bh]) || matches!(self.s.drag, Some(Drag::Thumb(..)));
            let (shade, face) = if hover { (0xffc0_c0c0, WHITE) } else { (0xff98_9898, 0xffd8_d8d8) };
            self.c.fill(bx, by, bx + bw, by + bh, shade);
            self.c.fill(bx, by, bx + bw - 1, by + bh - 1, face);
            self.hit(list.track(), Act::Track);
        }
        self.anchors(&anchors, header, scroll);
    }
    /// `AnchorHeader`: the names of the list's parts, one line of them until the mouse is there
    fn anchors(&mut self, all: &[(String, i32)], [x, y, w, _]: Rect, scroll: i32) {
        let more = tr("more");
        let room = w - 20 - mc::text_width(&more);
        let (mut left, mut row) = (0, 0);
        let mut rows = Vec::new();
        for (name, _) in all {
            let width = mc::text_width(&format!("§n{name}"));
            if left + width > room {
                (left, row) = (0, row + 1);
            }
            left += width + 10;
            rows.push(row);
        }
        let half = self.s.list.view[3] / 2;
        let here = match all.iter().position(|(_, at)| *at >= scroll) {
            Some(i) if all[i].1 - scroll <= half => i,
            Some(i) => i.saturating_sub(1),
            None => all.len().saturating_sub(1),
        };
        let row_here = rows.get(here).copied().unwrap_or(0);
        let expanded_rect = |rows: i32| [x, y + (-14 * row_here).max(7 - y), w, 14 * rows + 1];
        let now = if self.s.expanded { expanded_rect(row + 1) } else { [x, y, w, 14] };
        self.s.expanded = self.over(now) && row > 0 && self.live;
        let r = if self.s.expanded { expanded_rect(row + 1) } else { [x, y, w, 14] };
        let (line, ground) = if self.s.expanded { (0xff99_9999, 0xc099_9999) } else { (0x8099_9999, 0x4099_9999) };
        let (rx, ry, rw, rh) = (r[0], r[1], r[2], r[3] + 1);
        self.c.fill(rx, ry + 1, rx + rw, ry + rh - 1, ground);
        self.c.fill(rx, ry, rx + rw, ry + 1, line);
        self.c.fill(rx, ry + rh - 1, rx + rw, ry + rh, line);
        self.hit(r, Act::Nothing);
        let mut last_right = x + 10;
        for want in 0..=row {
            if !self.s.expanded && want != row_here {
                continue;
            }
            let ty = r[1] + 3 + if self.s.expanded { 14 * want } else { 0 };
            let mut tx = x + 10;
            for (i, (name, at)) in all.iter().enumerate().filter(|(i, _)| rows[*i] == want) {
                let plain = [tx - 2, ty - 2, mc::text_width(name) + 4, 13];
                let hover = self.over(plain) && self.live;
                let text = match (i == here, hover) {
                    (true, _) => format!("§e§n§l{name}"),
                    (_, true) => format!("§e§n{name}"),
                    _ => name.clone(),
                };
                self.c.text(&text, tx, ty, WHITE, true);
                let width = mc::text_width(&text);
                if i != here {
                    self.hit([tx - 2, ty - 2, width + 4, 13], Act::ScrollTo(*at));
                }
                last_right = tx + width;
                tx += width + 10;
            }
        }
        if !self.s.expanded && row > 0 {
            self.c.text(more, last_right, r[1] + 3, WHITE, true);
        }
    }
    /// `BaseDialog`: gives the left top
    fn dialog(&mut self, w: i32, h: i32, title: &str) -> (i32, i32) {
        let (sw, sh) = mc::gui_size();
        // `rRenderBlackOverlay`
        self.c.gradient(0, 0, sw, sh, 0xc010_1010, 0xd010_1010);
        let (x, y) = ((sw - w) / 2, (sh - h) / 2);
        self.c.fill(x, y, x + w, y + h, 0xff00_0000);
        self.c.outline(x, y, w, h, 0xff99_9999);
        self.hit([x, y, w, h], Act::Nothing);
        self.centered(&format!("§l{title}"), x + w / 2, y + 8, WHITE);
        (x, y)
    }
    fn key_dialog(&mut self, opt: Opt) {
        const ROWS: [&str; 5] = ["activate_on", "context", "allow_extra_keys", "order_sensitive", "modifier_key"];
        let (title, alt) = (tr("advanced_keybind_settings"), tr("advanced_keybind_settings.alt_key_title"));
        let widest = ROWS.iter().map(|r| mc::text_width(&tr(r))).max().unwrap_or(0);
        let alt_width = mc::text_width(&format!("§l{alt}"));
        let w = (widest + 152).max(mc::text_width(&format!("§l{title}"))).max(alt_width) + 20;
        let (x, y) = self.dialog(w, 10 * 20 + 12, &title);
        let (now, plain) = (opt.state().main.settings.unwrap_or_else(|| default_settings(opt)), default_settings(opt));
        for (i, row) in ROWS.iter().enumerate() {
            let top = y + 22 + 20 * i as i32;
            let r = [x + w - 160, top, 150, 20];
            let end = self.reset(r, setting_number(&now, i) != setting_number(&plain, i), Act::ResetSetting(i));
            let text = match i {
                2 | 3 => tr(if setting_number(&now, i) == 1 { "true" } else { "false" }),
                _ => setting_text(&now, i),
            };
            self.button([r[0], top, end - r[0], 20], &text, true, Act::Setting(i));
            self.c.text(tr(row), x + 10, top + 6, WHITE, true);
        }
        let alt_top = y + 17 + 100;
        self.c.text(format!("§l{alt}"), x + (w - alt_width) / 2, alt_top + 12, WHITE, true);
        for i in 0..3usize {
            let top = alt_top + 20 * i as i32 + 27;
            let r = [x + w - 160, top, 150, 20];
            let set = opt.state().alternatives.get(i).is_some_and(|k| !k.keys.is_empty());
            let end = self.reset(r, set, Act::ResetKeys(opt, i + 1));
            self.key_button([r[0], top, end - r[0], 20], opt, i + 1);
            let n = (i + 1).to_string();
            self.c.text(mc::translate(&format!("{TEXT}advanced_keybind_settings.alt_key_label")).replace("%d", &n).replace("%s", &n), x + 10, top + 6, WHITE, true);
        }
    }
    fn color_dialog(&mut self, first: [i32; 4], now: [i32; 4]) {
        const ROWS: [&str; 4] = ["alpha", "red", "green", "blue"];
        let title = tr("color_picker_dialog");
        let widest = ROWS.iter().map(|r| mc::text_width(&tr(&format!("colorpicker.{r}")))).max().unwrap_or(0);
        let w = (widest + 182).max(mc::text_width(&format!("§l{title}"))) + 20;
        let (x, y) = self.dialog(w, 4 * 24 + 80, &title);
        for (i, row) in ROWS.iter().enumerate() {
            let top = y + 22 + 20 * i as i32;
            self.number(Number::Channel(i), [x + w - 190, top, 180, 20], now[i] != first[i]);
            self.c.text(tr(&format!("colorpicker.{row}")), x + 10, top + 6, WHITE, true);
        }
        self.color_square([x + 10, y + 26 + 80, w - 20, 62], argb(now), Some(Act::Nothing));
    }
}
fn argb(c: [i32; 4]) -> u32 {
    c.iter().fold(0, |all, v| (all << 8) | (*v as u32 & 255))
}
fn key_id(opt: Opt, which: usize) -> u64 {
    u64::from(opt.0) * 8 + which as u64
}
fn default_settings(opt: Opt) -> Settings {
    opt.row().kind.default_settings().unwrap_or(Settings::new(Context::Ingame, false, true))
}
fn setting_number(s: &Settings, i: usize) -> usize {
    match i {
        0 => s.activate_on as usize,
        1 => s.context as usize,
        2 => usize::from(s.allow_extra_keys),
        3 => usize::from(s.order_sensitive),
        _ => s.modifier_key as usize,
    }
}
fn set_setting(s: &mut Settings, i: usize, v: usize) {
    match i {
        0 => s.activate_on = [KeyAction::Press, KeyAction::Release, KeyAction::Both, KeyAction::Repeat][v],
        1 => s.context = [Context::Ingame, Context::Gui, Context::Any][v],
        2 => s.allow_extra_keys = v == 1,
        3 => s.order_sensitive = v == 1,
        _ => s.modifier_key = [ModifierKey::Differentiate, ModifierKey::Normal][v],
    }
}
fn setting_text(s: &Settings, i: usize) -> String {
    let (name, value) = match i {
        0 => ("key_action", ACTIONS[s.activate_on as usize]),
        1 => ("context", CONTEXTS[s.context as usize]),
        _ => ("modifier_key", MODIFIERS[s.modifier_key as usize]),
    };
    mc::translate(&format!("libipn.common.enum.{name}.{}", value.to_lowercase()))
}
fn button_text(name: &str, reloaded: bool) -> String {
    let of = |key: &str| mc::translate(&format!("inventoryprofiles.gui.config.{key}"));
    match name {
        "OpenConfigFolderButtonInfo" => of("button.open_config_folder"),
        "ReloadRuleFileButtonInfo" if reloaded => of("button.reload_rule_files.reloaded"),
        "ReloadRuleFileButtonInfo" => of("button.reload_rule_files"),
        "OpenProfilesHelpButtonInfo" => of("profiles_help_button"),
        "OpenProfilesConfigButtonInfo" => of("profiles_config_button"),
        "GenerateRuleListButtonInfo" => "generate native_rules.txt".into(),
        "GenerateTagVanillaTxtButtonInfo" => "generate tags.*.txt".into(),
        "GenerateTagsAsJson" => "Make Generator Script".into(),
        "ExportHints(true)" => "Export Hints Data for integration".into(),
        "ExportHints(false)" => "Export Hints Data as separate files".into(),
        other => other.into(),
    }
}
/// `configWidget.text`, which only the plain `Widget` has: empty
fn widget_text(_: Opt) -> String {
    String::new()
}
impl State {
    fn number(&self, n: Number) -> (i32, i32, i32) {
        match n {
            Number::Opt(opt) => match opt.row().kind {
                Kind::Int(_, min, max) => (opt.int(), min, max),
                _ => (0, 0, 1),
            },
            Number::Channel(i) => match self.dialog {
                Some(Dialog::Color(_, _, now)) => (now[i], 0, 255),
                _ => (0, 0, 255),
            },
        }
    }
    fn set_number(&mut self, n: Number, v: i32) {
        let (_, min, max) = self.number(n);
        let v = v.clamp(min, max);
        match n {
            Number::Opt(opt) => opt.set(Value::Int(v)),
            Number::Channel(i) => {
                if let Some(Dialog::Color(opt, _, now)) = &mut self.dialog {
                    now[i] = v;
                    opt.set(Value::Color(argb(*now)));
                }
            }
        }
    }
    fn slide(&mut self, n: Number, r: Rect, x: i32) {
        let (_, min, max) = self.number(n);
        let at = (f64::from(x - (r[0] + 4)) / f64::from(r[2] - 8)).clamp(0.0, 1.0);
        self.set_number(n, (at * f64::from(max - min) + f64::from(min)) as i32);
    }
    /// The text field in use changed
    fn typed(&mut self) {
        match self.focus {
            Some((Box_::Text(opt), _)) => opt.set(Value::Text(self.field.text())),
            Some((Box_::Number(n), _)) => {
                let text = self.field.text();
                if let Ok(v) = if text.is_empty() { Ok(0.0) } else { text.parse::<f64>() } {
                    self.set_number(n, v as i32);
                }
            }
            _ => {}
        }
    }
    fn focused(&mut self) -> Option<&mut Field> {
        match self.focus?.0 {
            Box_::Search => Some(&mut self.search),
            _ => Some(&mut self.field),
        }
    }
}

pub fn draw() -> Canvas {
    STATE.with_borrow_mut(|s| {
        let (w, h) = mc::gui_size();
        let mut ui = Ui { c: Canvas::default(), hits: Vec::new(), mouse: mc::mouse(), clip: None, live: s.dialog.is_none(), tips: Vec::new(), s };
        ui.c.text(mc::translate_with("inventoryprofiles.gui.config.title", &["2.3.8"]), 20, 10, WHITE, true);
        let search = tr("settings_screen.search-box");
        let label = mc::text_width(&search);
        ui.c.text(&search, 20, 32, WHITE, true);
        if ui.over([18, 30, label + 4, 13]) {
            ui.tip(tr("description.settings_screen.search-box"));
        }
        let (left, r_width) = (label + 30, mc::text_width("R") + 9);
        let end = w - 10 - r_width;
        let changed = !ui.s.search.text().is_empty();
        ui.button([end, 30, r_width, 10], "R", changed, Act::ResetSearch);
        ui.text_box(Box_::Search, [left + 2, 31, end - 1 - 2 - left - 2, 10], "");
        let pages = pages();
        let names: Vec<String> = pages.iter().map(|d| mc::translate(&format!("inventoryprofiles.gui.config.{}", d.key))).collect();
        let nav = names.iter().map(|n| mc::text_width(n) + 20).max().unwrap_or(0);
        ui.s.page = ui.s.page.min(pages.len() - 1);
        for (i, name) in names.iter().enumerate() {
            ui.button([10, 45 + 22 * i as i32, nav, 20], name, i != ui.s.page, Act::Page(i));
        }
        let page = ui.s.page;
        ui.page(pages[page], [10 + nav + 5, 45, w - 10 - (10 + nav + 5), h - 10 - 45]);
        ui.hotkey(config::OPEN_CONFIG_MENU, [w - 160, 5, 150, 20]);
        if let Some(dialog) = &ui.s.dialog {
            // the dialog's own clicks only
            ui.hits.clear();
            ui.tips.clear();
            ui.live = true;
            match *dialog {
                Dialog::Keys(opt) => ui.key_dialog(opt),
                Dialog::Color(_, first, now) => ui.color_dialog(first, now),
            }
        }
        let (mx, my) = ui.mouse;
        for (text, wrap) in std::mem::take(&mut ui.tips) {
            let text = if wrap { mc::wrap(&text, w * 2 / 3) } else { text };
            gui::tooltip(&mut ui.c, &text, mx, my);
        }
        let Ui { c, hits, .. } = ui;
        s.hits = hits;
        c
    })
}

// ---- input ----

pub fn mouse_pressed(button: i32) {
    let mouse = mc::mouse();
    let left = button == 0;
    let act = STATE.with_borrow_mut(|s| {
        let hit = s.hits.iter().rev().find(|h| inside(h.rect, mouse) && h.clip.is_none_or(|c| inside(c, mouse)));
        let act = hit.map(|h| h.act);
        if !matches!(act, Some(Act::Type(..))) {
            s.focus = None;
        }
        act
    });
    let Some(act) = act else {
        if left && STATE.with_borrow(|s| s.dialog.is_some()) {
            close_dialog();
        }
        return;
    };
    let quiet = matches!(act, Act::Nothing | Act::Track | Act::Type(..) | Act::Slide(..));
    let any_button = matches!(act, Act::Step(_) | Act::Setting(_) | Act::KeySettings(_) | Act::ScrollTo(_) | Act::Slides(_) | Act::Color(_));
    if !left && !any_button {
        return;
    }
    if !quiet || matches!(act, Act::Slide(..)) {
        mc::click_sound();
    }
    let by = match button {
        0 => 1,
        1 => -1,
        _ => 0,
    };
    STATE.with_borrow_mut(|s| match act {
        Act::Nothing => {}
        Act::Page(i) => {
            s.page = i;
            s.scroll = 0;
            s.typed.clear();
        }
        Act::ScrollTo(y) => s.scroll = y.clamp(0, s.list.max()),
        Act::Step(opt) => match opt.row().kind {
            Kind::Bool(_) | Kind::Toggle(..) if by != 0 => opt.toggle(),
            _ => opt.step(by),
        },
        Act::Reset(opt) => {
            opt.reset();
            s.typed.retain(|n| *n != Number::Opt(opt));
        }
        Act::ResetKeys(opt, 0) => opt.edit(|st| st.main.keys = opt.row().kind.default_keybind().keys),
        Act::ResetKeys(opt, i) => opt.edit(|st| {
            if let Some(k) = st.alternatives.get_mut(i - 1) {
                k.keys.clear();
            }
        }),
        Act::ResetSearch => s.search = Field::default(),
        Act::ResetNumber(n) => match (n, &s.dialog) {
            (Number::Opt(opt), _) => opt.reset(),
            (Number::Channel(i), Some(Dialog::Color(_, first, _))) => {
                let v = first[i];
                s.set_number(n, v);
            }
            _ => {}
        },
        Act::SetKey(opt, which) => assign(opt, which),
        Act::KeySettings(opt) if by == 1 => {
            opt.edit(|st| st.alternatives.resize(st.alternatives.len().max(3), Keybind::default()));
            s.dialog = Some(Dialog::Keys(opt));
        }
        Act::KeySettings(opt) if by == -1 => opt.edit(|st| st.main.settings = opt.row().kind.default_settings()),
        Act::KeySettings(_) => {}
        Act::Color(opt) => {
            let c = opt.color();
            let c = [24, 16, 8, 0].map(|by| (c >> by & 255) as i32);
            s.dialog = Some(Dialog::Color(opt, c, c));
        }
        Act::Slides(n) => {
            if s.typed.contains(&n) {
                s.typed.retain(|m| *m != n);
            } else {
                s.typed.push(n);
            }
        }
        Act::Slide(n, r) => {
            s.drag = Some(Drag::Slider(n, r));
            s.slide(n, r, mouse.0);
        }
        Act::Type(which, r) => {
            if s.focus.is_none_or(|f| f.0 != which) {
                match which {
                    Box_::Text(opt) => s.field = Field::new(&opt.text()),
                    Box_::Number(n) => s.field = Field::new(&s.number(n).0.to_string()),
                    Box_::Search => {}
                }
            }
            s.focus = Some((which, r));
            s.drag = Some(Drag::Text);
            if let Some(f) = s.focused() {
                f.click(mouse.0 - r[0] - 4, input::any(&input::SHIFTS));
            }
        }
        Act::Button(_, name) => match name {
            "OpenConfigFolderButtonInfo" => open_path(&crate::loader::folder()),
            "ReloadRuleFileButtonInfo" => {
                crate::loader::reload(true);
                s.reloaded = mc::millis() + 5000;
            }
            "OpenProfilesHelpButtonInfo" => {
                mc::host(|h| h.open_url("https://inventory-profiles-next.github.io/profiles/"));
            }
            "OpenProfilesConfigButtonInfo" if mc::in_game() => open_path(&crate::profiles::file()),
            "GenerateRuleListButtonInfo" => crate::developer::rule_list(),
            "GenerateTagVanillaTxtButtonInfo" => crate::developer::tags(),
            "GenerateTagsAsJson" => crate::developer::screens(),
            "ExportHints(true)" => crate::developer::export_hints(true),
            "ExportHints(false)" => crate::developer::export_hints(false),
            _ => {}
        },
        Act::Setting(i) => change_setting(s, |now, _| {
            let count = [4, 3, 2, 2, 2][i];
            let v = (setting_number(now, i) as i32 + by).rem_euclid(count);
            set_setting(now, i, v as usize);
        }),
        Act::ResetSetting(i) => change_setting(s, |now, plain| set_setting(now, i, setting_number(plain, i))),
        Act::Track => {
            let thumb = s.list.thumb_rect(s.scroll);
            if !inside(thumb, mouse) {
                s.scroll = s.list.scroll_of(mouse.1 - s.list.view[1] - s.list.thumb() / 2);
            }
            s.drag = Some(Drag::Thumb(mouse.1, s.list.thumb_y(s.scroll)));
        }
    });
}
fn change_setting(s: &State, f: impl FnOnce(&mut Settings, &Settings)) {
    if let Some(Dialog::Keys(opt)) = s.dialog {
        let plain = default_settings(opt);
        opt.edit(|st| f(st.main.settings.get_or_insert(plain), &plain));
    }
}
fn assign(opt: Opt, which: usize) {
    let normal = opt.state().main.settings.unwrap_or_else(|| default_settings(opt)).modifier_key == ModifierKey::Normal;
    input::assign(key_id(opt, which), normal, move |keys| {
        opt.edit(|st| {
            if which == 0 {
                st.main.keys = keys;
            } else {
                st.alternatives.resize(st.alternatives.len().max(3), Keybind::default());
                st.alternatives[which - 1].keys = keys;
            }
        });
    });
}
/// `Util.getPlatform().openFile`
fn open_path(path: &std::path::Path) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if let Err(e) = std::process::Command::new(program).arg(full).spawn() {
        crate::log::error(format_args!("Couldn't open {}: {e}", path.display()));
    }
}
fn close_dialog() {
    forget_empty_keys();
    STATE.with_borrow_mut(|s| {
        s.dialog = None;
        s.focus = None;
        s.typed.retain(|n| !matches!(n, Number::Channel(_)));
    });
}
pub fn mouse_released() {
    STATE.with_borrow_mut(|s| s.drag = None);
}
pub fn mouse_dragged() {
    let mouse = mc::mouse();
    STATE.with_borrow_mut(|s| match s.drag {
        Some(Drag::Thumb(from, thumb)) => s.scroll = s.list.scroll_of(thumb + mouse.1 - from),
        Some(Drag::Slider(n, r)) => s.slide(n, r, mouse.0),
        Some(Drag::Text) => {
            let left = s.focus.map_or(0, |f| f.1[0]);
            if let Some(f) = s.focused() {
                f.click(mouse.0 - left - 4, true);
            }
        }
        None => {}
    });
}
pub fn scrolled(by: f64) {
    let mouse = mc::mouse();
    STATE.with_borrow_mut(|s| {
        let [x, y, w, h] = s.list.view;
        if s.dialog.is_none() && inside([x - 3, y - 3, w + 9, h + 6], mouse) && !s.expanded {
            s.scroll = (s.scroll - (by * 20.0) as i32).clamp(0, s.list.max());
        }
    });
}
/// True when the screen is to close
pub fn key_pressed(key: &str, modifiers: u32) -> bool {
    if key == "key.keyboard.escape" {
        if STATE.with_borrow(|s| s.dialog.is_some()) {
            close_dialog();
            return false;
        }
        return input::assigning().is_none();
    }
    STATE.with_borrow_mut(|s| {
        let number = matches!(s.focus, Some((Box_::Number(_), _)));
        if let Some(f) = s.focused()
            && f.key(key, modifiers, if number { number_text } else { any_text })
        {
            s.typed();
        }
    });
    false
}
fn any_text(_: &str) -> bool {
    true
}
/// `-?[0-9]*`
fn number_text(t: &str) -> bool {
    t.strip_prefix('-').unwrap_or(t).bytes().all(|b| b.is_ascii_digit())
}
pub fn char_typed(c: char) {
    STATE.with_borrow_mut(|s| {
        let number = matches!(s.focus, Some((Box_::Number(_), _)));
        if let Some(f) = s.focused()
            && f.insert(&c.to_string(), if number { number_text } else { any_text })
        {
            s.typed();
        }
    });
}
