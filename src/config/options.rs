//! libIPN's options (`ConfigBoolean`, `ConfigHotkey`, `ConfigKeyToggleBoolean`, ...), keybinds and their JSON.

use std::sync::{LazyLock, Mutex, MutexGuard};

use super::enums::Names;
use super::keys::KEYS;
use super::table::{DECLARATIONS, ROWS};
use crate::json::Json;
use crate::log;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Ingame,
    Gui,
    Any,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Press,
    Release,
    Both,
    Repeat,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierKey {
    Differentiate,
    Normal,
}
impl Context {
    pub fn valid(self, playing: bool) -> bool {
        match self {
            Context::Ingame => playing,
            Context::Gui => !playing,
            Context::Any => true,
        }
    }
}
impl KeyAction {
    pub fn valid(self, action: i32) -> bool {
        match self {
            KeyAction::Press => action == 1,
            KeyAction::Release => action == 0,
            KeyAction::Both => action == 0 || action == 1,
            KeyAction::Repeat => action == 2,
        }
    }
}
/// The left key for either of a pair
pub fn normal_modifiers(keys: &[i32]) -> Vec<i32> {
    let mut out = Vec::new();
    for k in keys.iter().map(|k| modifier(*k).map_or(*k, |(main, _)| main)) {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}
pub const CONTEXTS: [&str; 3] = ["INGAME", "GUI", "ANY"];
pub const ACTIONS: [&str; 4] = ["PRESS", "RELEASE", "BOTH", "REPEAT"];
pub const MODIFIERS: [&str; 2] = ["DIFFERENTIATE", "NORMAL"];

/// `KeybindSettings`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub context: Context,
    pub activate_on: KeyAction,
    pub allow_extra_keys: bool,
    pub order_sensitive: bool,
    pub modifier_key: ModifierKey,
}
impl Settings {
    pub const fn new(context: Context, allow_extra_keys: bool, order_sensitive: bool) -> Self {
        Settings { context, activate_on: KeyAction::Press, allow_extra_keys, order_sensitive, modifier_key: ModifierKey::Normal }
    }
    fn handle_keys(&self, keys: &[i32]) -> Vec<i32> {
        if self.modifier_key == ModifierKey::Differentiate || !keys.iter().any(|k| modifier(*k).is_some()) {
            return keys.to_vec();
        }
        let mut out = Vec::new();
        for k in keys.iter().map(|k| modifier(*k).map_or(*k, |(main, _)| main)) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
        out
    }
    /// `validates`
    pub fn validates(&self, pressed: &[i32], registered: &[i32], just_pressed: bool) -> bool {
        if registered.is_empty() {
            return false;
        }
        let (pressed, registered) = (self.handle_keys(pressed), self.handle_keys(registered));
        if pressed.len() < registered.len() || (!self.allow_extra_keys && pressed.len() != registered.len()) {
            return false;
        }
        if self.order_sensitive {
            let mut keys = &pressed[..];
            if !just_pressed {
                while keys.last().is_some_and(|k| Some(k) != registered.last()) {
                    keys = &keys[..keys.len() - 1];
                }
            }
            keys.ends_with(&registered)
        } else {
            (!just_pressed || pressed.last().is_some_and(|k| registered.contains(k))) && registered.iter().all(|k| pressed.contains(k))
        }
    }
    fn to_json(self, default: Settings) -> Json {
        let mut o = Vec::new();
        let mut put = |k: &str, changed: bool, v: Json| {
            if changed {
                o.push((k.to_owned(), v));
            }
        };
        let text = |s: &str| Json::Text(s.to_owned());
        put("activate_on", self.activate_on != default.activate_on, text(ACTIONS[self.activate_on as usize]));
        put("context", self.context != default.context, text(CONTEXTS[self.context as usize]));
        put("allow_extra_keys", self.allow_extra_keys != default.allow_extra_keys, Json::Bool(self.allow_extra_keys));
        put("order_sensitive", self.order_sensitive != default.order_sensitive, Json::Bool(self.order_sensitive));
        put("modifier_key", self.modifier_key != default.modifier_key, text(MODIFIERS[self.modifier_key as usize]));
        Json::Object(o)
    }
    fn from_json(default: Settings, json: &Json) -> Settings {
        let mut s = default;
        for (key, value) in json.object().unwrap_or_default() {
            let at = |names: &[&str]| value.content().and_then(|v| names.iter().position(|n| *n == v));
            match key.as_str() {
                "activate_on" => {
                    s.activate_on = at(&ACTIONS).map_or(default.activate_on, |i| [KeyAction::Press, KeyAction::Release, KeyAction::Both, KeyAction::Repeat][i]);
                }
                "context" => s.context = at(&CONTEXTS).map_or(default.context, |i| [Context::Ingame, Context::Gui, Context::Any][i]),
                "allow_extra_keys" => s.allow_extra_keys = value.bool().unwrap_or(default.allow_extra_keys),
                "order_sensitive" => s.order_sensitive = value.bool().unwrap_or(default.order_sensitive),
                "modifier_key" => {
                    s.modifier_key = at(&MODIFIERS).map_or(default.modifier_key, |i| [ModifierKey::Differentiate, ModifierKey::Normal][i]);
                }
                _ => log::warn(format_args!("Unknown config key '{key}' with value '{value:?}'")),
            }
        }
        s
    }
}

// ---- KeyCodes ----

/// The left key and the name of a modifier (`MODIFIER_KEY_CODES`, `MODIFIER_DISPLAY_TEXTS`)
pub fn modifier(code: i32) -> Option<(i32, &'static str)> {
    Some(match code {
        225 | 229 => (225, "Shift"),
        224 | 228 => (224, "Ctrl"),
        226 | 230 => (226, "Alt"),
        227 | 231 => (227, "Win"),
        _ => return None,
    })
}
pub fn key_name(code: i32) -> String {
    KEYS.iter().find(|k| k.2 == code).map_or_else(|| format!("keycode {code}"), |k| k.0.to_owned())
}
pub fn key_code(name: &str) -> Option<i32> {
    KEYS.iter().find(|k| k.0 == name).map(|k| k.2).filter(|c| *c != -1)
}
pub fn friendly_name(code: i32) -> String {
    KEYS.iter().find(|k| k.2 == code).map_or_else(|| key_name(code), |k| k.1.to_owned())
}
/// `IKeybind.getKeyCodes`
pub fn key_codes(storage: &str) -> Vec<i32> {
    let mut out = Vec::new();
    for code in storage.split(',').filter_map(|n| key_code(n.trim())) {
        if !out.contains(&code) {
            out.push(code);
        }
    }
    out
}

/// `MainKeybind`, and `AlternativeKeybind` with `settings` left out until it has its own.
#[derive(Clone, Debug, Default)]
pub struct Keybind {
    pub keys: Vec<i32>,
    pub settings: Option<Settings>,
}

// ---- options ----

pub enum Kind {
    Bool(bool),
    /// default, min, max
    Int(i32, i32, i32),
    Text(&'static str),
    /// `0xAARRGGBB`
    Color(u32),
    Enum(&'static Names, &'static str),
    Hotkey(&'static str, Settings),
    /// `ConfigKeyToggleBoolean`
    Toggle(bool, Settings),
    Button(&'static str),
}
pub struct Row {
    pub key: &'static str,
    pub kind: Kind,
}
pub enum Entry {
    Category(&'static str),
    Option(Opt),
}
/// `ConfigDeclaration`
pub struct Decl {
    pub key: &'static str,
    pub entries: &'static [Entry],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Opt(pub u16);

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    None,
    Bool(bool),
    Int(i32),
    Text(String),
    Color(u32),
    Enum(usize),
}
#[derive(Clone)]
pub struct State {
    pub value: Value,
    pub main: Keybind,
    pub alternatives: Vec<Keybind>,
}

static STATES: LazyLock<Mutex<Vec<State>>> = LazyLock::new(|| {
    let all = ROWS.iter().map(|r| State { value: r.kind.default(), main: r.kind.default_keybind(), alternatives: Vec::new() });
    Mutex::new(all.collect())
});
fn states() -> MutexGuard<'static, Vec<State>> {
    STATES.lock().unwrap_or_else(|e| e.into_inner())
}

/// `CATEGORY_ORIGINAL_ORDER`'s default: the creative category tabs in the game's order (`makeDefaultList`).
pub const CATEGORY_ORDER: &str = "itemGroup.buildingBlocks, itemGroup.coloredBlocks, itemGroup.natural, itemGroup.functional, \
     itemGroup.redstone, itemGroup.tools, itemGroup.combat, itemGroup.foodAndDrink, itemGroup.ingredients, itemGroup.spawnEggs, itemGroup.op";

impl Kind {
    pub fn default(&self) -> Value {
        match self {
            Kind::Bool(b) | Kind::Toggle(b, _) => Value::Bool(*b),
            Kind::Int(v, ..) => Value::Int(*v),
            Kind::Text(s) => Value::Text((*s).to_owned()),
            Kind::Color(c) => Value::Color(*c),
            Kind::Enum(names, d) => Value::Enum(names.names.iter().position(|n| n == d).unwrap_or(0)),
            Kind::Hotkey(..) | Kind::Button(_) => Value::None,
        }
    }
    pub fn default_settings(&self) -> Option<Settings> {
        match self {
            Kind::Hotkey(_, s) | Kind::Toggle(_, s) => Some(*s),
            _ => None,
        }
    }
    pub fn default_keybind(&self) -> Keybind {
        let keys = if let Kind::Hotkey(k, _) = self { key_codes(k) } else { Vec::new() };
        Keybind { keys, settings: self.default_settings() }
    }
    fn read(&self, json: &Json) -> Option<Value> {
        let content = json.content()?;
        Some(match self {
            Kind::Bool(_) | Kind::Toggle(..) => Value::Bool(json.bool()?),
            Kind::Int(_, lo, hi) => Value::Int((json.int()? as i32).clamp(*lo, *hi)),
            Kind::Text(_) => Value::Text(content),
            Kind::Color(_) => Value::Color(from_html_color(&content)?),
            Kind::Enum(names, _) => Value::Enum(names.names.iter().position(|n| *n == content)?),
            Kind::Hotkey(..) | Kind::Button(_) => return None,
        })
    }
    fn write(&self, value: &Value) -> Json {
        match (self, value) {
            (Kind::Enum(names, _), Value::Enum(i)) => Json::Text(names.names[*i].to_owned()),
            (_, Value::Bool(b)) => Json::Bool(*b),
            (_, Value::Int(i)) => Json::Number(i.to_string()),
            (_, Value::Text(s)) => Json::Text(s.clone()),
            (_, Value::Color(c)) => Json::Text(html_color(*c)),
            _ => Json::Null,
        }
    }
}

/// `#RRGGBBAA`
pub fn html_color(c: u32) -> String {
    format!("#{:06X}{:02X}", c & 0xFFFFFF, c >> 24)
}
/// `htmlColorToMinecraftColor`
pub fn from_html_color(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#')?;
    let rgb = u32::from_str_radix(hex.get(..6)?, 16).ok()?;
    let alpha = if hex.len() > 6 { u32::from_str_radix(hex.get(6..8)?, 16).ok()? } else { 0xFF };
    Some(alpha << 24 | rgb)
}

impl Opt {
    pub fn row(self) -> &'static Row {
        &ROWS[usize::from(self.0)]
    }
    pub fn key(self) -> &'static str {
        self.row().key
    }
    pub fn state(self) -> State {
        states()[usize::from(self.0)].clone()
    }
    pub fn edit(self, f: impl FnOnce(&mut State)) {
        f(&mut states()[usize::from(self.0)]);
    }
    pub fn value(self) -> Value {
        states()[usize::from(self.0)].value.clone()
    }
    pub fn set(self, value: Value) {
        self.edit(|s| s.value = value);
    }
    pub fn bool(self) -> bool {
        self.value() == Value::Bool(true)
    }
    pub fn toggle(self) {
        let v = !self.bool();
        self.set(Value::Bool(v));
    }
    pub fn int(self) -> i32 {
        if let Value::Int(i) = self.value() { i } else { 0 }
    }
    pub fn text(self) -> String {
        if let Value::Text(s) = self.value() { s } else { String::new() }
    }
    pub fn color(self) -> u32 {
        if let Value::Color(c) = self.value() { c } else { 0 }
    }
    /// The chosen name of an enum option
    pub fn choice(self) -> &'static str {
        match (&self.row().kind, self.value()) {
            (Kind::Enum(names, _), Value::Enum(i)) => names.names[i],
            _ => "",
        }
    }
    /// The main keybind and the alternatives, each with the settings it uses
    pub fn keybinds(self) -> Vec<(Vec<i32>, Settings)> {
        let state = self.state();
        let Some(main) = state.main.settings else { return Vec::new() };
        let all = std::iter::once(&state.main).chain(&state.alternatives);
        all.map(|k| (k.keys.clone(), k.settings.unwrap_or(main))).collect()
    }
    /// The value of an enum option as the screens show it
    pub fn shown_value(self) -> String {
        let (Kind::Enum(names, _), Value::Enum(i)) = (&self.row().kind, self.value()) else { return String::new() };
        let Some(key) = names.key(i) else { return names.names[i].to_owned() };
        if names.names[i] == "GLOBAL" {
            let order = crate::config::SORT_ORDER.shown_value();
            return crate::mc::translate_with(&key, &[order.split('(').next().unwrap_or_default().trim_end()]);
        }
        crate::mc::translate(&key)
    }
    /// `toggleNext`, `togglePrevious`
    pub fn step(self, by: i32) {
        if let (Kind::Enum(names, _), Value::Enum(i)) = (&self.row().kind, self.value()) {
            self.set(Value::Enum((i as i32 + by).rem_euclid(names.names.len() as i32) as usize));
        }
    }
    pub fn is_modified(self) -> bool {
        self.to_json().is_some()
    }
    pub fn reset(self) {
        let row = self.row();
        self.edit(|s| {
            s.value = row.kind.default();
            s.main = row.kind.default_keybind();
            for alternative in &mut s.alternatives {
                *alternative = Keybind::default();
            }
        });
    }

    /// What is saved: nothing while the option is at its default.
    fn to_json(self) -> Option<Json> {
        let (row, state) = (self.row(), self.state());
        let Some(default) = row.kind.default_settings() else {
            return (state.value != row.kind.default()).then(|| row.kind.write(&state.value));
        };
        let mut o = Vec::new();
        let main = state.main.settings.unwrap_or(default);
        let mut keybind = Vec::new();
        if state.main.keys != row.kind.default_keybind().keys {
            keybind.push(("keys".to_owned(), storage(&state.main.keys)));
        }
        if main != default {
            keybind.push(("settings".to_owned(), main.to_json(default)));
        }
        if !keybind.is_empty() {
            o.push(("main".to_owned(), Json::Object(keybind)));
        }
        if !state.alternatives.is_empty() {
            let one = |k: &Keybind| {
                let mut o = Vec::new();
                if !k.keys.is_empty() {
                    o.push(("keys".to_owned(), storage(&k.keys)));
                }
                if let Some(s) = k.settings {
                    o.push(("settings".to_owned(), s.to_json(main)));
                }
                Json::Object(o)
            };
            o.push(("alternatives".to_owned(), Json::Array(state.alternatives.iter().map(one).collect())));
        }
        if state.value != row.kind.default() {
            o.push(("value".to_owned(), row.kind.write(&state.value)));
        }
        (!o.is_empty()).then_some(Json::Object(o))
    }

    fn from_json(self, json: &Json) {
        let row = self.row();
        let Some(default) = row.kind.default_settings() else {
            let value = row.kind.read(json);
            if value.is_none() {
                log::warn(format_args!("Failed to set config value for '{}' from the JSON element '{json:?}'", self.key()));
            }
            self.set(value.unwrap_or_else(|| row.kind.default()));
            return;
        };
        if json.object().is_none() {
            // an option that had no keybind in an older version
            if let Some(value) = row.kind.read(json) {
                self.set(value);
            }
            return;
        }
        self.reset();
        let read = |json: &Json, inherited: Settings| Keybind {
            keys: json.get("keys").and_then(Json::content).map(|s| key_codes(&s)).unwrap_or_default(),
            settings: json.get("settings").map(|s| Settings::from_json(inherited, s)),
        };
        self.edit(|state| {
            if let Some(value) = json.get("value").and_then(|v| row.kind.read(v)) {
                state.value = value;
            }
            if let Some(main) = json.get("main") {
                let new = read(main, default);
                if main.get("keys").is_some() {
                    state.main.keys = new.keys;
                }
                state.main.settings = Some(new.settings.unwrap_or(default));
            }
            let main = state.main.settings.unwrap_or(default);
            let all = json.get("alternatives").and_then(Json::array).unwrap_or_default();
            state.alternatives = all.iter().map(|a| read(a, main)).filter(|k| !k.keys.is_empty() || k.settings.is_some()).collect();
        });
    }
}

fn storage(keys: &[i32]) -> Json {
    Json::Text(keys.iter().map(|k| key_name(*k)).collect::<Vec<_>>().join(","))
}

/// `List<ConfigDeclaration>.toMultiConfig().toJsonElement()`
pub fn save() -> Json {
    let mut all = Vec::new();
    for decl in DECLARATIONS {
        let mut o: Vec<(String, Json)> = Vec::new();
        for entry in decl.entries {
            let Entry::Option(option) = entry else { continue };
            if o.iter().any(|(k, _)| k == option.key()) {
                continue;
            }
            if let Some(json) = option.to_json() {
                o.push((option.key().to_owned(), json));
            }
        }
        if !o.is_empty() {
            all.push((decl.key.to_owned(), Json::Object(o)));
        }
    }
    Json::Object(all)
}

pub fn load(json: &Json) {
    for i in 0..ROWS.len() {
        Opt(i as u16).reset();
    }
    for (name, options) in json.object().unwrap_or_default() {
        let Some(decl) = DECLARATIONS.iter().find(|d| d.key == name) else {
            log::warn(format_args!("Unknown config key '{name}'"));
            continue;
        };
        for (key, value) in options.object().unwrap_or_default() {
            let known = decl.entries.iter().find_map(|e| match e {
                Entry::Option(o) if o.key() == key => Some(*o),
                _ => None,
            });
            match known {
                Some(option) => option.from_json(value),
                None => log::warn(format_args!("Unknown config key '{key}' with value '{value:?}'")),
            }
        }
    }
}
