//! CR 601.2f, 118.7: a spell's own reduction under a condition that counts
//! permanents on the battlefield ("this spell costs {1} less to cast if you
//! control a Wizard") compiles to one counted `PER_TYPE` record with
//! `AT_LEAST`; an alternative cost under the same condition (CR 118.9)
//! compiles to its `ALTERNATIVE` record with `AT_LEAST` and the count; another
//! rule, condition or count is refused by name. The release cards `fe1556cc`
//! and `6cf50e21` (FDN) lower to `Casting::If` and compile so. Skips, saying
//! so, when the release is absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::Body;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, SetProp, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::flag;
use gx_prog::spell::{GENERIC, cond};

/// The `{B}` lane of `Pips` (W U B R G C S generic).
const B: usize = 2;

fn count(filter: Filter) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }))
}

fn yours(f: Filter) -> Filter {
    Filter::AllOf(vec![
        Filter::AllOf(vec![Filter::Permanent, f]),
        Filter::Controller(Relation::You),
    ])
}

fn at_least(v: Value, n: i32) -> Cond {
    Cond::Compare(v, Cmp::Ge, Value::Fixed(n))
}

fn compiled(cond: Cond, rule: Casting) -> Result<layout::Row, String> {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::If(Box::new(cond), Box::new(rule)))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn one_less() -> Casting {
    Casting::ReduceSelf(vec![(None, 1)])
}

/// CR 601.2f: a condition of a cost does not read a set to share a colour with, whoever's
/// permanents it counts, and refuses by that name.
#[test]
fn a_cost_condition_that_shares_a_colour_with_a_set_refuses_by_name() {
    let set = || ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let shares = || Filter::SharesWithSet(SetProp::Colours, Box::new(set()));
    let theirs = Filter::AllOf(vec![
        shares(),
        Filter::Zone(Zone::Battlefield),
        Filter::Controller(Relation::You),
    ]);
    for cond in [
        at_least(count(yours(shares())), 1),
        Cond::OpponentCount(theirs, Cmp::Ge, Value::Fixed(1)),
    ] {
        assert_eq!(
            compiled(cond, one_less()).err().as_deref(),
            Some("engine:filter shares with a set")
        );
    }
}

#[test]
fn you_control_a_card_type_is_one_at_least_record() {
    let cond = at_least(count(yours(Filter::Type(CardType::Artifact))), 2);
    let row = compiled(cond, one_less()).expect("compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("one casting record, got {}", row.casting.records.len());
    };
    assert_eq!(rec.flags, flag::REDUCE | flag::PER_TYPE | flag::AT_LEAST);
    assert_eq!(
        (rec.per_types, rec.subtype, rec.at_least),
        (types::ARTIFACT, 0, 2)
    );
    assert_eq!(rec.pips[GENERIC], 1);
}

#[test]
fn every_controllers_permanents_count_with_any_controller() {
    let f = Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]);
    let row = compiled(at_least(count(f), 13), one_less()).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(
        rec.flags,
        flag::REDUCE | flag::PER_TYPE | flag::AT_LEAST | flag::ANY_CONTROLLER
    );
    assert_eq!((rec.per_types, rec.at_least), (types::CREATURE, 13));
}

#[test]
fn a_subtype_counts_by_its_id() {
    let cond = at_least(count(yours(Filter::Subtype("Wizard".into()))), 1);
    let row = compiled(cond, one_less()).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(rec.per_types, 0);
    assert_ne!(rec.subtype, 0);
    assert_eq!(rec.at_least, 1);
}

/// CR 601.2f, 118.7a: "if there are N or more creature cards in your
/// graveyard" is a `FROM_YARD` `AT_LEAST` record of the caster's own yard.
#[test]
fn own_graveyard_count_is_a_from_yard_at_least_record() {
    let yard = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Type(CardType::Creature),
    }));
    let row = compiled(at_least(yard, 4), one_less()).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(
        rec.flags,
        flag::REDUCE | flag::PER_TYPE | flag::AT_LEAST | flag::FROM_YARD
    );
    assert_eq!(
        (rec.per_types, rec.subtype, rec.at_least),
        (types::CREATURE, 0, 4)
    );
}

/// CR 601.2f, 102.2: one opponent's count as the cost is fixed is no counted
/// record (they count the caster's, or every controller's): a plain reduction
/// with the condition beside it.
#[test]
fn one_opponents_count_is_a_condition_beside_the_record() {
    let lands = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Type(CardType::Land),
    ]);
    let k = Cond::OpponentCount(lands, Cmp::Ge, Value::Fixed(7));
    let casting = compiled(k, one_less()).expect("compiles").casting;
    assert_eq!(casting.records[0].flags, flag::REDUCE);
    let [(0, c)] = casting.conds.as_slice() else {
        panic!("{:?}", casting.conds);
    };
    assert_eq!((c.kind, c.value), (cond::OPP_COUNT, 7));
}

#[test]
fn other_shapes_are_refused_by_name() {
    let wizard = || at_least(count(yours(Filter::Subtype("Wizard".into()))), 1);
    assert_eq!(
        compiled(wizard(), Casting::Convoke).err().as_deref(),
        Some("engine:conditional cast cost rule")
    );
    // "You control no Wizard" is a count below one, asked as the cost is fixed.
    let not = Cond::Not(Box::new(wizard()));
    let casting = compiled(not, one_less()).expect("compiles").casting;
    let [(0, c)] = casting.conds.as_slice() else {
        panic!("{:?}", casting.conds);
    };
    assert_eq!((c.kind, c.value), (cond::COUNT, 1));
    let zero = at_least(count(yours(Filter::Subtype("Wizard".into()))), 0);
    assert_eq!(
        compiled(zero, one_less()).err().as_deref(),
        Some("engine:conditional cast cost condition")
    );
    let yard = |players, filter| {
        Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Graveyard,
            players,
            filter,
        }))
    };
    let own = Some(PlayerSet::One(PlayerRef::You));
    // A subtype, another player's and every graveyard have no counted record:
    // the condition is asked beside a plain reduction.
    for v in [
        yard(own, Filter::Subtype("Wizard".into())),
        yard(None, Filter::Type(CardType::Instant)),
        yard(
            Some(PlayerSet::Opponents(PlayerRef::You)),
            Filter::Type(CardType::Instant),
        ),
    ] {
        let casting = compiled(at_least(v, 1), one_less())
            .expect("compiles")
            .casting;
        assert_eq!(casting.records[0].flags, flag::REDUCE);
        assert_eq!(casting.conds[0].1.kind, cond::COUNT);
    }
    // The same beside an alternative cost, and for a count of another zone.
    let hand = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Hand,
        players: None,
        filter: Filter::Type(CardType::Creature),
    }));
    for (v, rule) in [
        (yard(own, Filter::Type(CardType::Instant)), pay_black()),
        (hand, one_less()),
    ] {
        let casting = compiled(at_least(v, 1), rule).expect("compiles").casting;
        assert_eq!(casting.conds[0].1.kind, cond::COUNT);
    }
}

/// An opponent's, a negated, an attacking and a two-type count keep the
/// compiled filter (CR 601.2f, 118.7a): no type mask, no subtype, the filter
/// in `alt.filter`, the caster as "you".
#[test]
fn a_multi_clause_battlefield_count_keeps_its_filter() {
    let theirs = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ]);
    let not_land = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Not(Box::new(Filter::Type(CardType::Land))),
        Filter::Controller(Relation::You),
    ]);
    let attacking = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Attacking,
        Filter::Controller(Relation::You),
    ]);
    let two_types = yours(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Subtype("Wizard".into()),
    ]));
    for f in [theirs, not_land, attacking, two_types] {
        let row = compiled(at_least(count(f), 3), one_less()).expect("compiles");
        let [rec] = row.casting.records.as_slice() else {
            panic!("one casting record, got {}", row.casting.records.len());
        };
        assert_eq!(
            rec.flags,
            flag::REDUCE | flag::PER_TYPE | flag::AT_LEAST | flag::ANY_CONTROLLER
        );
        assert_eq!((rec.per_types, rec.subtype, rec.at_least), (0, 0, 3));
        assert!(rec.filtered() && rec.counted() && !rec.from_yard());
    }
}

/// A filtered count under an alternative cost of mana alone keeps its filter
/// in `alt.filter` (CR 118.9, 601.2b, 118.7a): the record is the alternative
/// cost with `AT_LEAST`, no type mask, no subtype.
#[test]
fn a_filtered_count_under_an_alternative_cost_keeps_its_filter() {
    let attacking = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Attacking,
    ]);
    let row = compiled(at_least(count(attacking), 3), pay_black()).expect("compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("one casting record, got {}", row.casting.records.len());
    };
    assert_eq!(
        rec.flags,
        flag::ALTERNATIVE | flag::AT_LEAST | flag::ANY_CONTROLLER
    );
    assert_eq!((rec.per_types, rec.subtype, rec.at_least), (0, 0, 3));
    assert_eq!((rec.pips[B], rec.alt.kind), (1, 0));
    assert!(rec.filtered() && rec.alternative());
}

/// An alternative cost with a leg of its own would share the record's filter,
/// so it keeps refusing.
#[test]
fn a_filtered_count_under_an_alternative_cost_with_a_leg_is_refused() {
    let theirs = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ]);
    let leg = Casting::AlternativeCost(Box::new(Cost {
        parts: vec![CostPart::Tap],
    }));
    let r = compiled(at_least(count(theirs), 3), leg).err();
    assert!(r.is_some(), "a leg with the count's filter refuses");
}

/// "You may pay {B} rather than pay this spell's mana cost".
fn pay_black() -> Casting {
    let b = ManaCost {
        pips: [0, 0, 1, 0, 0, 0],
        ..ManaCost::default()
    };
    Casting::AlternativeCost(Box::new(Cost {
        parts: vec![CostPart::Mana(b)],
    }))
}

#[test]
fn an_alternative_cost_under_a_count_is_one_alternative_at_least_record() {
    let f = Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]);
    let row = compiled(at_least(count(f), 13), pay_black()).expect("compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("one casting record, got {}", row.casting.records.len());
    };
    assert_eq!(
        rec.flags,
        flag::ALTERNATIVE | flag::AT_LEAST | flag::ANY_CONTROLLER
    );
    assert_eq!((rec.per_types, rec.at_least), (types::CREATURE, 13));
    assert_eq!((rec.pips[B], rec.pips[GENERIC]), (1, 0));
    assert!(
        !rec.counted() && !rec.reduces(),
        "never read as a reduction"
    );
}

#[test]
fn a_second_alternative_cost_is_refused() {
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![
            Ability::Casting(Box::new(pay_black())),
            Ability::Casting(Box::new(Casting::If(
                Box::new(at_least(count(yours(Filter::Subtype("Wizard".into()))), 1)),
                Box::new(pay_black()),
            ))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&card, &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:alternative cost")
    );
}

/// The release card `6cf50e21` (FDN): "you may pay {B} rather than pay this
/// spell's mana cost if there are thirteen or more creatures on the
/// battlefield" lowers to `Casting::If` and compiles to an alternative-cost
/// record with `AT_LEAST`.
#[test]
fn the_release_conditional_alternative_cost_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost-changes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("6cf50e21"))
        .expect("the card lowers");
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.alternative())
        .expect("an alternative-cost record");
    assert!(rec.at_least() && rec.any_controller());
    assert_eq!((rec.at_least, rec.per_types), (13, types::CREATURE));
    assert_eq!((rec.pips[B], rec.pips[GENERIC]), (1, 0));
}

/// The release card `fe1556cc` (FDN): "costs {1} less to cast if you control
/// a Wizard" lowers to `Casting::If` and compiles to an `AT_LEAST` record.
#[test]
fn the_release_wizard_reduction_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost-changes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("fe1556cc"))
        .expect("the card lowers");
    assert!(
        l.card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::If(..)))),
        "no conditional casting ability"
    );
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.at_least())
        .expect("an AT_LEAST record");
    assert_eq!((rec.at_least, rec.pips[GENERIC]), (1, 1));
    assert!(rec.subtype != 0 && !rec.any_controller());
}

/// A reduction read from target 0 (CR 601.2c, 601.2f) on a spell with no
/// target slot is refused by name: no target would be read.
#[test]
fn a_target_reduction_without_one_target_is_refused() {
    let tapped = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Tapped]);
    let cond = Cond::Is(gx_ir::filter::ObjRef::Target(0), tapped);
    let e = compiled(cond, one_less()).expect_err("no target slot");
    assert_eq!(e, "engine:targets match slots");
}

/// The release card `d96141af` (FDN): "costs {3} less to cast if it targets
/// a tapped creature" compiles to a `TARGETS_MATCH` reduction of {3}
/// (CR 601.2c, 601.2f); with a second target slot the face is refused.
#[test]
fn the_release_target_reduction_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost-changes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("d96141af"))
        .expect("the card lowers");
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.targets_match())
        .expect("a TARGETS_MATCH record");
    assert_eq!(rec.flags, flag::REDUCE | flag::TARGETS_MATCH);
    assert_eq!(rec.pips[GENERIC], 3);
    assert!(!rec.alt.filter.is_any());
    let mut two = l.card.clone();
    for a in &mut two.abilities {
        if let Ability::Spell(b) = a {
            let t = b.targets[0].clone();
            b.targets.push(t);
        }
    }
    let e = layout::compile(&two, &Subtypes::default()).expect_err("two target slots");
    assert_eq!(e, "engine:targets match slots");
}

fn history(p: PlayerSet, h: gx_ir::arith::History) -> Value {
    Value::Expr(Box::new(gx_ir::arith::Expr::TurnHistory(p, h)))
}

/// CR 601.2f, 118.7: a reduction while the caster's this-turn tally reaches N
/// is one `REDUCE | AT_LEAST | TALLY` record naming the tally.
#[test]
fn a_reduction_under_your_tally_is_a_tally_record() {
    use gx_ir::arith::History;
    let you = PlayerSet::One(PlayerRef::You);
    let row =
        compiled(at_least(history(you, History::LifeGained), 3), one_less()).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(rec.flags, flag::REDUCE | flag::AT_LEAST | flag::TALLY);
    assert_eq!(
        (rec.subtype, rec.at_least),
        (gx_prog::spell::tally::LIFE_GAINED, 3)
    );
}

/// CR 700.4: "a creature died" sums every seat; an opponent's tally
/// is the one some living opponent reached.
#[test]
fn a_reduction_under_every_seat_or_an_opponents_tally_names_it() {
    use gx_ir::arith::History;
    use gx_prog::spell::tally;
    let all = history(PlayerSet::All, History::CreaturesDied);
    let rec = compiled(at_least(all, 1), one_less())
        .expect("compiles")
        .casting
        .records[0];
    assert_eq!(rec.subtype, tally::CREATURES_DIED | tally::EVERY_SEAT);
    let opp = Cond::OpponentHistory(History::SpellsCast, Cmp::Ge, Value::Fixed(2));
    let rec = compiled(opp, one_less()).expect("compiles").casting.records[0];
    assert_eq!(rec.subtype, tally::CASTS | tally::ANY_OPPONENT);
    assert_eq!(rec.flags, flag::REDUCE | flag::AT_LEAST | flag::TALLY);
}

/// CR 601.2f, 500.4: a tally `act` writes only for a program that reads it stands in the
/// condition beside the record, and the card's row says that it compares it, so the program has
/// it written.
#[test]
fn a_tally_beside_a_record_is_written_for_its_program() {
    use gx_ir::arith::History;
    use gx_prog::spell::tally;
    let own = history(PlayerSet::One(PlayerRef::You), History::Descended);
    let row = compiled(at_least(own, 1), one_less()).expect("compiles");
    let [(_, c)] = row.casting.conds.as_slice() else {
        panic!("one condition, got {}", row.casting.conds.len());
    };
    assert_eq!(c.tally_id(), Some(tally::DESCENDED));
    assert_eq!(row.tally_clamp().of(usize::from(tally::DESCENDED)), 2);
}

/// A zero count, an every-seat sum under an alternative cost and a tally of no engine path keep
/// refusing by name.
#[test]
fn a_tally_reduction_the_engine_cannot_read_is_refused_by_name() {
    use gx_ir::arith::History;
    let you = || PlayerSet::One(PlayerRef::You);
    let refused =
        |h: Value, n: i32, rule: Casting| compiled(at_least(h, n), rule).map(|_| ()).unwrap_err();
    let cond = "engine:conditional cast cost condition";
    assert_eq!(
        refused(history(you(), History::LifeGained), 0, one_less()),
        cond
    );
    assert_eq!(
        refused(
            history(PlayerSet::All, History::CreaturesDied),
            1,
            pay_black()
        ),
        cond
    );
    assert_eq!(
        refused(history(you(), History::Attacked), 1, one_less()),
        "engine:m1p raid not built"
    );
}

/// CR 601.2f, 118.7: `Casting::If(Cond::All(..), ReduceSelf)` chains
/// `AT_LEAST` records via `flag::AND_NEXT` with zero pips on `0..k-1`.
#[test]
fn conjunctive_conditional_reduction_chains_with_and_next() {
    let sub = Filter::Subtype("Human".into());
    let human = yours(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        sub.clone(),
    ]));
    let non_human = yours(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Not(Box::new(sub)),
    ]));
    let two_less = Casting::ReduceSelf(vec![(None, 2)]);
    let both = Cond::All(vec![
        at_least(count(human.clone()), 1),
        at_least(count(non_human), 1),
    ]);
    let row = compiled(both, two_less.clone()).expect("compiles");
    let [first, second] = row.casting.records.as_slice() else {
        panic!("expected 2 records, got {}", row.casting.records.len());
    };
    assert!(first.and_next() && first.at_least() && first.filtered());
    assert_eq!((first.at_least, first.pips), (1, [0; 8]));
    assert!(!second.and_next() && second.at_least() && second.filtered());
    assert_eq!((second.at_least, second.pips[GENERIC]), (1, 2));

    let too_many = Cond::All(vec![at_least(count(human.clone()), 1); 4]);
    assert_eq!(
        compiled(too_many, two_less.clone()).err().as_deref(),
        Some("engine:casting records")
    );
    let tgt = Cond::Is(gx_ir::filter::ObjRef::Target(0), Filter::Tapped);
    let mixed = Cond::All(vec![at_least(count(human), 1), tgt]);
    assert_eq!(
        compiled(mixed, two_less).err().as_deref(),
        Some("engine:conditional cast cost condition")
    );
}

/// CR 118.3, 118.9, 601.2b, 601.2f, 701.16a: `CostPart::RevealHand` and
/// zero-cards-in-hand casting conditions compile; activated `RevealHand` refuses.
#[test]
fn reveal_hand_and_zero_hand_type_compile() {
    let hand_lands = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Land)]),
    };
    let no_lands = Cond::Compare(Value::Count(Box::new(hand_lands)), Cmp::Eq, Value::Fixed(0));
    let alt = Casting::AlternativeCost(Box::new(Cost {
        parts: vec![CostPart::RevealHand],
    }));
    let rec = compiled(no_lands.clone(), alt)
        .expect("alt")
        .casting
        .records[0];
    assert_eq!(
        rec.flags,
        flag::ALTERNATIVE | flag::AT_LEAST | flag::AT_MOST | flag::FROM_HAND
    );
    assert!(!rec.filtered());
    assert_eq!(
        (rec.at_least, rec.per_types, rec.pips, rec.alt.kind),
        (0, types::LAND, [0; 8], gx_prog::spell_legs::REVEAL_HAND)
    );

    let red = compiled(no_lands, one_less()).expect("red").casting.records[0];
    assert_eq!(
        red.flags,
        flag::REDUCE | flag::PER_TYPE | flag::AT_LEAST | flag::AT_MOST | flag::FROM_HAND
    );
    assert_eq!(
        (red.at_least, red.per_types, red.pips[GENERIC]),
        (0, types::LAND, 1)
    );

    let act = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::RevealHand],
            },
            body: Body::default(),
            limits: gx_ir::ability::Limits::default(),
        }],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&act, &Subtypes::default()).err().as_deref(),
        Some("engine:cost part reveal hand")
    );

    let Some(dir) = ogram::default_dir() else {
        println!("reveal-hand-cost: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == "e36f4649-934d-4e8a-bd5f-39f164ea6937")
        .expect("e36f4649 lowers");
    let row = layout::compile(&l.card, &Subtypes::default()).expect("e36f4649 compiles");
    let r = row
        .casting
        .records
        .iter()
        .find(|r| r.alternative())
        .unwrap();
    assert!(r.at_least() && r.at_most() && r.from_hand());
    assert_eq!(
        (r.at_least, r.per_types, r.pips, r.alt.kind),
        (0, types::LAND, [0; 8], gx_prog::spell_legs::REVEAL_HAND)
    );
}
