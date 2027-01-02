//! Undo, save and load of casts from the hand that are asked about at the price of their test (`gx-core::control::cast::origin`;
//! CR 601.2f to 601.2h, 734.1).

use super::*;

/// A kicked cast, and one as another spell resolves, each paid with two creatures given up.
#[test]
fn a_cast_from_the_hand_paid_with_creatures_is_undone_saved_and_loaded() {
    for name in [
        "702/a-real-kicked-spell-is-paid-with-two-creatures-given-up",
        "608/a-spell-cast-from-the-hand-as-another-resolves-is-paid-with-two-creatures-given-up",
    ] {
        each_action_undone_and_forked(name);
    }
}
