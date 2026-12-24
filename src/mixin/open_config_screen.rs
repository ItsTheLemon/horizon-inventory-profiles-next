// For Horizon: ConfigScreenSettings is what Mod Menu's button opens. On
// Horizon the Config button of the mod's entry in Options > Mods opens a page of settings rows;
// for this mod it opens the screen instead.
fn ipn_open_config_screen(game: &mut Game<'_>, i: usize) -> ::core::ops::ControlFlow<()> {
    let id = mod_ipn::MODID;
    if game.settings.mods.installed.get(i).is_none_or(|m| m.id != id) {
        return ::core::ops::ControlFlow::Continue(());
    }
    game.native_mod_screen = Some(id.to_owned());
    game.native_replaced_screen = None;
    game.set_screen(Screen::Mod);
    if game.screen != Screen::Mod {
        game.native_mod_screen = None;
    } else {
        mod_ipn::opened_from_mods_page();
    }
    ::core::ops::ControlFlow::Break(())
}
