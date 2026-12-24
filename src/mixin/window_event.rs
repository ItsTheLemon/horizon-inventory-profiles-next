// MixinKeyboard, MixinMouse of libIPN.
fn ipn_window_event(game: &mut Game<'_>, event: &::winit::event::WindowEvent) -> ::core::ops::ControlFlow<()> {
    if crate::game::native_hooks::client_tick_post::ipn_tick::window(game, event) {
        ::core::ops::ControlFlow::Break(())
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
