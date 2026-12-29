//! "As long as two or more nonland permanents entered the battlefield under
//! your control this turn" (CR 611.3a, 500.4, 110.1): a static gated on
//! `StaticCond::TurnHistory` compiles to the `TURN_HISTORY` code with the
//! controller's tally id and the least count, and refuses by name a tally no
//! lane reads. Invented statics only (no card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::arith::{History, WatchEdge};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_prog::spell::tally;

fn compile(h: History, n: u8) -> Result<StaticRow, String> {
    gated(StaticCond::TurnHistory(h, n))
}

/// A creature that gets +0/+2 while `cond` holds.
fn gated(cond: StaticCond) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(0),
            toughness: Amount::Fixed(2),
        }],
        cond: Some(cond),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

/// CR 611.3a, 110.1: the nonland-entered tally and the count ride in the row. A
/// stub that dropped the condition fails the code.
#[test]
fn nonland_entered_is_its_tally_id_and_the_count() {
    let r = compile(History::NonlandEntered, 2).expect("compiles");
    assert_eq!(r.cond, cond::TURN_HISTORY);
    assert_eq!(r.arg, (tally::NONLAND_ENTERED, 2));
}

/// CR 119.9: the life gained tally is the controller's own, id 0.
#[test]
fn life_gained_is_its_own_tally() {
    let r = compile(History::LifeGained, 1).expect("compiles");
    assert_eq!(r.arg, (tally::LIFE_GAINED, 1));
}

/// "Attacked" is the raid lane's, not a tally: it refuses by name.
#[test]
fn a_tally_no_lane_reads_refuses() {
    assert_eq!(
        compile(History::Attacked, 1).err().as_deref(),
        Some("engine:m1p raid not built")
    );
}

/// CR 611.3a, 601.2i, 701.21a: spell-cast and sacrifice tallies compile into
/// `TURN_HISTORY` static conditions with their tally ids.
#[test]
fn spell_cast_and_sacrifice_static_turn_histories_compile() {
    for (h, id) in [
        (History::SpellsCast, tally::CASTS),
        (
            History::NoncreatureSpellsCast,
            tally::NONCREATURE_SPELLS_CAST,
        ),
        (
            History::InstantSorcerySpellsCast,
            tally::INSTANT_SORCERY_SPELLS_CAST,
        ),
        (History::Sacrifices, tally::SACRIFICES),
        (History::Crimes, tally::CRIMES),
    ] {
        let r = compile(h, 2).expect("compiles");
        assert_eq!(r.cond, cond::TURN_HISTORY);
        assert_eq!(r.arg, (id, 2));
    }
}

/// CR 611.3a, 500.4: a count of a watched kind lists its watch beside the row. In a tree each part
/// names its own, and two parts that count the same event share one.
#[test]
fn a_watched_count_lists_its_watch_and_so_does_each_part_of_a_tree() {
    let artifact = || {
        let of = Box::new(Filter::Type(CardType::Artifact));
        StaticCond::Watched(WatchEdge::Entered, of, 1)
    };
    let r = gated(artifact()).expect("compiles");
    assert_eq!((r.cond, r.arg.1), (cond::TURN_HISTORY, 1));
    assert_eq!(r.watches.len(), 1);
    let of = Box::new(Filter::Type(CardType::Artifact));
    let r = gated(StaticCond::Watched(WatchEdge::AnotherEntered, of, 1)).expect("compiles");
    let edge = r.watches.first().map(|w| w.edge);
    assert_eq!(edge, Some(gx_prog::spell::tally::edge::ANOTHER_ENTERED));
    let act = |edge| StaticCond::Watched(edge, Box::new(Filter::Any), 1);
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Rule(Box::new(Rule::CantAttack))],
        cond: Some(StaticCond::Any(vec![
            act(WatchEdge::Scried),
            StaticCond::Not(Box::new(act(WatchEdge::Surveilled))),
            act(WatchEdge::Scried),
        ])),
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    let edges: Vec<u8> = r.watches.iter().map(|w| w.edge).collect();
    assert_eq!(edges, [tally::edge::SCRIED, tally::edge::SURVEILLED]);
    let leaves = r.cond_tree.iter().flat_map(|t| &t.leaves);
    let ids: Vec<u16> = leaves.map(|l| l.arg.0).collect();
    let (first, second) = (tally::watch_local(0), tally::watch_local(1));
    assert_eq!(ids, [first, second, first]);
}

/// CR 102.2, 611.3a: "an opponent did" is the row of the count itself with a flag, watched or not.
#[test]
fn a_count_of_some_opponent_is_one_row_with_a_flag() {
    let theirs = |c| StaticCond::SomePlayer(PlayerSet::Opponents(PlayerRef::You), Box::new(c));
    let dealt = StaticCond::Watched(WatchEdge::NoncombatDamage, Box::new(Filter::Any), 1);
    let r = gated(theirs(dealt)).expect("compiles");
    let id = tally::watch_local(0) | tally::ANY_OPPONENT;
    assert_eq!((r.cond, r.arg, r.watches.len()), (cond::TURN_HISTORY, (id, 1), 1));
    let r = gated(theirs(StaticCond::TurnHistory(History::DamageTaken, 1))).expect("compiles");
    let id = tally::DAMAGE_TAKEN | tally::ANY_OPPONENT;
    assert_eq!((r.cond, r.arg, r.watches.len()), (cond::TURN_HISTORY, (id, 1), 0));
}
