//! Undo, fork, save and load of an effect that sets a name (CR 612.8, 613.1c): nothing of it is saved but the
//! effect, so the name is worked out again. The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_set_name_is_undone_saved_and_loaded() {
    for name in [
        "612/a-real-aura-that-sets-a-name-makes-two-legends-one",
        "612/a-real-land-that-becomes-a-named-legend-keeps-its-land-type",
        "612/a-real-legend-comes-back-as-a-land-with-another-name",
        "612/a-real-saga-finds-the-creature-it-named",
        "612/a-real-set-name-is-the-only-name-of-a-room-with-two-doors-open",
    ] {
        each_action_undone_and_forked(name);
    }
}
