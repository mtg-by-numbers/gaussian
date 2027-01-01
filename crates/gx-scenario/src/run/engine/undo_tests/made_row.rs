//! Undo, save and load while a prevention made "until your next turn" lasts, and as it ends
//! (`gx-core::exec::effect::shield_step`; CR 611.2a).

use super::*;

/// Player 1's planeswalker prevents the damage of a creature. A spell deals none to it in player 3's
/// turn, and then player 1's next turn begins.
const GAME: &str = "scenario undo-of-a-prevention-until-the-next-turn
cites 615.1
source cr-rule 615.1
seats 3
format commander
tag prevention duration planeswalker oracle multiplayer
def \"Stand-in Walker\" oracle 95bbe04c-bcea-461d-9946-6c1a35dfbeb1
def \"Stand-in Bear\" oracle 0994d596-0b15-4156-8e94-5b566dcad6cd
def \"Stand-in Bolt\" oracle 4457ed35-7c10-48c8-9776-456485fdf070
def \"Stand-in Mountain\" oracle a3fb7228-e76b-4e96-a40e-20b5fed75685

[setup]
card p1 battlefield \"Stand-in Walker\" as @w counter loyalty 5
card p2 battlefield \"Stand-in Bear\" as @b
card p3 battlefield \"Stand-in Mountain\" as @m3
card p3 battlefield \"Stand-in Mountain\" as @m4
card p3 hand \"Stand-in Bolt\" as @z3
card p1 library \"Filler Card\" x 12
card p2 library \"Filler Card\" x 12
card p3 library \"Filler Card\" x 12
turn p1 main1
priority p1

[actions]
p1 activate @w ability 0 target @b
p1 pass
p2 pass
p3 pass
p1 pass-to p2 begin-combat
p2 pass
p3 pass
p1 pass
p2 attack done
p2 pass-to p3 main1
p3 activate @m3
p3 activate @m4
p3 cast @z3 target @b
p3 pass
p1 pass
p2 pass
p3 pass-to p1 upkeep

[expect]
zone @z3 graveyard
zone @b battlefield
damage @b 0
";

#[test]
fn a_prevention_until_the_next_turn_is_undone_and_saved_as_it_lasts() {
    undone_and_forked(GAME, 4);
}
