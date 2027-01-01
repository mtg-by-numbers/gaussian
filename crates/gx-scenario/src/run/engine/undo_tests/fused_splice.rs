//! Undo, fork, save and load while a fused spell with a spliced text is cast and resolves, and
//! while a copy of one does (CR 702.102d, 702.47b, 707.10). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_fused_spell_with_a_splice_is_undone_saved_and_loaded() {
    for name in [
        "702/fuse-a-real-fused-spell-does-left-right-and-then-the-spliced-text",
        "707/a-copy-of-a-fused-spell-with-a-splice-does-all-three-texts",
    ] {
        each_action_undone_and_forked(name);
    }
}
