// MixinMerchantScreen: before a trade's first item.
fn ipn_trade_row(game: &mut Game<'_>, batch: &mut HudBatch) {
    crate::game::native_hooks::client_tick_post::ipn_tick::trade(game, batch);
}
