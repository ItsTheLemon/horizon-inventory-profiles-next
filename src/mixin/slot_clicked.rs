// MixinAbstractContainerScreen.slotClicked HEAD.
fn ipn_slot_clicked(game: &mut Game<'_>, slot: ::core::option::Option<usize>, button: i32, input: horizon_client::menu::Input) -> ::core::ops::ControlFlow<bool> {
    if crate::game::native_hooks::client_tick_post::ipn_tick::slot_clicked(game, slot, button, input) {
        ::core::ops::ControlFlow::Break(true)
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
