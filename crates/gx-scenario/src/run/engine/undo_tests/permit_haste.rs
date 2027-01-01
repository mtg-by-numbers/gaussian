//! Undo, fork, save and load of the haste a permission gives a spell cast from the top of the library:
//! the mark on the spell (`gx-core::mana::rider::gains_haste`; CR 611.2c), and that a cast that is
//! taken back leaves none (CR 734.1).

use super::*;
use gx_core::marks::link::MANA_RIDER;

#[test]
fn the_haste_a_permission_gives_a_spell_is_undone_saved_and_loaded() {
    for name in [
        "601/a-prototyped-spell-cast-from-the-top-gains-haste-and-its-copy-none",
        "106/haste-of-a-permission-and-haste-of-mana-both-count",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A creature spell is cast from the top with haste, and its payment is given up; then it is cast from
/// the hand. The payment is that of a-payment-that-lost-its-mana-to-a-mana-ability-can-be-given-up.
const TAKEN_BACK: &str = "scenario a-cast-from-the-top-that-is-taken-back-leaves-no-haste
cites 734.1
source cr-rule 734.1
seats 4
format duel
tag cast mana permission keyword
def \"Card A\" artifact activated {3}{T} \"ADD_MANA ctx.controller, k0; RET\" adds {G}{G}{G} cost sacrifice 1 \"creature\"
def \"Card B\" land activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {W}{W}
def \"Card C\" land activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {U}{U}
def \"Card D\" land activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {B}{B}
def \"Card E\" creature 1/1
def \"Card G\" land activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {R}
def \"Card F\" creature 2/2 cost {W}{U}{B}{G}{G}{G} delve
def \"Lens of Haste\" enchantment player-rule play-from-top \"creature\" grant-haste

[setup]
card p1 battlefield \"Card A\" as @mill
card p1 battlefield \"Card B\" as @white
card p1 battlefield \"Card C\" as @blue
card p1 battlefield \"Card D\" as @black
card p1 battlefield \"Card E\" as @body
card p1 battlefield \"Card G\" as @red
card p1 battlefield \"Lens of Haste\" as @lens
card p1 library \"Card F\" as @spell
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 main1
priority p1

[expect]
castable-as @spell top-granted

[actions]
p1 cast @spell as top-granted

[expect]
decision p1 choose
not-offered choose abandon

[actions]
p1 activate @white ability 0
p1 activate @blue ability 0
p1 activate @black ability 0

[expect]
decision p1 choose
offered activate @mill 0
not-offered choose abandon

[actions]
p1 activate @mill ability 0
p1 choose @body

[expect]
decision p1 choose
offered choose abandon
zone @body graveyard

[actions]
p1 choose abandon

[expect]
decision p1 priority
zone @spell library
zone @body battlefield
untapped @mill
untapped @white
untapped @blue
untapped @black
pool p1 0

[actions]
p1 op MOVE @spell hand
p1 op ADD_MANA p1 73728
p1 op ADD_MANA p1 73984
p1 op ADD_MANA p1 74240
p1 op ADD_MANA p1 205824
p1 cast @spell
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @spell battlefield
not-keyword @spell haste
";

#[test]
fn a_cast_that_is_taken_back_leaves_no_mark_of_haste() {
    each_action_of(TAKEN_BACK);
    let sc = dsl::parse(TAKEN_BACK).expect("the scenario parses");
    let (mut e, acts, _) = game(&sc).expect("the game starts");
    let mut marks = Vec::new();
    for a in acts {
        e.apply(a).expect("the action");
        let r = four(&mut e).g.regions();
        let n = r
            .links
            .iter()
            .filter(|l| l.link == MANA_RIDER && l.owner != 0);
        marks.push(n.count());
    }
    // The cast, four mana abilities and a sacrifice, then the way out and all that follows.
    assert_eq!(marks[..6], [1; 6], "{marks:?}");
    assert!(marks[6..].iter().all(|&n| n == 0), "{marks:?}");
}
