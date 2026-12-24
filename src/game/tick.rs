// Inventory Profiles Next inside the game: the functions the mod asks for (`native::Bridge`), and what the mixins call.

use super::*;
use horizon_client::menu::Input;
use mod_ipn::native::{Action, Bridge};

fn write_log(level: u8, line: &str) {
    match level {
        1 => log::error!("{line}"),
        2 => log::warn!("{line}"),
        _ => log::info!("{line}"),
    }
}
/// The host of the running hook, which is the game.
fn game<'a>(ptr: *mut ()) -> &'a mut Game<'a> {
    // SAFETY: `mc::host_mut` gives the `&mut dyn ClientHost` of the running hook, whose data is this `Game`.
    unsafe { &mut *ptr.cast::<Game<'a>>() }
}
fn look<'a>(ptr: *const ()) -> &'a Game<'a> {
    // SAFETY: as in `game`, from `mc::host`.
    unsafe { &*ptr.cast::<Game<'a>>() }
}
fn input(action: Action) -> Input {
    match action {
        Action::Pickup => Input::Pickup,
        Action::QuickMove => Input::QuickMove,
        Action::Swap => Input::Swap,
        Action::Throw => Input::Throw,
        Action::Other => Input::PickupAll,
    }
}
fn action(input: Input) -> Action {
    match input {
        Input::Pickup => Action::Pickup,
        Input::QuickMove => Action::QuickMove,
        Input::Swap => Action::Swap,
        Input::Throw => Action::Throw,
        _ => Action::Other,
    }
}
fn click(ptr: *mut (), slot: i32, button: i32, action: Action) -> bool {
    let game = game(ptr);
    let (_, menu) = game.remote_menu();
    let slot = if slot == -999 {
        None
    } else {
        match Game::inventory_screen_slot(&menu, slot) {
            None => return false,
            some => some,
        }
    };
    if game.screen == Screen::Creative || game.remote.is_none() {
        game.click_open_inventory(slot, button, input(action))
    } else {
        game.remote_menu_ops(&[(slot, button, input(action))])
    }
}
/// The open menu's own number of the game's slot
fn menu_slot(game: &Game<'_>, slot: Option<usize>) -> Option<i32> {
    let Some(slot) = slot else { return Some(-999) };
    let (_, menu) = game.remote_menu();
    (0..200).find(|i| Game::inventory_screen_slot(&menu, *i) == Some(slot))
}
fn anvil_name(ptr: *mut (), set: Option<&str>) -> Option<String> {
    let game = game(ptr);
    let s = game.station.as_mut().filter(|s| s.kind == crate::game::stations::Kind::Anvil)?;
    if let Some(name) = set {
        s.rename.set_value(name);
        s.name = name.to_owned();
        game.remote_anvil_rename();
    }
    game.station.as_ref().map(|s| s.name.clone())
}
fn stonecutter(ptr: *mut (), set: Option<i32>) -> i32 {
    let game = game(ptr);
    if let Some(index) = set {
        let mut taken = false;
        let flag = &mut taken;
        game.menu_session(|menu, env, _| {
            *flag = menu.button(env, index);
            Some(*flag)
        });
        game.remote_station_button(index);
    }
    game.station.as_ref().and_then(|s| s.selected).map_or(-1, |i| i as i32)
}
fn select_trade(ptr: *mut (), index: i32) {
    let game = game(ptr);
    let Ok(at) = usize::try_from(index) else { return };
    game.menu_session(|menu, env, _| {
        menu.merchant_select(env, at);
        Some(true)
    });
    if game.remote.is_some() {
        game.send(horizon_protocol::packets::play::Serverbound::SelectTrade(horizon_protocol::packets::play::SelectTrade { item: index }));
    }
}
fn merchant_scroll(ptr: *const ()) -> Option<i32> {
    look(ptr).station.as_ref()?.merchant.as_ref().map(|m| m.scroll as i32)
}
fn merchant_row(ptr: *const ()) -> Option<i32> {
    let game = look(ptr);
    let renderer = game.renderer.as_ref()?;
    let batch = HudBatch::new([renderer.config.width, renderer.config.height], game.settings.gui_scale_inputs());
    let (ox, oy) = game.inventory_origin(&batch);
    let (x, y) = game.cursor.pixel();
    let at = |[l, t, w, h]: [f32; 4]| (l..l + w).contains(&(x - ox)) && (t..t + h).contains(&(y - oy));
    game.merchant_targets().into_iter().position(at).map(|i| i as i32)
}
fn potion_effects(contents: &horizon_core::nbt::Tag) -> Vec<(String, i32, i32)> {
    use horizon_client_core::nbt_value::{number, text};
    let of_potion = text(Some(contents)).or_else(|| text(contents.get("potion"))).and_then(|id| horizon_client::brewing::potion(&id));
    let own = of_potion.map_or(&[][..], |p| p.effects).iter().map(|(id, duration, amplifier)| ((*id).to_owned(), *amplifier, *duration));
    let custom = match contents.get("custom_effects") {
        Some(horizon_core::nbt::Tag::List(list)) => list.to_vec(),
        _ => Vec::new(),
    };
    let int = |e: &horizon_core::nbt::Tag, key: &str| number(e.get(key)).unwrap_or(0) as i32;
    let custom = custom.iter().filter_map(|e| Some((text(e.get("id"))?, int(e, "amplifier") & 255, int(e, "duration"))));
    let full = |id: String| if id.contains(':') { id } else { format!("minecraft:{id}") };
    own.chain(custom).map(|(id, amplifier, duration)| (full(id), amplifier, duration)).collect()
}
fn connect() {
    mod_ipn::connect_log(write_log);
    mod_ipn::native::connect(Bridge {
        click,
        potion_effects,
        enchantment_order: |g| look(g).items().enchantments.tag("minecraft:tooltip_order").iter().map(|e| e.to_string()).collect(),
        parse_snbt: |text| horizon_core::nbt::parse_snbt(text).ok().map(|(tag, _)| tag),
        typing: |g| game(g).focused_text_edit(None).is_some(),
        anvil_name,
        stonecutter,
        select_trade,
        merchant_scroll,
        merchant_row,
        anvil_cost: |g| look(g).station.as_ref().filter(|s| s.kind == crate::game::stations::Kind::Anvil).map_or(0, |s| s.anvil.cost as i32),
        own_name: |g| look(g).own_profile_name(),
        subtitle: |g, json| {
            let game = game(g);
            let value = serde_json::from_str::<serde_json::Value>(json).ok();
            let text = value.and_then(|v| crate::game::native_text_grammar::build(&v, &game.ui.registries, false));
            if let Some(text) = text {
                game.titles.reset_times();
                game.titles.set_subtitle(horizon_client::text::Text::from(text));
                game.titles.set_title(horizon_client::text::Text::literal(" "));
            }
        },
    });
}
pub(in crate::game) fn tick() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(connect);
}

/// `KeyboardHandler.keyPress`, `MouseHandler.onButton`, `onScroll` HEAD: true when the game is not to have it
pub(in crate::game) fn window(game: &mut Game<'_>, event: &winit::event::WindowEvent) -> bool {
    use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
    let (x, y) = game.cursor.input();
    match event {
        WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if !event.repeat => {
            let winit::keyboard::PhysicalKey::Code(code) = event.physical_key else { return false };
            let Some(name) = horizon_client::keybinds::key_name(code) else { return false };
            let pressed = event.state == ElementState::Pressed;
            // the game is told of every key let go
            game.with_user_input(true, |game| mod_ipn::window_key(game, name, pressed)) && pressed
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let glfw = match button {
                MouseButton::Left => 0,
                MouseButton::Right => 1,
                MouseButton::Middle => 2,
                MouseButton::Back => 3,
                MouseButton::Forward => 4,
                MouseButton::Other(n) => i32::from(*n),
            };
            let pressed = *state == ElementState::Pressed;
            game.with_user_input(true, |game| mod_ipn::window_button(game, glfw, pressed, [x, y])) && pressed
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let turn = match delta {
                MouseScrollDelta::LineDelta(x, y) => [f64::from(*x), f64::from(*y)],
                MouseScrollDelta::PixelDelta(p) => [p.x, p.y],
            };
            game.with_user_input(true, |game| mod_ipn::window_wheel(game, turn, [x, y]))
        }
        _ => false,
    }
}

type Op = (Option<usize>, i32, Input);
/// `slotClicked` HEAD: true when the click is not to be made
pub(in crate::game) fn slot_clicked(game: &mut Game<'_>, slot: Option<usize>, button: i32, input: Input) -> bool {
    if mod_ipn::native::clicking() {
        return false;
    }
    let Some(slot) = menu_slot(game, slot) else { return false };
    !mod_ipn::slot_clicked(game, Some(slot), button, action(input))
}
fn before(game: &mut Game<'_>, (slot, _, input): Op) -> bool {
    menu_slot(game, slot).is_none_or(|slot| mod_ipn::before_click(game, slot, action(input)))
}
/// `handleContainerInput` HEAD on a server: true when the click is not to be made
pub(in crate::game) fn before_click(game: &mut Game<'_>, ops: &[Op]) -> bool {
    if mod_ipn::native::clicking() {
        return false;
    }
    // a plain click of the mouse comes here without `click_open_inventory`
    if let [(slot, button, input)] = ops
        && *input != Input::QuickCraft
        && !mod_ipn::click_running()
        && slot_clicked(game, *slot, *button, *input)
    {
        mod_ipn::slot_clicked_done();
        return true;
    }
    let stopped = !ops.iter().all(|op| before(game, *op));
    if stopped {
        mod_ipn::slot_clicked_done();
    }
    stopped
}
/// `handleContainerInput` TAIL
pub(in crate::game) fn after_click(game: &mut Game<'_>, ops: &[Op]) {
    if mod_ipn::native::clicking() {
        return;
    }
    for (slot, ..) in ops {
        if let Some(slot) = menu_slot(game, *slot) {
            mod_ipn::after_click(game, slot);
        }
    }
    mod_ipn::slot_clicked_done();
}
std::thread_local! {
    static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Clicks on the menu, made here with what comes before and after them; `None`: they go on as they are
pub(in crate::game) fn menu_ops(game: &mut Game<'_>, ops: &[Op]) -> Option<bool> {
    if INSIDE.get() || mod_ipn::native::clicking() {
        return None;
    }
    // a drag is one `slotClicked` for each of its slots, a click had its own already
    let mut ops = ops.to_vec();
    ops.retain(|(slot, button, input)| *input != Input::QuickCraft || !slot_clicked(game, *slot, *button, *input));
    let sent = game.remote.is_some() && game.screen == Screen::Inventory;
    if !sent && game.screen != Screen::Creative {
        ops.retain(|op| before(game, *op));
    }
    if ops.is_empty() {
        return Some(true);
    }
    INSIDE.set(true);
    let done = game.menu_ops(&ops);
    INSIDE.set(false);
    if !sent && game.screen != Screen::Creative {
        after_click(game, &ops);
    }
    Some(done)
}
/// `MixinPlayerInventory.getFreeSlot` in one's own world, on its server's thread: a stack picked up passes locked slots by
pub(in crate::game) fn add_stack(game: &mut Game<'_>, stack: &ItemStack, instabuild: bool) -> Option<Option<ItemStack>> {
    if INSIDE.get() || game.lan_acting_uuid.is_none_or(|id| !mod_ipn::is_self(id)) {
        return None;
    }
    let damaged = stack.damage > 0;
    let mut stack = stack.clone();
    loop {
        let id = stack.item.to_string();
        let chosen = mod_ipn::free_slot(&|i| game.inventory.get(i).is_some_and(Option::is_none), (!damaged).then_some(id.as_str()))?;
        let blocked: Vec<usize> = (0..36).filter(|i| *i as i32 != chosen && game.inventory.get(*i).is_some_and(Option::is_none)).collect();
        for i in &blocked {
            game.inventory[*i] = Some(ItemStack::new("inventoryprofilesnext:locked", 99));
        }
        let before = stack.count;
        INSIDE.set(true);
        let left = game.add_stack_to_inventory_with_instabuild(stack, instabuild);
        INSIDE.set(false);
        for i in &blocked {
            game.inventory[*i] = None;
        }
        match left {
            Some(rest) if chosen >= 0 && rest.count < before => stack = rest,
            left => return Some(left),
        }
    }
}
/// `MerchantScreen`: under a row's items
pub(in crate::game) fn trade(game: &mut Game<'_>, batch: &mut HudBatch) {
    let (x, y) = game.inventory_origin(batch);
    // the list hangs 50 to the left of Horizon's panel
    let paint = mod_ipn::trade(game, x - 45.0, y + 18.0);
    paint(&mut crate::game::host::draw::GameDrawContext::new(game, batch));
}
