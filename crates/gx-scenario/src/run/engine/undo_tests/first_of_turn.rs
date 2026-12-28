//! Undo, fork, save and load where a spell is "the first of a turn" of all players together (CR
//! 603.1): the count is the sum of the seats' tallies.

use super::each_action_of;

/// The first noncreature spell of a turn is countered, whoever casts it: one in each of two turns, and
/// the second of the second turn deals its damage.
const GAME: &str = r#"scenario first-spell-of-a-turn-undone
cites 603.1
source cr-rule 603.1
seats 4
format commander
tag trigger cast multiplayer oracle
def "Stand-in Warden" oracle 7b175a33-a05c-49fa-802a-36f7013c892a
def "Stand-in Bolt" oracle 4457ed35-7c10-48c8-9776-456485fdf070
def "Stand-in Peak" oracle a3fb7228-e76b-4e96-a40e-20b5fed75685

[setup]
card p1 battlefield "Stand-in Warden"
card p2 hand "Stand-in Bolt" as @a
card p2 hand "Stand-in Bolt" as @c
card p3 hand "Stand-in Bolt" as @b
card p2 battlefield "Stand-in Peak" as @m1
card p3 battlefield "Stand-in Peak" as @m2
mana p2 {R}
card p1 library "Filler Card" x 20
card p2 library "Filler Card" x 20
card p3 library "Filler Card" x 20
card p4 library "Filler Card" x 20
turn p1 main1
priority p1

[actions]
p1 pass
p2 cast @a target p4
p2 pass
p3 pass
p4 pass
p1 pass
p1 pass-to p1 begin-combat
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack done
p1 pass-to p2 main1
p2 pass
p3 activate @m2
p3 cast @b target p4
p3 pass
p4 pass
p1 pass
p2 pass
p2 activate @m1
p2 cast @c target p4
p2 pass
p3 pass
p4 pass
p1 pass

[expect]
zone @a graveyard
zone @b graveyard
zone @c graveyard
life p4 37
"#;

#[test]
fn the_first_spell_of_a_turn_is_undone_forked_and_saved() {
    each_action_of(GAME);
}
