//! `Vanilla`, `VanillaUtil` and the accessors on Minecraft's classes: the host of the running hook, the open
//! menu with its slots, the chat.

use std::cell::{Cell, RefCell};

use mod_api::{ClientHost, Identifier, ItemStack as HostStack, MenuRef, MenuSlotKind, PlayerRef, SoundPlay, Text};

use crate::item::{ItemStack, ItemType};

type HostPtr = *const (dyn ClientHost + 'static);
#[derive(Clone, Copy)]
struct Current {
    ptr: HostPtr,
    /// `Some`: the hook may change things
    write: Option<*mut (dyn ClientHost + 'static)>,
}
thread_local! {
    static HOST: Cell<Option<Current>> = const { Cell::new(None) };
    static GUI: Cell<[f32; 2]> = const { Cell::new([0.0; 2]) };
}
struct Restore(Option<Current>);
impl Drop for Restore {
    fn drop(&mut self) {
        HOST.set(self.0);
    }
}
/// Runs `f` with `host` as `Minecraft.getInstance()`, for the length of one hook call.
pub fn scope<R>(host: &mut dyn ClientHost, f: impl FnOnce() -> R) -> R {
    let ptr: *mut (dyn ClientHost + '_) = host;
    // SAFETY: only the lifetime changes; `Restore` takes the pointer back before `host` ends.
    let ptr: *mut (dyn ClientHost + 'static) = unsafe { std::mem::transmute(ptr) };
    let _restore = Restore(HOST.replace(Some(Current { ptr: ptr.cast_const(), write: Some(ptr) })));
    f()
}
/// The same for a hook that only reads, such as a screen being drawn.
pub fn scope_read<R>(host: &dyn ClientHost, f: impl FnOnce() -> R) -> R {
    let ptr: *const (dyn ClientHost + '_) = host;
    // SAFETY: as in `scope`.
    let ptr: HostPtr = unsafe { std::mem::transmute(ptr) };
    let _restore = Restore(HOST.replace(Some(Current { ptr, write: None })));
    f()
}
/// The current host, `None` outside a hook. No borrow is kept past `f`.
pub fn host<R>(f: impl FnOnce(&dyn ClientHost) -> R) -> Option<R> {
    // SAFETY: set only while the borrow in `scope` is alive, on this thread; calls are not nested.
    HOST.get().map(|c| f(unsafe { &*c.ptr }))
}
/// The current host to change things with; `None` too in a hook that only reads.
pub fn host_mut<R>(f: impl FnOnce(&mut dyn ClientHost) -> R) -> Option<R> {
    // SAFETY: as in `host`, from the `&mut` given to `scope`.
    HOST.get().and_then(|c| c.write).map(|p| f(unsafe { &mut *p }))
}

/// A slot of a menu.
#[derive(Clone)]
pub struct Slot {
    /// `Slot.index`, the number clicks use
    pub id: usize,
    pub kind: MenuSlotKind,
    /// From the panel's corner
    pub x: i32,
    pub y: i32,
    pub hidden: bool,
    pub stack: Option<HostStack>,
}
impl Slot {
    /// `slot.container is Inventory` with `invSlot`
    pub fn player_slot(&self) -> Option<usize> {
        if let MenuSlotKind::Player(i) = self.kind { Some(i as usize) } else { None }
    }
    pub fn item(&self) -> ItemStack {
        ItemStack::from_host(self.stack.as_ref())
    }
}

/// `AbstractContainerMenu`
#[derive(Clone)]
pub struct Menu {
    pub handle: MenuRef,
    /// The menu type without namespace, `inventory` for the player's own
    pub kind: String,
    pub creative: bool,
    pub slots: Vec<Slot>,
}

pub fn player() -> Option<PlayerRef> {
    host(|h| h.local_player()).flatten()
}
/// `VanillaUtil.inGame()`
pub fn in_game() -> bool {
    player().is_some()
}
/// `Vanilla.playerInventory().selected`
pub fn selected_slot() -> usize {
    host(|h| h.local_player().and_then(|p| p.selected_slot(h))).flatten().unwrap_or(0)
}

thread_local! {
    /// The panel of the open screen, as the last screen hook said.
    static SCREEN: RefCell<Screen> = const { RefCell::new(Screen { id: String::new(), menu: None, rect: [0.0; 4], mouse: [0.0; 2], title: None, serial: None }) };
}
/// `Vanilla.screen()`: empty `id` while playing.
#[derive(Clone, Default)]
pub struct Screen {
    pub id: String,
    pub menu: Option<String>,
    pub rect: [f32; 4],
    pub mouse: [f32; 2],
    pub title: Option<Text>,
    /// Another number each time a screen opens, `None` while playing
    pub serial: Option<u64>,
}
impl Screen {
    pub fn is_container(&self) -> bool {
        self.id == "inventory" || self.id == "creative"
    }
}
pub fn screen() -> Screen {
    SCREEN.with_borrow(Clone::clone)
}
pub fn set_screen(screen: Screen) {
    SCREEN.set(screen);
}

/// `Vanilla.container()`: the player's menu while the creative screen is open.
pub fn container() -> Option<Menu> {
    let screen = screen();
    host(|h| {
        let player = h.local_player()?;
        let handle = h.screen_menu().or_else(|| player.container_menu(h))?;
        let kind = handle.kind(h)??;
        Some((handle, kind))
    })
    .flatten()
    .map_or_else(|| player_menu(&screen), |(handle, kind)| read(handle, kind, &screen))
}
/// `InventoryMenu`'s slots
fn inventory_kind(i: usize) -> MenuSlotKind {
    match i {
        0 => MenuSlotKind::Result,
        1..=4 => MenuSlotKind::CraftingGrid,
        5..=8 => MenuSlotKind::Player(44 - i as u32),
        36..=44 => MenuSlotKind::Player(i as u32 - 36),
        45 => MenuSlotKind::Player(40),
        _ => MenuSlotKind::Player(i as u32),
    }
}
/// The inventory menu has no type.
fn player_menu(screen: &Screen) -> Option<Menu> {
    let handle = host(|h| h.screen_menu().or_else(|| h.local_player().and_then(|p| p.container_menu(h)))).flatten()?;
    read(handle, "inventory".to_owned(), screen)
}
fn read(handle: MenuRef, kind: String, screen: &Screen) -> Option<Menu> {
    let creative = screen.id == "creative";
    let slots = host(|h| {
        let count = handle.slot_count(h)?;
        // the game knows the roles only while a screen shows the menu
        let mut kinds = handle.slot_kinds(h).unwrap_or_else(|| if kind == "inventory" { (0..46).map(inventory_kind).collect() } else { Vec::new() });
        // nor does it tell them for workstations: `addStandardInventorySlots` puts the player's 36 last
        if count > 36 && !kinds.iter().any(|k| matches!(k, MenuSlotKind::Player(_))) {
            kinds.resize(count, MenuSlotKind::Other);
            for (i, kind) in kinds[count - 36..].iter_mut().enumerate() {
                *kind = MenuSlotKind::Player((i as u32 + 9) % 36);
            }
        }
        let boxes = handle.slot_boxes(h);
        let slot = |i: usize| {
            let at = boxes.as_ref().map(|b| b.get(i).copied().flatten());
            let place = |axis: usize| at.flatten().map_or(0, |b| (b[axis] - screen.rect[axis]).round() as i32);
            Slot {
                id: i,
                kind: kinds.get(i).copied().unwrap_or_default(),
                x: place(0),
                y: place(1),
                hidden: at.is_some_and(|b| b.is_none()),
                stack: handle.slot(h, i).flatten(),
            }
        };
        Some((0..count).map(slot).collect::<Vec<_>>())
    })
    .flatten()?;
    let kind = kind.strip_prefix("minecraft:").map_or(kind.clone(), str::to_owned);
    Some(Menu { handle, kind, creative, slots })
}

/// `vFocusedSlot()`
pub fn focused_slot() -> Option<Slot> {
    let menu = container()?;
    let index = host(|h| menu.handle.hovered_slot(h)).flatten()?;
    menu.slots.get(index).cloned()
}
/// `vCursorStack()`
pub fn cursor_stack() -> ItemStack {
    let stack = host(|h| {
        let menu = h.screen_menu().or_else(|| h.local_player().and_then(|p| p.container_menu(h)))?;
        menu.carried(h)?
    });
    ItemStack::from_host(stack.flatten().as_ref())
}

/// `TellPlayer.chat`
pub fn chat(line: &str) {
    chat_text(Text::literal(line));
}
pub fn chat_text(text: Text) {
    host_mut(|h| h.chat_line(text).ok());
}

/// `I18n.translate`
pub fn translate(key: &str) -> String {
    host(|h| h.translate(key)).flatten().unwrap_or_else(|| key.to_owned())
}
/// `I18n.translate(key, args)`, `%s` and `%1$s` filled in
pub fn translate_with(key: &str, args: &[&str]) -> String {
    let format = translate(key);
    let (mut out, mut rest, mut next) = (String::new(), format.as_str(), 0);
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if tail.starts_with('%') {
            out.push('%');
            rest = &tail[1..];
        } else if tail.starts_with('s') || tail.starts_with('d') {
            out.push_str(args.get(next).unwrap_or(&""));
            next += 1;
            rest = &tail[1..];
        } else if digits > 0 && tail[digits..].starts_with("$s") {
            let i: usize = tail[..digits].parse().unwrap_or(1);
            out.push_str(args.get(i.wrapping_sub(1)).unwrap_or(&""));
            rest = &tail[digits + 2..];
        } else {
            out.push('%');
            rest = tail;
        }
    }
    out + rest
}

/// `Slot.mayPlace`
pub fn can_insert(menu: &Menu, slot: usize, item: &ItemType) -> bool {
    let Some(stack) = item.host_stack() else {
        // an empty stack: every plain slot takes it
        return !matches!(menu.slots[slot].kind, MenuSlotKind::Result);
    };
    host(|h| menu.handle.slot_holds(h, slot, stack)).flatten().is_none_or(|n| n > 0)
}

/// The hints of the open screen, and of its menu
pub fn screen_hint() -> crate::hints::Hint {
    crate::hints::get(&screen_class())
}
pub fn screen_class() -> String {
    let screen = screen();
    let kind = container().map_or_else(|| "inventory".to_owned(), |m| m.kind);
    crate::hints::screen_class(&kind, screen.id == "creative")
}
pub fn menu_hint() -> crate::hints::Hint {
    container().map(|m| crate::hints::get(&crate::hints::menu_class(&m.kind, m.creative))).unwrap_or_default()
}
pub fn set_clipboard(text: &str) {
    host(|h| h.set_clipboard_text(text));
}

// ---- the player's inventory ----

/// `Inventory.getItem`
/// The player's own copy: the 36 slots, 36 to 39 the armour from the feet up, 40 the off hand
pub fn inventory_stack(i: usize) -> ItemStack {
    use mod_api::EquipmentSlot::{Chest, Feet, Head, Legs, OffHand};
    let stack = host(|h| match i {
        0..36 => h.local_inventory()?.get(i).cloned().flatten(),
        36..41 => h.living(h.local_player()?.entity())?.equipment(h, [Feet, Legs, Chest, Head, OffHand][i - 36]),
        _ => None,
    });
    ItemStack::from_host(stack.flatten().as_ref())
}
pub fn select_slot(i: usize) {
    host_mut(|h| h.select_hotbar_slot(i as u8).ok());
}
pub fn in_tag(item: &ItemType, tag: &str) -> bool {
    let (Some(item), Ok(id)) = (item.item(), Identifier::parse(tag)) else { return false };
    host(|h| h.tags().is_in_tag(item, h.tags().key(&id)?)).flatten().unwrap_or(false)
}
pub fn item_exists(id: &str) -> bool {
    Identifier::parse(id).ok().and_then(|id| host(|h| h.item_key(&id).is_some())).unwrap_or(false)
}
/// `Minecraft.isLocalServer`
pub fn own_world() -> bool {
    host(|h| h.client_session().client_server()).flatten().is_some_and(|s| s.integrated_local)
}
pub fn drop_key_down() -> bool {
    host(|h| h.mapping_physical_down("key.drop").ok().flatten()).flatten().unwrap_or(false)
}
/// The creative screen shows the player's own slots
pub fn creative_inventory_tab() -> bool {
    container().is_some_and(|m| m.creative && m.slots.get(5).is_some_and(|s| !s.hidden))
}
pub fn anvil_cost() -> i32 {
    crate::native::anvil_cost()
}
/// `scrollOff` of the trade list
pub fn merchant_scroll() -> i32 {
    crate::native::merchant_scroll().unwrap_or(0)
}

// ---- the screen ----

pub fn mouse() -> (i32, i32) {
    let [x, y] = screen().mouse;
    (x as i32, y as i32)
}
pub fn set_mouse(at: [f32; 2]) {
    SCREEN.with_borrow_mut(|s| s.mouse = at);
}
pub fn set_gui_size(size: [f32; 2]) {
    GUI.set(size);
}
pub fn gui_size() -> (i32, i32) {
    let [w, h] = GUI.get();
    (w as i32, h as i32)
}
/// Lines no wider than `width`
pub fn wrap(text: &str, width: i32) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let mut now = String::new();
        for word in line.split(' ') {
            let longer = if now.is_empty() { word.to_owned() } else { format!("{now} {word}") };
            if !now.is_empty() && text_width(&longer) > width {
                out.push(std::mem::replace(&mut now, word.to_owned()));
            } else {
                now = longer;
            }
        }
        out.push(now);
    }
    out.join("\n")
}
pub fn millis() -> u64 {
    host(|h| h.millis() as u64).unwrap_or(0)
}
pub fn text_width(text: &str) -> i32 {
    host(|h| h.text_width(&Text::literal(text)).ok()).flatten().unwrap_or(0)
}

// ---- messages and sounds ----

pub fn action_bar(text: Text) {
    host_mut(|h| h.show_action_bar(text).ok());
}
/// `TellPlayer.showSubTitle`, `showHotbarMessage` or `chat` of a message in JSON
pub fn show_json(json: &str, place: &str) {
    let Some(text) = host(|h| h.text_from_json(json).ok().flatten()).flatten() else {
        crate::log::error(format_args!("Bad message: {json}"));
        return;
    };
    match place {
        "SUBTITLE" => crate::native::subtitle(json),
        "HOTBAR" => action_bar(text),
        _ => chat_text(text),
    }
}
fn sound(id: &str, volume: f32, pitch: f32, after: u32) {
    let mut play = SoundPlay::ui(id);
    (play.volume, play.pitch) = (volume, pitch);
    host(|h| h.play_local_sound(&play, after));
}
pub fn ping(pitch: f32, after: u32) {
    sound("inventoryprofilesnext:tool_refill_step_ping", 0.75, pitch, after);
}
pub fn click_sound() {
    sound("minecraft:ui.button.click", 0.25, 1.0, 0);
}
