// MixinClientPlayerInteractionManager.handleContainerInput HEAD.
fn ipn_before_click(game: &mut Game<'_>, ops: &[(::core::option::Option<usize>, i32, horizon_client::menu::Input)]) -> ::core::ops::ControlFlow<bool> {
    if crate::game::native_hooks::client_tick_post::ipn_tick::before_click(game, ops) {
        ::core::ops::ControlFlow::Break(true)
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
