//! Undo, fork, save and load of a card cast with disturb: on the stack, as a permanent and as it is
//! exiled in place of a graveyard (CR 702.146a, 702.146b, 614.1a). The games are the scenario files'.

use super::*;

#[test]
fn a_disturb_cast_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-disturb-creature-is-cast-transformed-and-exiled-when-it-dies",
    );
    each_action_undone_and_forked(
        "704/a-real-disturb-aura-attaches-and-is-exiled-with-its-host-gone",
    );
    each_action_undone_and_forked(
        "702/a-real-disturb-spell-is-judged-by-its-back-face-and-exiled-when-countered",
    );
}
