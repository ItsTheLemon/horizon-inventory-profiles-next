// MixinClientPlayerInteractionManager.handleContainerInput TAIL.
fn ipn_after_click(done: bool, game: &mut Game<'_>, ops: &[(::core::option::Option<usize>, i32, horizon_client::menu::Input)]) -> bool {
    crate::game::native_hooks::client_tick_post::ipn_tick::after_click(game, ops);
    done
}
