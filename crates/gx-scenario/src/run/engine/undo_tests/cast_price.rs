//! Undo, fork, save and load at each step of a cast whose price a permission changes, the steps in
//! which it is paid among them (`gx-core::control::cast::price`; CR 601.2h, 609.4b, 701.65a), and of the
//! faces a rule of the turn lets be cast from a graveyard (601.3e, 709.3). The
//! games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_face_cast_at_another_price_is_undone_saved_and_loaded_while_it_is_paid() {
    for name in [
        "601/a-real-adventure-is-cast-from-exile-with-mana-of-any-type",
        "601/a-real-airbent-card-is-cast-as-its-other-face-for-two",
        "601/a-real-half-is-cast-from-exile-with-mana-of-any-colour",
        "601/a-real-half-is-cast-from-exile-with-mana-of-any-type",
        "601/a-real-sorcery-lets-every-face-be-cast-from-the-graveyard-this-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}
