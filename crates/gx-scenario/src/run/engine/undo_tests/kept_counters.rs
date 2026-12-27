//! Undo, fork, save and load while abilities wait that read more kinds of counters than one entry of
//! the last-known pool holds, of two creatures that left together (CR 122.2, 122.8, 603.10a).

use super::undone_and_forked;

const GAME: &str = r#"scenario many-kinds-of-counters-undone
cites 122.8 122.2
source cr-rule 122.8
seats 4
format commander
tag counters trigger zones oracle multiplayer
def "Stand-in Robot" oracle aa704b26-729a-4d0f-b92d-56aadb1e20b9
def "Stand-in Vole" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 battlefield "Stand-in Robot" as @r counter +1/+1 1 counter charge 2 counter flying 1 counter lifelink 1 counter oil 3 counter stun 1 counter time 4
card p2 battlefield "Stand-in Robot" as @s counter +1/+1 2 counter charge 5 counter flying 1 counter vigilance 1 counter oil 1 counter stun 2 counter time 1 counter trample 1 counter reach 3
card p1 battlefield "Stand-in Vole" as @v
card p2 battlefield "Stand-in Vole" as @u counter charge 1
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 op DESTROY @r @s
p1 choose target @v
p2 choose target @u
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @r graveyard
zone @s graveyard
counter @v +1/+1 1
counter @v charge 2
counter @v flying 1
counter @v lifelink 1
counter @v oil 3
counter @v stun 1
counter @v time 4
counter @v trample 0
counter @u +1/+1 2
counter @u charge 6
counter @u flying 1
counter @u vigilance 1
counter @u oil 1
counter @u stun 2
counter @u time 1
counter @u trample 1
counter @u reach 3
counter @u lifelink 0
"#;

/// The move itself, both targets and every pass until the counters are put.
#[test]
fn many_kinds_of_counters_are_undone_saved_and_loaded() {
    undone_and_forked(GAME, 11);
}
