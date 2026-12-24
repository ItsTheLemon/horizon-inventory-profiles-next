// MixinPlayerInventory.getFreeSlot, addResource.
fn ipn_add_stack(game: &mut Game<'_>, stack: &ItemStack, instabuild: bool) -> ::core::ops::ControlFlow<Option<ItemStack>> {
    match crate::game::native_hooks::client_tick_post::ipn_tick::add_stack(game, stack, instabuild) {
        Some(left) => ::core::ops::ControlFlow::Break(left),
        None => ::core::ops::ControlFlow::Continue(()),
    }
}
