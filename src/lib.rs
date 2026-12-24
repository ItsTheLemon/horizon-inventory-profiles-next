//! Inventory Profiles Next for Horizon: blackd's Inventory Profiles Next 2.3.8 with libIPN 6.9.0 for 26.3 (AGPL-3.0), translated.
//!
//! | Kotlin/Java | Rust |
//! | --- | --- |
//! | `GeneralInventoryActions`, `CleanCursor`, `MiscHandler` | `actions`, `scrolling` |
//! | `AdvancedContainer`, `AreaTypes`, `ContainerTypes`, `ContainerTracker` | `containers`, `diff` |
//! | `ContainerClicker` | `clicker` |
//! | `SortingMethod`, `ScoreBasedDualDiff`, `transfer`, `inventory/data` | `sorting`, `diff`, `item` |
//! | `parser/*`, `item/rule/*` | `indent`, `rules`, `rules_text`, `collate`, `loader` |
//! | `HintsManagerNG` | `hints`, `hints_text` |
//! | `LockSlotsHandler`, `LockedSlotKeeper` | `lock` |
//! | `AutoRefillHandler` | `autorefill` |
//! | `ProfilesConfig`, `ProfileSwitchHandler` | `profiles` |
//! | `VillagerTradeManager`, `VillagerDataManager` | `villagers` |
//! | `ContinuousCraftingHandler`, `StoneCutterCraftingHandler`, `AnvilHandler` | `crafting` |
//! | `SlotHighlightHandler`, `MouseTracer` | `overlay` |
//! | `gui/inject/*`, `GUIDEEditorScreen` | `gui`, `editor` |
//! | the debug and modpack buttons, `BlocksWithScreensUtils` | `developer` |
//! | `ConfigScreen`, libIPN's screens and widgets | `config_screen` |
//! | libIPN's config, `GlobalInputHandler` | `config`, `json`, `input` |
//! | mixins | hooks here, `src/game`, `src/mixin` |

mod actions;
mod autorefill;
mod canvas;
mod clicker;
mod collate;
#[rustfmt::skip]
mod collate_table;
mod components;
mod config;
mod config_screen;
mod containers;
mod crafting;
mod developer;
mod diff;
mod edit;
mod editor;
mod gui;
mod hints;
mod indent;
mod input;
mod item;
mod json;
mod loader;
mod lock;
mod log;
mod logger;
mod mc;
pub mod native;
mod overlay;
mod profiles;
mod rules;
mod scrolling;
mod sorting;
mod timers;
mod villagers;

use std::cell::{Cell, RefCell};

use mod_api::{
    self, ClientHost, ClientPacketEvent, ClientPickEvent, ClientPlayerLoggingInEvent, ClientTickPostEvent, DrawContext, EntityInteractEvent, Flow, GuiLayerPostEvent, Hooks, HostSide, InputKeyEvent, InteractionResult, KeyAction, KeyMappingPreEvent, Registrar, RegistrationContext, RenderFramePostEvent, ScreenClosingEvent, ScreenInitPostEvent, ScreenRenderBackgroundEvent, ScreenRenderForegroundEvent, ScreenRenderPostEvent, ScreenRenderPreEvent, ScreenView, SettingSpec, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent, ScreenKeyPressedPreEvent, ScreenCharTypedPreEvent,
};

use canvas::Canvas;
pub use logger::connect as connect_log;
use native::Action;

pub const MODID: &str = "inventoryprofilesnext";

thread_local! {
    static STARTED: Cell<bool> = const { Cell::new(false) };
    static SERIAL: Cell<u64> = const { Cell::new(0) };
    /// Keys and buttons the window's own events told of already
    static CLOSE: Cell<bool> = const { Cell::new(false) };
    static FROM_PAGE: Cell<bool> = const { Cell::new(false) };
    /// The next row of the trade list to be drawn
    static ROW: Cell<usize> = const { Cell::new(0) };
    /// The editor had the last key pressed
    static EDITING: Cell<bool> = const { Cell::new(false) };
    static HEARD: RefCell<Option<(i32, i32)>> = const { RefCell::new(None) };
}

#[derive(Default)]
pub struct Ipn;

fn view(screen: &ScreenView<'_>) -> mc::Screen {
    let old = mc::screen();
    let container = screen.id == "inventory" || screen.id == "creative";
    mc::Screen {
        id: screen.id.to_owned(),
        menu: screen.menu.map(str::to_owned),
        rect: screen.rect,
        mouse: screen.mouse,
        title: screen.title.cloned().filter(|_| container),
        serial: old.serial.or(Some(SERIAL.get())),
    }
}
/// The game shows no screen any more
fn sync_screen() {
    if !mc::screen().id.is_empty() && mc::host(|h| h.current_screen().is_none()).unwrap_or(true) {
        closed();
    }
}
fn closed() {
    if mc::screen().menu.as_deref().is_some_and(|m| m.trim_start_matches("minecraft:") == "merchant") {
        villagers::set_current(None);
        villagers::save_if_dirty();
    }
    editor::forget();
    mc::set_screen(mc::Screen::default());
}
/// A key or button for the hotkeys, then for the editor, which lets nothing through to the screen below it
fn on_key(key: i32, action: i32) -> bool {
    let open = editor::is_open();
    let taken = editor::over(|| input::on_key(key, action));
    if open && !taken {
        editor::key(key, action == input::PRESS);
    }
    EDITING.set(open && action == input::PRESS);
    taken || open
}

fn tick() {
    if !STARTED.replace(true) {
        config::load_file();
        hints::load(false);
    }
    sync_screen();
    if editor::is_open() {
        editor::tick();
    }
    editor::over(in_game_tick);
}
fn in_game_tick() {
    overlay::trace_tick();
    if !mc::in_game() {
        return;
    }
    lock::keeper_tick();
    profiles::tick();
    crafting::cutter_tick();
    crafting::anvil_tick();
    if config::ENABLE_INVENTORY_BUTTONS.bool() && config::SHOW_CONTINUOUS_CRAFTING_CHECKBOX.bool() {
        crafting::grid_tick();
    }
    if config::ENABLE_AUTO_REFILL.bool() {
        autorefill::tick();
    }
    overlay::tick();
    lock::share();
}
/// `onJoinWorld`
fn join() {
    loader::load();
    input::forget_all();
    if config::ENABLE_LOCK_SLOTS.bool() && !config::LOCKED_SLOTS_ALLOW_PICKUP_INTO_EMPTY.bool() {
        lock::on_join();
    }
    if config::ENABLE_AUTO_REFILL.bool() {
        autorefill::init();
    }
}

/// A key or button of the window, before the game has it: true when the game is not to have it
pub fn window_key(host: &mut dyn ClientHost, name: &str, pressed: bool) -> bool {
    let key = input::named(name);
    HEARD.set(Some((key, i32::from(pressed))));
    mc::scope(host, || on_key(key, i32::from(pressed)))
}
pub fn window_button(host: &mut dyn ClientHost, glfw: i32, pressed: bool, cursor: [f32; 2]) -> bool {
    mc::scope(host, || {
        mc::set_mouse(cursor);
        let (button, open) = (input::mouse_code(glfw), editor::is_open());
        let taken = on_key(button, i32::from(pressed));
        if open && pressed {
            editor::click(button);
        }
        taken || (pressed && gui::click(button))
    })
}
/// The wheel presses and lets go: what the letting go gives counts
pub fn window_wheel(host: &mut dyn ClientHost, [x, y]: [f64; 2], cursor: [f32; 2]) -> bool {
    mc::scope(host, || {
        mc::set_mouse(cursor);
        let turned = [
            (x != 0.0).then_some(if x > 0.0 { input::SCROLL_LEFT } else { input::SCROLL_RIGHT }),
            (y != 0.0).then_some(if y > 0.0 { input::SCROLL_UP } else { input::SCROLL_DOWN }),
        ];
        for button in turned.into_iter().flatten() {
            if !editor::is_open() {
                input::on_key(button, input::PRESS);
                gui::click(button);
            } else {
                on_key(button, input::PRESS);
            }
        }
        turned.into_iter().flatten().fold(false, |_, button| on_key(button, input::RELEASE))
    })
}

/// `slotClicked`: false when the click is not to be made. Slots are the menu's own numbers.
pub fn slot_clicked(host: &mut dyn ClientHost, slot: Option<i32>, button: i32, action: Action) -> bool {
    mc::scope(host, || lock::click_allowed(slot, button, action == Action::Swap))
}
pub fn slot_clicked_done() {
    lock::set_last_click(None);
}
/// `handleContainerInput` of a click that is not the mod's own
pub fn before_click(host: &mut dyn ClientHost, slot: i32, action: Action) -> bool {
    mc::scope(host, || {
        if slot == 2 && anvil_result() && crafting::before_anvil_take() {
            return false;
        }
        clicker::before_click(slot, action)
    })
}
pub fn after_click(host: &mut dyn ClientHost, slot: i32) {
    mc::scope(host, || {
        clicker::after_click(slot);
        if slot == 2 && mc::container().is_some_and(|m| m.kind == "anvil") {
            if anvil_result() { crafting::forget_anvil_take() } else { crafting::after_anvil_take() }
        }
    });
}
fn anvil_result() -> bool {
    mc::container().is_some_and(|m| m.kind == "anvil" && m.slots.get(2).is_some_and(|s| !s.item().is_empty()))
}
/// `MixinGuiCloseC2SPacket`: before the server hears of it
pub fn container_closes(host: &mut dyn ClientHost) {
    if config::PREVENT_CLOSE_GUI_DROP_ITEM.bool() {
        mc::scope(host, actions::on_close_container);
    }
}
/// `handleKeybinds`: the drop key does nothing for a locked slot
pub fn drop_allowed(host: &mut dyn ClientHost) -> bool {
    !config::LOCKED_SLOTS_DISABLE_THROW_FOR_NON_STACKABLE.bool() || mc::scope(host, || lock::drop_allowed(mc::selected_slot()))
}
pub use lock::{click_running, is_self};
/// The empty slot a stack picked up in one's own world goes to; `None`: the game's own choice
pub fn free_slot(empty: &dyn Fn(usize) -> bool, added: Option<&str>) -> Option<i32> {
    lock::free_slot(empty, added)
}
/// The marked trades, over the buttons of the list and under their items
pub fn trade(host: &dyn ClientHost, x: f32, y: f32) -> impl FnOnce(&mut dyn DrawContext) + use<> {
    let row = ROW.replace(ROW.get() + 1);
    let mut c = Canvas::default();
    mc::scope_read(host, || {
        if let Some(first) = native::merchant_scroll_of(row) {
            // `sellItem1X`, and the row's top less one
            villagers::draw_offer(&mut c, first, x as i32 + 5, y as i32 + 20 * row as i32 - 1);
        }
    });
    move |draw| c.play(draw)
}

/// The Config button on the Mods page opened the screen: closing it goes back there
pub fn opened_from_mods_page() {
    FROM_PAGE.set(true);
}
pub fn take_opened_from_mods_page() -> bool {
    FROM_PAGE.take()
}
/// An input of the config screen, which the game never acts on
fn ours(host: &dyn ClientHost, screen: &ScreenView<'_>, f: impl FnOnce()) -> Flow {
    if editor::is_open() || EDITING.take() {
        return Flow::Cancel;
    }
    if host.mod_screen() != Some(MODID) {
        return Flow::Continue;
    }
    mc::scope_read(host, || {
        mc::set_mouse(screen.mouse);
        f();
    });
    Flow::Cancel
}
/// Opens what a button or a key asked for; closes the config screen
fn screens(host: &mut dyn ClientHost) {
    if CLOSE.take() {
        host.mod_screen_close(MODID);
    }
    if mc::scope(host, gui::take_request) == Some(gui::Request::Config) {
        // `closeScreenGracefully`
        if mc::screen().is_container() {
            host.close_screen();
        }
        host.mod_screen_open(MODID);
    }
}
#[mod_api::horizon_mod]
impl Hooks for Ipn {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        logger::install();
        // The one setting that gives the Mods page entry its Config button, which opens the screen.
        let spec = SettingSpec::toggle("config_screen", "inventoryprofiles.gui.config.title", true);
        if let Err(e) = r.register_setting(spec) {
            log::error(format_args!("config button refused: {e}"));
        }
    }

    // ---- time ----

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        mc::scope(host, tick);
    }
    fn render_frame_post(&self, host: &mut dyn ClientHost, _: &mut RenderFramePostEvent) {
        mc::scope(host, timers::frame);
        screens(host);
    }
    fn client_player_logging_in(&self, host: &mut dyn ClientHost, _: &mut ClientPlayerLoggingInEvent) {
        mc::scope(host, join);
    }

    // ---- input the window did not tell of ----

    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        let pressed = match event.action {
            KeyAction::Press => true,
            KeyAction::Release => false,
            _ => return,
        };
        let key = input::named(event.key);
        if HEARD.take() != Some((key, i32::from(pressed))) {
            mc::scope(host, || on_key(key, i32::from(pressed)));
        }
    }
    fn key_mapping_pre(&self, host: &mut dyn ClientHost, event: &mut KeyMappingPreEvent<'_>) -> Flow {
        if event.pressed && event.mapping == "key.swapOffhand" && config::LOCKED_SLOTS_EMPTY_HOTBAR_AS_SEMI_LOCKED.bool() {
            mc::scope(host, || {
                lock::set_picking(true);
                lock::ignore_hand_swap();
                lock::set_picking(false);
            });
        }
        Flow::Continue
    }

    /// `handlePickItemFromBlock`, `handlePickItemFromEntity`
    fn client_pick(&self, host: &mut dyn ClientHost, _: &mut ClientPickEvent<'_>) -> Flow {
        mc::scope(host, || {
            lock::set_picking(true);
            lock::ignore_picked_slot();
            lock::set_picking(false);
        });
        Flow::Continue
    }

    // ---- screens ----

    fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        mc::scope_read(host, || {
            // a new one each time it opens, not when the window changes its size
            let new = event.screen.id != mc::screen().id || event.screen.menu != mc::screen().menu.as_deref();
            if new {
                SERIAL.set(SERIAL.get() + 1);
                mc::set_screen(mc::Screen::default());
            }
            mc::set_screen(view(event.screen));
            if new && mc::host(|h| h.mod_screen() == Some(MODID)).unwrap_or(false) {
                gui::set_open(Some(gui::Request::Config));
                config_screen::opened();
            }
            if new && mc::screen().is_container() {
                gui::on_screen_open();
            }
        });
    }
    fn screen_closing(&self, host: &dyn ClientHost, _: &mut ScreenClosingEvent<'_>) {
        mc::scope_read(host, || {
            if gui::config_screen_open() {
                gui::set_open(None);
                config_screen::closed();
            }
            closed();
        });
    }
    fn screen_render_pre(&self, host: &dyn ClientHost, event: &mut ScreenRenderPreEvent<'_>) -> Flow {
        ROW.set(0);
        mc::scope_read(host, || {
            mc::set_gui_size(event.draw.size());
            mc::set_screen(view(event.screen));
        });
        if editor::is_open() {
            let [w, h] = event.draw.size();
            event.draw.draw_menu_background([0.0, 0.0, w, h], true);
        }
        Flow::Continue
    }
    fn screen_render_background(&self, host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
        mc::scope_read(host, || {
            if mc::screen().is_container() && !editor::is_open() {
                overlay::background().play(event.draw);
            }
        });
    }
    fn screen_render_foreground(&self, host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
        mc::scope_read(host, || {
            if mc::screen().is_container() {
                let mut c = if editor::is_open() { Canvas::default() } else { overlay::foreground() };
                gui::draw(&mut c);
                c.play(event.draw);
            }
        });
    }
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() == Some(MODID) {
            let [w, h] = event.draw.size();
            event.draw.blur_behind();
            event.draw.draw_menu_background([0.0, 0.0, w, h], host.local_player().is_some());
            mc::scope_read(host, || config_screen::draw().play(event.draw));
            return;
        }
        mc::scope_read(host, || {
            if !mc::screen().is_container() {
                return;
            }
            let mut c = Canvas::default();
            if editor::is_open() {
                editor::draw(&mut c);
                c.play(event.draw);
                return;
            }
            overlay::clicked(&mut c);
            gui::draw_tooltip(&mut c);
            c.play(event.draw);
        });
    }
    fn gui_layer_post(&self, host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        if event.layer.trim_start_matches("minecraft:") != "hotbar" {
            return;
        }
        mc::scope_read(host, || {
            let [w, h] = event.draw.size();
            let (x, y) = (w as i32 / 2 - 90 + 2, h as i32 - 16 - 3);
            let mut c = Canvas::default();
            lock::hotbar(&mut c, x, y);
            autorefill::hotbar(&mut c, x, y);
            c.play(event.draw);
        });
    }

    // ---- the config screen ----

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, e: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        ours(host, e.screen, || config_screen::mouse_pressed(e.button))
    }
    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, e: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        ours(host, e.screen, config_screen::mouse_released)
    }
    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, e: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        ours(host, e.screen, config_screen::mouse_dragged)
    }
    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, e: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        ours(host, e.screen, || config_screen::scrolled(f64::from(e.scroll[1])))
    }
    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, e: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        ours(host, e.screen, || CLOSE.set(CLOSE.get() | config_screen::key_pressed(e.key, e.modifiers)))
    }
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, e: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        ours(host, e.screen, || config_screen::char_typed(e.c))
    }

    // ---- the server and the world ----

    fn client_packet(&self, host: &mut dyn ClientHost, event: &mut ClientPacketEvent<'_>) {
        match event.packet.id.path() {
            "container_set_content" => mc::scope(host, crafting::on_inventory_packet),
            _ => {}
        }
    }
    fn entity_interact(&self, host: HostSide<'_>, event: &mut EntityInteractEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Client(host) = host else { return None };
        mc::scope(host, || {
            let found = mc::host(|h| {
                let entity = h.entity(event.entity as u32)?;
                let profession = h.client_merchant(entity).and_then(|m| m.profession(h));
                Some((entity.known_uuid(h)?, profession))
            });
            let Some((uuid, profession)) = found.flatten() else { return };
            let kind = event.kind.trim_start_matches("minecraft:");
            let hex = format!("{uuid:032x}");
            villagers::set_current(Some(villagers::Villager {
                uuid: [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-"),
                profession: profession.filter(|_| kind == "villager").map(|p| p.trim_start_matches("minecraft:").to_owned()),
                wandering: kind == "wandering_trader",
            }));
        });
        None
    }
}
