//! What the mod asks the game's own code for. The host of a running hook is the game itself, so the bridge
//! takes that pointer.

use std::cell::Cell;
use std::sync::OnceLock;

use mod_api::{EffectCategory, Tag};

use crate::mc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pickup,
    QuickMove,
    Swap,
    Throw,
    /// Clones, drags and double clicks, which the mod itself never makes
    Other,
}
pub struct Bridge {
    /// `MultiPlayerGameMode.handleContainerInput`; on the creative screen `InventoryMenu.clicked`. Slot -999 is outside.
    pub click: fn(*mut (), i32, i32, Action) -> bool,
    /// `PotionContents.getAllEffects`: effect, amplifier, duration
    pub potion_effects: fn(&Tag) -> Vec<(String, i32, i32)>,
    /// `#minecraft:tooltip_order`
    pub enchantment_order: fn(*const ()) -> Vec<String>,
    pub parse_snbt: fn(&str) -> Option<Tag>,
    /// The text field of the open screen that takes the keys (`isInputFieldActive`)
    pub typing: fn(*mut ()) -> bool,
    /// The anvil's name field: what it holds, after setting it when asked
    pub anvil_name: fn(*mut (), Option<&str>) -> Option<String>,
    /// `StonecutterMenu`: the selected recipe, after setting it when asked
    pub stonecutter: fn(*mut (), Option<i32>) -> i32,
    /// `ServerboundSelectTradePacket` with the screen's own selection
    pub select_trade: fn(*mut (), i32),
    /// The first shown trade
    pub merchant_scroll: fn(*const ()) -> Option<i32>,
    /// The row under the mouse
    pub merchant_row: fn(*const ()) -> Option<i32>,
    pub anvil_cost: fn(*const ()) -> i32,
    /// `gameProfile.name`
    pub own_name: fn(*const ()) -> String,
    /// `Hud.setSubtitle` with a title of one space
    pub subtitle: fn(*mut (), &str),
}
static BRIDGE: OnceLock<Bridge> = OnceLock::new();
pub fn connect(bridge: Bridge) {
    let _ = BRIDGE.set(bridge);
}
thread_local! {
    static CLICKING: Cell<bool> = const { Cell::new(false) };
}
/// The bridge with the game, to change it
fn game<R>(f: impl FnOnce(&Bridge, *mut ()) -> R) -> Option<R> {
    let bridge = BRIDGE.get()?;
    mc::host_mut(|h| f(bridge, std::ptr::from_mut(h).cast()))
}
/// The bridge with the game, to read
fn look<R>(f: impl FnOnce(&Bridge, *const ()) -> R) -> Option<R> {
    let bridge = BRIDGE.get()?;
    mc::host(|h| f(bridge, std::ptr::from_ref(h).cast()))
}

pub fn click(slot: i32, button: i32, action: Action) -> bool {
    let was = CLICKING.replace(true);
    let done = game(|b, g| (b.click)(g, slot, button, action)).unwrap_or(false);
    CLICKING.set(was);
    done
}
/// The click the game is making is the mod's own
pub fn clicking() -> bool {
    CLICKING.get()
}
pub fn potion_effects(contents: &Tag) -> Vec<(String, i32, i32)> {
    BRIDGE.get().map(|b| (b.potion_effects)(contents)).unwrap_or_default()
}
/// `MobEffect.isBeneficial`: 1 good, 0 neutral, -1 harmful
pub fn effect_category(effect: &str) -> f64 {
    let kind = mc::host(|h| h.effect_key(effect).and_then(|k| k.category(h))).flatten();
    match kind {
        Some(EffectCategory::Harmful) => -1.0,
        Some(EffectCategory::Neutral) => 0.0,
        _ => 1.0,
    }
}
pub fn enchantment_order() -> Vec<String> {
    look(|b, g| (b.enchantment_order)(g)).unwrap_or_default()
}
pub fn parse_snbt(text: &str) -> Option<Tag> {
    BRIDGE.get().and_then(|b| (b.parse_snbt)(text))
}
pub fn typing() -> bool {
    game(|b, g| (b.typing)(g)).unwrap_or(false)
}
pub fn anvil_name(set: Option<&str>) -> Option<String> {
    game(|b, g| (b.anvil_name)(g, set)).flatten()
}
pub fn own_name() -> Option<String> {
    look(|b, g| (b.own_name)(g))
}
pub fn stonecutter(set: Option<i32>) -> i32 {
    game(|b, g| (b.stonecutter)(g, set)).unwrap_or(-1)
}
pub fn select_trade(index: i32) {
    game(|b, g| (b.select_trade)(g, index));
}
pub fn merchant_scroll() -> Option<i32> {
    look(|b, g| (b.merchant_scroll)(g)).flatten()
}
/// The trade under the mouse, counted from the list's start
pub fn hovered_trade() -> Option<i32> {
    Some(look(|b, g| (b.merchant_row)(g)).flatten()? + merchant_scroll()?)
}
/// The trade a row shows
pub fn merchant_scroll_of(row: usize) -> Option<usize> {
    Some(usize::try_from(merchant_scroll()?).ok()? + row)
}
pub fn anvil_cost() -> i32 {
    look(|b, g| (b.anvil_cost)(g)).unwrap_or(0)
}
/// A message in JSON
pub fn subtitle(json: &str) {
    game(|b, g| (b.subtitle)(g, json));
}
