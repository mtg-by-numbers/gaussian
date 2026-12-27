//! Undo, fork, save and load over a cast whose spell is exiled in place of the graveyard
//! (`gx-core::control::cast::origin::rebound`; CR 614.1a, 608.2n) and over a search for cards of
//! different names (`gx-core::control::choose::library`; CR 701.23a, 201.2c).

use super::undone_and_forked;

/// The spell cast from the graveyard, and the four passes it resolves with.
const EXILED: &str = "scenario undo-over-a-cast-that-exiles
cites 614.1a
source cr-rule 614.1a
seats 4
format commander
def \"Tide Rider\" oracle e4d52559-7624-48b2-96ba-e52ada6c507a
def \"Spark\" oracle 4457ed35-7c10-48c8-9776-456485fdf070

[setup]
card p1 hand \"Tide Rider\" as @src
card p1 graveyard \"Spark\" as @spell
mana p1 {4}{U}{U}
turn p1 main1
priority p1

[actions]
p1 cast @src
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose target @spell
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @spell
p1 choose target p2
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @spell exile
decision p1 priority main1
";

/// Buyback and the exile replace one move; the last answer says which applies (CR 616.1).
const BOUGHT_BACK: &str = "scenario undo-over-buyback-ordered-with-an-exile
cites 616.1 614.1a 702.27a
source cr-rule 616.1
seats 4
format commander
tag replace keyword oracle multiplayer
def \"Yard Caster\" oracle e4d52559-7624-48b2-96ba-e52ada6c507a
def \"Bounce Back\" oracle 77637eff-2963-4402-88f3-ca346f762fc8
def \"Target Thing\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 hand \"Yard Caster\" as @s
card p1 graveyard \"Bounce Back\" as @k
card p2 battlefield \"Target Thing\" as @v
mana p1 {U}{U}{C}{C}{C}{C}{C}{C}{C}
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
turn p1 main1
priority p1

[actions]
p1 cast @s
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose target @k
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @k
p1 choose yes
p1 choose target @v
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 1

[expect]
zone @k hand
count p1 exile 0
";

/// Two finds, the second among the cards of another name. One shuffle for each time the second
/// answer is given.
const NAMED: &str = "scenario undo-in-a-search-for-different-names
cites 701.23a
source cr-rule 701.23a
seats 4
format commander
def \"Stand-in S\" oracle 14bc29ee-4f84-4e62-8ede-5741b99414c9
def \"Green Wood\" oracle b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6
def \"White Meadow\" oracle bc71ebf6-2056-41f7-be35-b2e5c34afa99

[setup]
card p1 hand \"Stand-in S\" as @s
card p1 library \"Green Wood\" as @w1
card p1 library \"Green Wood\" as @w2
card p1 library \"White Meadow\" as @m
tape shuffle p1 1
tape shuffle p1 1
tape shuffle p1 1
mana p1 {8}{G}{G}{G}
turn p1 main1
priority p1

[actions]
p1 cast @s
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @w1
p1 choose @m

[expect]
decision p1 priority main1
zone @w1 battlefield
zone @m battlefield
zone @w2 library
";

#[test]
fn a_cast_that_exiles_is_undone_and_forked() {
    undone_and_forked(EXILED, 4);
}

#[test]
fn a_search_for_different_names_is_undone_and_forked() {
    undone_and_forked(NAMED, 2);
}

#[test]
fn a_buyback_ordered_with_an_exile_is_undone_and_forked() {
    undone_and_forked(BOUGHT_BACK, 1);
}
