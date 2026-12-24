// MixinMinecraftClient.handleKeybinds HEAD, the drop key.
fn ipn_drop_held(game: &mut Game<'_>) -> ::core::ops::ControlFlow<()> {
    if mod_ipn::drop_allowed(game) { ::core::ops::ControlFlow::Continue(()) } else { ::core::ops::ControlFlow::Break(()) }
}
