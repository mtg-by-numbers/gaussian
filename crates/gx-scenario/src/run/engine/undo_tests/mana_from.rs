//! Undo, fork, save and load while mana that lasts until end of turn is made, kept, spent and heard with its
//! source (CR 106.3, 608.2h; `link::MANA_FROM`).

use super::undone_and_forked;

const GAME: &str = r#"scenario mana-that-stays-undone
cites 608.2h 605.3b
source cr-rule 608.2h
seats 4
format commander
tag mana cast oracle multiplayer
def "Evidence Stand-in" oracle 3431ee42-c34a-4972-9488-41b83ba5f943
def "Ash Bear" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
def "Plain Forest" oracle 5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d
def "Kiln Hulk" oracle 7cfb32af-ac59-4459-ac9e-2762488e9180
def "Storm Wyrm" oracle f743d85f-754e-4e70-9907-af54acb9e8d4

[setup]
autopay
card p1 battlefield "Evidence Stand-in" as @h
card p1 battlefield "Storm Wyrm" as @z
card p1 battlefield "Plain Forest" as @f
card p1 hand "Kiln Hulk" as @gol
card p1 hand "Ash Bear" as @bear
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
turn p1 main1
priority p1

[actions]
p1 pass-to p1 begin-combat
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @z p2
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 cast @gol
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 activate @f
p1 cast @bear

[expect]
count p1 stack 1
pool p1 0
"#;

/// The attack that makes the mana, the steps it stays through, the spell it pays for and every pass.
#[test]
fn mana_that_says_where_it_came_from_is_undone_saved_and_loaded() {
    undone_and_forked(GAME, 31);
}
