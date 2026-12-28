//! Undo, fork, save and load while another player chooses which creatures block, and how (CR 509.1a),
//! while the creatures' controller is asked whether they pay (CR 509.1d), and after they refuse. The
//! games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn blocks_another_player_chooses_are_undone_saved_and_loaded() {
    for name in [
        "509/a-real-attacker-of-four-has-its-player-choose-the-blocks-of-two-opponents",
        "509/a-real-ability-has-its-player-choose-how-an-opponents-creatures-must-block",
        "509/two-real-players-choose-how-creatures-block-and-the-last-one-does",
        "509/a-real-block-tax-is-paid-or-refused-by-the-blockers-controller",
        "509/a-real-block-tax-refused-three-times-ends-the-taxed-blocks",
        "509/a-real-player-who-was-to-choose-the-blocks-leaves-and-the-defender-chooses",
    ] {
        each_action_undone_and_forked(name);
    }
}
