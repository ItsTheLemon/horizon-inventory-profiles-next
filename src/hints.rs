//! `HintsManagerNG`: what the config says about single screens, by the names Minecraft's classes have.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::json::{self, Json};
use crate::{loader, log, mc};

/// `IPNButton`
const NAMES: [&str; 20] = [
    "MOVE_TO_CONTAINER", "MOVE_TO_PLAYER", "SORT", "SORT_COLUMNS", "SORT_ROWS", "CONTINUOUS_CRAFTING", "PROFILE_SELECTOR", "SHOW_EDITOR",
    "SETTINGS", "VILLAGER_DO_GLOBAL_TRADES", "VILLAGER_DO_GLOBAL_TRADES1", "VILLAGER_DO_GLOBAL_TRADES2", "VILLAGER_DO_LOCAL_TRADES",
    "VILLAGER_DO_LOCAL_TRADES1", "VILLAGER_DO_LOCAL_TRADES2", "VILLAGER_GLOBAL_BOOKMARK", "VILLAGER_LOCAL_BOOKMARK", "SORT_PLAYER",
    "SORT_COLUMNS_PLAYER", "SORT_ROWS_PLAYER",
];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonHint {
    pub horizontal: i32,
    pub top: i32,
    pub bottom: i32,
    pub hide: bool,
}
impl ButtonHint {
    fn moved(&self) -> bool {
        *self != ButtonHint::default()
    }
}
#[derive(Clone, Debug, Default)]
pub struct Hint {
    pub ignore: bool,
    pub player_side_only: bool,
    pub disable_fast_swipe: bool,
    pub ignore_crafting_grid: bool,
    pub avoid_shift_click: bool,
    pub force: bool,
    pub ignored_slots: Vec<String>,
    pub buttons: BTreeMap<String, ButtonHint>,
    /// The file it is from
    pub id: Option<String>,
}
impl Hint {
    pub fn button(&self, name: &str) -> ButtonHint {
        self.buttons.get(name).cloned().unwrap_or_default()
    }
    pub fn has_info(&self) -> bool {
        self.disable_fast_swipe || self.player_side_only || self.ignore || self.force || !self.ignored_slots.is_empty() || self.buttons.values().any(ButtonHint::moved)
    }
    fn read(json: &Json) -> Hint {
        let bool = |j: &Json, k: &str| j.get(k).and_then(Json::bool).unwrap_or(false);
        let int = |j: &Json, k: &str| j.get(k).and_then(Json::int).unwrap_or(0) as i32;
        let button = |j: &Json| ButtonHint { horizontal: int(j, "horizontalOffset"), top: int(j, "top"), bottom: int(j, "bottom"), hide: bool(j, "hide") };
        Hint {
            ignore: bool(json, "ignore"),
            player_side_only: bool(json, "playerSideOnly"),
            disable_fast_swipe: bool(json, "disableFastSwipe"),
            ignore_crafting_grid: bool(json, "ignoreCraftingGrid"),
            avoid_shift_click: bool(json, "avoidShiftClick"),
            force: bool(json, "force"),
            ignored_slots: json.get("slotIgnoreInventoryTypes").and_then(Json::array).unwrap_or_default().iter().filter_map(Json::content).collect(),
            buttons: json.get("buttonHints").and_then(Json::object).unwrap_or_default().iter().map(|(k, v)| (k.clone(), button(v))).collect(),
            id: None,
        }
    }
    /// Only what is not the default, and only moved buttons
    fn write(&self) -> Json {
        let mut out = Vec::new();
        let flag = |out: &mut Vec<(String, Json)>, k: &str, v: bool| {
            if v {
                out.push((k.to_owned(), Json::Bool(true)));
            }
        };
        flag(&mut out, "ignore", self.ignore);
        flag(&mut out, "playerSideOnly", self.player_side_only);
        flag(&mut out, "disableFastSwipe", self.disable_fast_swipe);
        let number = |v: i32| Json::Number(v.to_string());
        let button = |b: &ButtonHint| {
            let ints = [("horizontalOffset", b.horizontal), ("top", b.top), ("bottom", b.bottom)];
            let mut o: Vec<_> = ints.iter().filter(|(_, v)| *v != 0).map(|(k, v)| ((*k).to_owned(), number(*v))).collect();
            flag(&mut o, "hide", b.hide);
            Json::Object(o)
        };
        let known = NAMES.iter().filter_map(|n| self.buttons.get_key_value(*n));
        let moved: Vec<_> = known.filter(|(_, b)| b.moved()).map(|(k, b)| (k.clone(), button(b))).collect();
        if !moved.is_empty() {
            out.push(("buttonHints".into(), Json::Object(moved)));
        }
        if !self.ignored_slots.is_empty() {
            out.push(("slotIgnoreInventoryTypes".into(), Json::Array(self.ignored_slots.iter().map(|s| Json::Text(s.clone())).collect())));
        }
        flag(&mut out, "ignoreCraftingGrid", self.ignore_crafting_grid);
        flag(&mut out, "avoidShiftClick", self.avoid_shift_click);
        flag(&mut out, "force", self.force);
        Json::Object(out)
    }
}

type Named = Vec<(String, Hint)>;
#[derive(Default)]
struct State {
    external: Named,
    internal: Named,
}
thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}
fn folder() -> PathBuf {
    let path = loader::folder().join("integrationHints");
    let _ = std::fs::create_dir_all(&path);
    path
}
fn read_named(json: &Json, id: &str) -> Named {
    json.object().unwrap_or_default().iter().map(|(k, v)| (k.clone(), Hint { id: Some(id.to_owned()), ..Hint::read(v) })).collect()
}
fn put(all: &mut Named, new: Named) {
    for (k, v) in new {
        match all.iter_mut().find(|(n, _)| *n == k) {
            Some(old) => old.1 = v,
            None => all.push((k, v)),
        }
    }
}
/// `ModIntegrationHintsNG.json`: mods of other loaders. Nothing in it is about Minecraft's own screens, so it is
/// read only for the two export buttons.
const BUILT_IN: &str = include!("hints_text.rs");
const EXAMPLE: &str = include!("hints_example_text.rs");

pub fn load(from_user: bool) {
    let folder = folder();
    let old = loader::folder().join("SlotIntegrationHints.json");
    if old.exists() {
        let _ = std::fs::rename(old, folder.join("upgraded-From-Pre-v1.2.5.json"));
    }
    let example = folder.join("exampleIntegrationHints.json");
    if !example.exists() {
        let _ = std::fs::write(example, EXAMPLE);
    }
    let mut state = State::default();
    let failed = |id: &str, e: &str| {
        log::error(format_args!("Unable to parse hint file: '{id}'. Error: {e}"));
        if from_user {
            mc::chat(&format!("Error parsing hint file: '{id}'. Error: '{e}'"));
        }
    };
    let files = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_file());
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".json").filter(|n| *n != "exampleIntegrationHints") else { continue };
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| json::Json::parse(&t).map_err(|e| e.to_string())) {
            Ok(j) => put(&mut state.external, read_named(&j, id)),
            Err(e) => failed(id, &e),
        }
    }
    let own = std::fs::read_to_string(loader::folder().join("ModIntegrationOverride.json"));
    match json::Json::parse(own.as_deref().unwrap_or(BUILT_IN)) {
        Ok(j) => j.object().unwrap_or_default().iter().for_each(|(id, all)| put(&mut state.internal, read_named(all, id))),
        Err(e) => failed("", &e.to_string()),
    }
    let (external, internal) = (state.external.len(), state.internal.len());
    let all = external + state.internal.iter().filter(|(k, _)| !state.external.iter().any(|(e, _)| e == k)).count();
    if from_user {
        mc::chat(&format!("Found {all} hints. {internal} internal and {external} external"));
    }
    log::info(format_args!("Effective GUI hints after merge: {all}"));
    STATE.set(state);
}
/// `getHints(Class)`
pub fn get(class: &str) -> Hint {
    STATE.with_borrow(|s| s.external.iter().chain(&s.internal).find(|(k, _)| k == class).map(|(_, h)| h.clone())).unwrap_or_default()
}
/// The editor's changes, kept until `save` or the next load
pub fn change(class: &str, f: impl FnOnce(&mut Hint)) {
    STATE.with_borrow_mut(|s| {
        if !s.external.iter().any(|(k, _)| k == class) {
            let hint = s.internal.iter().find(|(k, _)| k == class).map(|(_, h)| h.clone()).unwrap_or_default();
            s.external.push((class.to_owned(), hint));
        }
        if let Some((_, h)) = s.external.iter_mut().find(|(k, _)| k == class) {
            f(h);
        }
    });
}
fn pretty(all: &[(String, Hint)]) -> String {
    Json::Object(all.iter().map(|(k, h)| (k.clone(), h.write())).collect()).pretty("    ")
}
/// `saveDirty`: the files of these two screens
pub fn save(ids: &[String]) {
    for id in ids {
        let own: Named = STATE.with_borrow(|s| s.external.iter().chain(s.internal.iter().filter(|(k, _)| !s.external.iter().any(|(e, _)| e == k))).filter(|(_, h)| h.id.as_ref() == Some(id) && h.has_info()).cloned().collect());
        let file = folder().join(if id.to_lowercase().ends_with(".json") { id.clone() } else { format!("{id}.json") });
        let _ = std::fs::remove_file(&file);
        if !own.is_empty()
            && let Err(e) = std::fs::write(&file, pretty(&own))
        {
            log::error(format_args!("Failed to write file {}: {e}", file.display()));
        }
    }
    load(false);
}
/// `collectAllWithPriority`
fn collect(external_first: bool) -> BTreeMap<String, Named> {
    STATE.with_borrow(|s| {
        let (first, second) = if external_first { (&s.external, &s.internal) } else { (&s.internal, &s.external) };
        let mut out: BTreeMap<String, Named> = BTreeMap::new();
        for (k, h) in first.iter().chain(second.iter().filter(|(k, _)| !first.iter().any(|(f, _)| f == k))) {
            out.entry(h.id.clone().unwrap_or_default()).or_default().push((k.clone(), h.clone()));
        }
        out
    })
}
pub fn export(separate: bool, external_first: bool) {
    let all = collect(external_first);
    if separate {
        for (id, hints) in &all {
            mc::chat(&format!("Generating {id}.json"));
            let _ = std::fs::write(folder().join(format!("{id}.json")), pretty(hints));
        }
    } else {
        let json = Json::Object(all.iter().map(|(id, h)| (id.clone(), Json::Object(h.iter().map(|(k, h)| (k.clone(), h.write())).collect()))).collect());
        let _ = std::fs::write(loader::folder().join("ModIntegrationExport.json"), json.pretty("    "));
    }
}

/// The class of the screen of a menu type
pub fn screen_class(kind: &str, creative: bool) -> String {
    if creative {
        return "net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen".into();
    }
    format!("net.minecraft.client.gui.screens.inventory.{}Screen", class(kind, true))
}
pub fn menu_class(kind: &str, creative: bool) -> String {
    if creative {
        return "net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen$ItemPickerMenu".into();
    }
    format!("net.minecraft.world.inventory.{}Menu", class(kind, false))
}
fn class(kind: &str, screen: bool) -> &str {
    match kind {
        "inventory" => "Inventory",
        "generic_3x3" => "Dispenser",
        k if k.starts_with("generic_9x") => if screen { "Container" } else { "Chest" },
        "crafter_3x3" => "Crafter",
        "anvil" => "Anvil",
        "beacon" => "Beacon",
        "blast_furnace" => "BlastFurnace",
        "brewing_stand" => "BrewingStand",
        "crafting" => "Crafting",
        "enchantment" => "Enchantment",
        "furnace" => "Furnace",
        "grindstone" => "Grindstone",
        "hopper" => "Hopper",
        "lectern" => "Lectern",
        "loom" => "Loom",
        "merchant" => "Merchant",
        "shulker_box" => "ShulkerBox",
        "smithing" => "Smithing",
        "smoker" => "Smoker",
        "cartography_table" => "CartographyTable",
        "stonecutter" => "Stonecutter",
        k if k.starts_with("horizon:mount") => "HorseInventory",
        k => k,
    }
}
