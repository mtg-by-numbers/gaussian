//! The negation of a static's condition (CR 611.3a, 508.1c, 509.1b):
//! `StaticCond::Not` compiles to the inner gate's code and argument with the
//! flag in the count byte, keeps the inner gate's filter beside the row, and
//! refuses by name a gate the walk does not read. Invented statics only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Colour, ColourAmong, Filter, PlayerRef, PlayerSet, Relation};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn compile(c: StaticCond) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Rule(Box::new(Rule::CantAttack))],
        cond: Some(StaticCond::Not(Box::new(c))),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

/// The inner gate keeps its code and mask; the count byte carries the flag.
#[test]
fn a_negated_count_keeps_its_code_and_flags_its_count() {
    let r = compile(StaticCond::ControlsAtLeast(CardType::Artifact, 3)).expect("compiles");
    assert_eq!(r.cond, cond::CONTROLS_AT_LEAST);
    assert_eq!(r.arg.1, 3 | cond::NOT);
    assert_ne!(r.arg.0, 0, "the type mask stays");
}

/// A negated life gate is the life code, flagged.
#[test]
fn a_negated_life_gate() {
    let r = compile(StaticCond::LifeAtLeast(10)).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::LIFE_AT_LEAST, (0, 10 | cond::NOT)));
}

/// The gate's filter rides beside the row as it does unnegated.
#[test]
fn a_negated_filter_gate_keeps_its_filter() {
    let f = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let r = compile(StaticCond::ControlsWhere {
        filter: Box::new(f),
        n: 2,
    })
    .expect("compiles");
    assert_eq!(
        (r.cond, r.arg),
        (cond::CONTROLS_AT_LEAST, (0, 2 | cond::NOT))
    );
    assert!(r.cond_filter.is_some());
}

/// A count past the flag's reach, a gate the walk does not read and a second
/// negation refuse by name.
#[test]
fn the_rest_refuse() {
    assert_eq!(
        compile(StaticCond::ControlsAtLeast(CardType::Creature, 200)).map(|_| ()),
        Err("engine:static not count".to_owned())
    );
    for inner in [StaticCond::Monarch, StaticCond::NoOtherPower(4)] {
        assert_eq!(
            compile(inner).map(|_| ()),
            Err("engine:static not condition".to_owned())
        );
    }
    let twice = StaticCond::Not(Box::new(StaticCond::LifeAtLeast(3)));
    assert_eq!(
        compile(twice).map(|_| ()),
        Err("engine:static not condition".to_owned())
    );
}

/// CR 102.1, 500.1, 611.3a: a negated "during your turn" carries `NOT` in the
/// count byte so the layer walk can invert it on other players' turns.
#[test]
fn a_negated_during_your_turn_gate() {
    let r = compile(StaticCond::DuringYourTurn).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::DURING_YOUR_TURN, (0, cond::NOT)));
}

/// CR 205.2a, 709.4, 402.1, 611.3a: the types among a graveyard and a hand's
/// size are gates of their own codes, flagged when negated.
#[test]
fn the_threshold_gates_have_their_own_codes() {
    let r = compile(StaticCond::YardTypesAtLeast(4)).expect("compiles");
    assert_eq!(
        (r.cond, r.arg),
        (cond::YARD_TYPES_AT_LEAST, (0, 4 | cond::NOT))
    );
    let r = compile(StaticCond::HandAtLeast(2)).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::HAND_AT_LEAST, (0, 2 | cond::NOT)));
    let r = compile(StaticCond::DevotionAtLeast(0b1_0000, 5)).expect("compiles");
    assert_eq!(
        (r.cond, r.arg),
        (cond::DEVOTION_AT_LEAST, (0b1_0000, 5 | cond::NOT))
    );
    let r = compile(StaticCond::MostCommonColour(Colour::G)).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::COLOURS_AMONG, (4, cond::NOT)));
}

/// CR 105.1, 303.4m, 611.3a: whether the host has the most common colour is the count's own row, and so is
/// its negation; for a part that is not of the host, and with another test beside it, it refuses.
#[test]
fn a_host_is_asked_for_the_most_common_colour_by_the_count() {
    let common = Filter::SharesColourAmong(ColourAmong::MostCommonPermanents);
    let host = |f: Filter, attached| {
        whole(StaticCond::HostMatches(Box::new(f)), attached).map(|r| (r.cond, r.arg))
    };
    let not = Filter::Not(Box::new(common.clone()));
    let is = |not| Ok((cond::COLOURS_AMONG, (cond::OF_THE_HOST, not)));
    assert_eq!(host(common.clone(), true), is(0));
    assert_eq!(host(not, true), is(cond::NOT));
    assert!(host(common.clone(), false).is_err());
    let both = Filter::AllOf(vec![Filter::Type(CardType::Creature), common]);
    assert!(host(both, true).is_err());
    let share = whole(StaticCond::ShareColour(Box::new(Filter::Any)), true).unwrap();
    assert_eq!(share.arg, (cond::SHARED_BY_ALL, 0));
}

/// The row of `c` as it is, on the host of its source with `attached`.
fn whole(c: StaticCond, attached: bool) -> Result<StaticRow, String> {
    says(Change::Rule(Box::new(Rule::CantAttack)), c, attached)
}

/// The row of `change` while `c`.
fn says(change: Change, c: StaticCond, attached: bool) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: if attached {
            Scope::Attached
        } else {
            Scope::This
        },
        changes: vec![change],
        cond: Some(c),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

fn where_(filter: Filter, n: u8) -> StaticCond {
    let filter = Box::new(filter);
    StaticCond::ControlsWhere { filter, n }
}

fn some_opponent(c: StaticCond) -> StaticCond {
    StaticCond::SomePlayer(PlayerSet::Opponents(PlayerRef::You), Box::new(c))
}

/// "An opponent controls an [X]", "you control an [X] or a [Y]" and their negations are one count
/// of at least one, and "the host is not [X]" one test of the host (CR 611.3a, 109.4, 303.4m):
/// one row is less to decide than a tree.
#[test]
fn a_tree_that_one_row_can_say_is_that_row() {
    let creature = || StaticCond::ControlsAtLeast(CardType::Creature, 1);
    let red = || where_(Filter::Colour(Colour::R), 1);
    let either = || StaticCond::Any(vec![creature(), red()]);
    let not = |c| StaticCond::Not(Box::new(c));
    for (c, n) in [
        (some_opponent(creature()), 1),
        (some_opponent(red()), 1),
        (not(some_opponent(creature())), 1 | cond::NOT),
        (either(), 1),
        (not(either()), 1 | cond::NOT),
    ] {
        let r = whole(c.clone(), false).expect("compiles");
        assert_eq!((r.cond, r.arg), (cond::CONTROLS_AT_LEAST, (0, n)), "{c:?}");
        assert!(r.cond_tree.is_none() && r.cond_filter.is_some(), "{c:?}");
    }
    let host = StaticCond::HostMatches(Box::new(Filter::Colour(Colour::R)));
    let (is, is_not) = (whole(host.clone(), true), whole(not(host), true));
    let (is, is_not) = (is.expect("compiles"), is_not.expect("compiles"));
    assert_eq!((is_not.cond, is_not.arg), (cond::HOST_MATCHES, (0, 0)));
    assert!(is_not.cond_tree.is_none());
    assert_ne!(is_not.cond_filter, is.cond_filter);
}

/// One count would say something else: two that may be of two opponents or of two kinds, both conditions at
/// once, and a number for which no count of permanents stands. It is a tree, and stands where a payment changes
/// it only by what leaves the battlefield or by the life, the hand or the graveyard of an opponent (CR 601.2g,
/// 611.3a). Where it reads those of its own player it refuses by name if a cost could read what the static gives
/// (#7780), as a size, and stands if none does, as a ban on attacking (CR 506.1).
#[test]
fn a_tree_of_its_players_life_or_hand_refuses_where_a_cost_could_read_it() {
    let two = || StaticCond::ControlsAtLeast(CardType::Creature, 2);
    let one = || StaticCond::ControlsAtLeast(CardType::Artifact, 1);
    let pump = || Change::Pump { power: Amount::Fixed(1), toughness: Amount::Fixed(1) };
    for (c, stands) in [
        (some_opponent(two()), true),
        (some_opponent(StaticCond::HandAtLeast(1)), true),
        (some_opponent(StaticCond::LifeAtLeast(5)), true),
        (StaticCond::Any(vec![one(), two()]), true),
        (StaticCond::All(vec![one(), StaticCond::LifeAtLeast(5)]), false),
        (StaticCond::Any(vec![two(), StaticCond::HandAtLeast(1)]), false),
    ] {
        let r = says(pump(), c.clone(), false).err();
        let name = "engine:static tree changed by a payment (#7780)";
        assert_eq!(r.as_deref(), (!stands).then_some(name), "{c:?}");
        // What it gives another object ends as its source is given up too (CR 611.3b).
        assert!(says(pump(), c.clone(), true).is_err(), "{c:?}");
        let r = whole(c.clone(), false).expect("compiles");
        assert!(r.cond == cond::COMPOUND && r.cond_tree.is_some(), "{c:?}");
    }
    // No payment changes a player's designation (CR 726.1).
    for c in [StaticCond::EnduringStory, StaticCond::YouAreMonarch] {
        for others in [false, true] {
            assert!(says(pump(), c.clone(), others).is_ok(), "{c:?}");
        }
    }
}
