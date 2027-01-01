//! `gx_prog::touch`: what a condition looks at meets what a step of a payment changes just where the step
//! could change the answer (CR 601.2g, 611.3a).

gx_alloc::install!();

use gx_prog::cond_tree::{Group, Node, Tree};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::spec::facet;
use gx_prog::part::of as row;
use gx_prog::spell::{Leg, leg, tally};
use gx_prog::spell_legs;
use gx_prog::static_cond::{self as cond, Compound, Leaf, When, gate, zone_bit};
use gx_prog::touch::{OTHERS_LIFE, SIZE, Touch};

const TAPS: Touch = Touch::of(facet::TAPPED | facet::POOL | facet::ACT_LOG);

fn one(kind: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: cmp::GE,
        value,
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn asks(code: u8) -> Touch {
    cond::touch(code, 0, None, false)
}

#[test]
fn every_condition_the_layers_ask_says_what_it_reads() {
    for code in (cond::NONE + 1..=cond::DUNGEONS_DONE).chain([cond::CHOSEN_WORD, cond::EXILE_AT_LEAST, cond::LIBRARY_AT_LEAST, cond::UNSPENT_AT_LEAST, cond::COLOURS_AMONG, cond::COUNTER_KINDS_AMONG]) {
        let g = gate(code);
        let asked = !matches!(g.when, When::Elsewhere) && code != cond::COMPOUND;
        let says = g.reads.slot | g.reads.own | g.reads.seat != 0 || g.reads.active;
        assert_eq!(says && asked, asked, "code {code}");
        assert!(!g.reads.always, "code {code}");
        let objects = g.reads.slot | g.reads.own != 0;
        assert!(!objects || g.reads.zones != 0, "code {code} reads objects nowhere");
    }
    assert!(asks(u8::MAX).meets(TAPS), "a code without a row is in doubt");
}

/// CR 400.7, 404.1: a card that leaves a graveyard changes no count of permanents, and a permanent that
/// goes to a graveyard changes both counts.
#[test]
fn a_move_changes_the_counts_of_the_zones_it_is_between() {
    let (exiled, given) = (spell_legs::EXILE_FROM_GRAVEYARD, leg::SACRIFICE);
    let [exiled, given] = [exiled, given].map(|k| row(k).changes());
    let (field, yard) = (asks(cond::CONTROLS_AT_LEAST), asks(cond::YARD_AT_LEAST));
    assert!(!field.meets(exiled) && yard.meets(exiled));
    assert!(field.meets(given) && yard.meets(given));
    for of in [field, yard] {
        assert!(!of.meets(TAPS));
        assert!(!of.meets(row(leg::LIFE).changes()));
    }
}

/// CR 118.3, 400.3: a cost taps nothing of another player, and brings to their hand only a permanent.
#[test]
fn a_condition_of_another_player_feels_only_what_leaves_the_battlefield() {
    let hand = |theirs| cond::touch(cond::HAND_AT_LEAST, 0, None, theirs);
    let cast = Touch::at(zone_bit::HAND | zone_bit::STACK);
    assert!(hand(false).meets(cast) && !hand(true).meets(cast));
    assert!(hand(true).meets(row(leg::SACRIFICE).changes()));
    // CR 402.3: "more cards in hand than each opponent" asks the hand of the one who pays too.
    let most = |theirs| cond::touch(cond::HAND_AT_LEAST, cond::MORE_THAN_EACH_OPPONENT, None, theirs);
    assert!(most(false).meets(cast) && most(true).meets(cast));
    // CR 105.1: so does "the most common color among all permanents", of whatever leaves.
    let colour = |theirs| cond::touch(cond::COLOURS_AMONG, 4, None, theirs);
    for of in [colour(false), colour(true)] {
        assert!(of.meets(row(leg::SACRIFICE).changes()) && !of.meets(TAPS));
    }
    let untapped = |theirs| cond::touch(cond::SOURCE_UNTAPPED, 0, None, theirs);
    assert!(untapped(false).meets(TAPS) && !untapped(true).meets(TAPS));
}

/// CR 611.3a: a tree feels what any of its conditions feels, and one asked of some player is about the
/// one who pays too.
#[test]
fn a_tree_looks_at_what_each_of_its_conditions_looks_at() {
    let leaf = |code| Leaf {
        code,
        arg: (0, 1),
        filter: None,
    };
    let leaves = [leaf(cond::LIFE_AT_LEAST), leaf(cond::HAND_AT_LEAST)];
    let both = Tree::new(&[Node::All(2), Node::Leaf(0), Node::Leaf(1)]).unwrap();
    let c = Compound {
        tree: &both,
        leaves: &leaves,
    };
    let (life, cast) = (Touch::of(facet::LIFE), Touch::at(zone_bit::HAND));
    assert!(c.touch(false).meets(life) && c.touch(false).meets(cast));
    assert!(!c.touch(true).meets(cast));
    let some = Tree::new(&[Node::SomePlayer(Group::Opponents), Node::Leaf(0)]).unwrap();
    let c = Compound {
        tree: &some,
        leaves: &leaves[1..],
    };
    assert!(c.touch(true).meets(cast));
}

/// CR 119.4, 400.3: what one player pays with is that player's life, hand and graveyard.
#[test]
fn a_tree_that_asks_opponents_does_not_look_at_its_own_player() {
    let leaves = [cond::LIFE_AT_LEAST, cond::HAND_AT_LEAST].map(|code| Leaf {
        code,
        arg: (0, 1),
        filter: None,
    });
    let group = [
        Node::All(2),
        Node::SomePlayer(Group::Opponents),
        Node::Leaf(0),
        Node::Leaf(1),
    ];
    let tree = Tree::new(&group).unwrap();
    let asked: Vec<_> = tree.asked().collect();
    assert_eq!(asked, [(0, Some(Group::Opponents)), (1, None)]);
    let c = Compound {
        tree: &tree,
        leaves: &leaves,
    };
    let (mine, others) = (Touch::of(facet::LIFE), Touch::of(OTHERS_LIFE));
    assert!(!c.touch(false).meets(mine) && c.touch(false).meets(others));
    assert!(c.touch(true).meets(mine) && c.touch(true).meets(others));
    assert!(c.touch(false).meets(Touch::at(zone_bit::HAND)));
}

/// CR 611.3a: whose turn it is stays while a cost is paid, so beside it a test of the source is one of it alone.
#[test]
fn whose_turn_it_is_makes_no_condition_one_of_others() {
    let leaf = |code, filter| Leaf {
        code,
        arg: (0, 0),
        filter,
    };
    let tree = Tree::new(&[Node::All(2), Node::Leaf(0), Node::Leaf(1)]).unwrap();
    let alone = |other| {
        let mine = leaf(cond::SOURCE_MATCHES, Some(one(atom::SUBTYPE, 3)));
        let leaves = [mine, leaf(other, None)];
        Compound {
            tree: &tree,
            leaves: &leaves,
        }
        .of_itself()
    };
    assert!(alone(cond::DURING_YOUR_TURN));
    assert!(!alone(cond::LIFE_AT_LEAST));
}

/// CR 604.3, 613.4: a size can hang on whatever an effect counts for it; what an object is does not.
#[test]
fn a_test_of_a_size_feels_all_but_a_tap() {
    let strong = one(atom::POWER, 3);
    for step in [
        Touch::of(facet::LIFE),
        Touch::of(facet::COUNTERS),
        Touch::leaves(zone_bit::GRAVEYARD),
    ] {
        assert!(strong.moved_by(step), "{step:?}");
        assert!(!one(atom::SUBTYPE, 3).moved_by(step), "{step:?}");
    }
    assert!(!strong.moved_by(TAPS));
    assert!(strong.touch(zone_bit::BATTLEFIELD).facets & SIZE != 0 && !strong.of_itself());
    assert!(one(atom::SUBTYPE, 3).of_itself());
}

/// CR 601.2i, 119.3: no payment casts a spell; life paid is life lost. What a watch counts is unknown here.
#[test]
fn a_count_of_this_turn_feels_what_it_counts() {
    let life = row(leg::LIFE).changes();
    assert!(tally::touch(tally::LIFE_LOST).meets(life));
    assert!(!tally::touch(tally::CASTS).meets(life.and(TAPS)));
    assert!(!tally::touch(tally::CASTS).meets(Touch::leaves(zone_bit::ALL)));
    assert!(tally::touch(tally::WATCH_FROM).meets(TAPS));
}

/// CR 500.1, 601.2h: what is kept of an earlier turn is written as a turn begins, so no payment moves it.
#[test]
fn a_count_of_an_earlier_turn_feels_no_step_of_a_payment() {
    for id in tally::KEPT_FROM..tally::IDS as u16 {
        for step in [TAPS, Touch::HURTS, Touch::COUNTS, Touch::leaves(zone_bit::ALL)] {
            assert!(!tally::touch(id).meets(step), "id {id}, {step:?}");
            assert!(!tally::touch(id | tally::EVERY_SEAT).meets(step), "id {id}, {step:?}");
        }
    }
}

/// CR 508.1, 404.1: the marks of a turn's attackers are written as it ends, so no payment moves them. A card
/// that a payment puts into a graveyard is one more that was discarded or milled this turn, and no other
/// card's way there changes.
#[test]
fn the_marks_of_a_turn_feel_what_can_write_them() {
    let (attacked, arrived) = (one(atom::ATTACKED_LAST_TURN, 0), one(atom::ARRIVED_THIS_TURN, 7));
    for step in [TAPS, Touch::HURTS, Touch::COUNTS, Touch::leaves(zone_bit::HAND)] {
        assert!(!attacked.moved_by(step) && !arrived.moved_by(step), "{step:?}");
    }
    let yard = arrived.touch(zone_bit::GRAVEYARD);
    assert!(yard.meets(Touch::leaves(zone_bit::HAND)) && !yard.meets(TAPS));
}

/// "Only your opponents may activate this" asks who controls the source, which the end of an effect can
/// change (CR 602.2, 611.3b); "only during your turn" asks nothing that a payment moves (CR 102.1).
#[test]
fn who_controls_the_source_is_no_question_of_the_turn() {
    let of = |n| {
        let l = Leg {
            kind: leg::REQUIRES_CONTROL,
            n,
            filter: Filter::ANY,
        };
        l.touch()
    };
    assert_eq!(of(leg::YOUR_TURN), Touch::NONE);
    let whose = of(leg::YOUR_TURN | spell_legs::NOT_CONTROLLER);
    assert!(whose.meets(Touch::leaves(zone_bit::BATTLEFIELD)));
    assert!(!whose.meets(TAPS));
}
