// handleContainerInput HEAD and TAIL in one's own world, and slotClicked of a drag's slots.
fn ipn_menu_ops(game: &mut Game<'_>, ops: &[(::core::option::Option<usize>, i32, horizon_client::menu::Input)]) -> ::core::ops::ControlFlow<bool> {
    match crate::game::native_hooks::client_tick_post::ipn_tick::menu_ops(game, ops) {
        Some(done) => ::core::ops::ControlFlow::Break(done),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
