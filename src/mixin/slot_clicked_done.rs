// MixinAbstractContainerScreen.slotClicked TAIL.
fn ipn_slot_clicked_done(done: bool) -> bool {
    mod_ipn::slot_clicked_done();
    done
}
