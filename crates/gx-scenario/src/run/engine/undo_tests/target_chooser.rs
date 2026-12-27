//! Undo, save and load while a player other than the controller chooses a trigger's target
//! (`gx-core::control::trigger::chooser`; CR 603.3d, 800.4g).

use super::*;

/// Two triggers of one round. The player who was to choose the first target has lost, so the
/// controller names another opponent, who chooses; the second is the player's own that was dealt
/// the damage, and the name given for the first says nothing about it.
const GAME: &str = "scenario saved-while-another-player-chooses
cites 800.4g
source cr-rule 800.4g
seats 4
format commander
def \"Card G\" oracle 9fff90b6-98ef-4f78-b08d-7e46dfc03403
def \"Card B\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 battlefield \"Card G\" as @one
card p1 battlefield \"Card G\" as @two
card p3 battlefield \"Card B\" as @three
card p4 battlefield \"Card B\" as @four
life p2 3
turn p1 begin-combat

[actions]
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @one p2
p1 attack @two p3
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 order 0
p1 choose p4
p4 choose target @three
p3 choose target @four

[expect]
decision p1 priority
count p1 stack 2
";

#[test]
fn a_target_another_player_chooses_is_undone_and_forked() {
    undone_and_forked(GAME, 4);
}
