//! Compiling an activation condition (`Limits.cond`, CR 602.5b) to one
//! `gx_prog::spell::leg::REQUIRES_CONTROL` leg in `gx_compile::layout`: the
//! count, the filter, no leg when the ability has no condition, and a refusal
//! for a subtype the program's table does not name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, Prop};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{Filter as ProgFilter, atom};
use gx_prog::spell::leg;

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn card(cond: Option<ActCond>) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                cond,
                ..Limits::default()
            },
            body: body(),
        }],
        ..Card::default()
    }
}

/// "Activate only if you control a creature with power 4 or greater" compiles
/// to one `REQUIRES_CONTROL` leg with the count and the power atom.
#[test]
fn a_condition_compiles_to_one_requires_control_leg() {
    let cond = ActCond::Controls {
        n: 1,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        ]),
    };
    let row = compile(&card(Some(cond)), &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    let legs = &row.abilities[0].legs;
    assert_eq!(legs.len(), 1, "one leg, the restriction");
    assert_eq!(legs[0].kind, leg::REQUIRES_CONTROL);
    assert_eq!(legs[0].n, 1);
    assert_ne!(legs[0].filter, ProgFilter::ANY);
    assert!(
        (0..usize::from(legs[0].filter.atoms_n))
            .any(|i| legs[0].filter.atoms[i].kind == atom::POWER),
        "the power atom compiled"
    );
}

/// A condition with no entry gets no leg at all.
#[test]
fn no_condition_compiles_to_no_leg() {
    let row = compile(&card(None), &Subtypes::default()).expect("compiles");
    assert!(
        row.abilities[0].legs.is_empty(),
        "no leg without a condition"
    );
}

/// CR 602.5b, 102.1, 404.1, 402.1: "only during your turn" and "N cards in
/// your graveyard / hand" are `REQUIRES_CONTROL` legs whose `n` carries the
/// mode bits and the count.
#[test]
fn turn_and_card_counts_compile_to_mode_bits() {
    use gx_ir::filter::Zone;
    let n_of = |cond: ActCond| {
        let row = compile(&card(Some(cond)), &Subtypes::default()).expect("compiles");
        let l = &row.abilities[0].legs[0];
        assert_eq!(l.kind, leg::REQUIRES_CONTROL);
        l.n
    };
    assert_eq!(n_of(ActCond::YourTurn), leg::YOUR_TURN);
    assert_eq!(n_of(ActCond::YourUpkeep), leg::YOUR_TURN | leg::YOUR_UPKEEP);
    let theirs = ActCond::Not(Box::new(ActCond::YourTurn));
    assert_eq!(n_of(theirs), leg::YOUR_TURN | leg::NOT_YOURS);
    let yard = ActCond::CardsIn {
        zone: Zone::Graveyard,
        n: 7,
        exact: false,
    };
    assert_eq!(n_of(yard), leg::CARDS_IN | 7);
    let hand = ActCond::CardsIn {
        zone: Zone::Hand,
        n: 0,
        exact: true,
    };
    assert_eq!(n_of(hand), leg::CARDS_IN | leg::IN_HAND | leg::EXACT);
}

/// CR 602.5b, 109.5, 205.3: a union of subtypes ("a Forest or an Island")
/// compiles to one leg, with a single subtype-set atom.
#[test]
fn a_union_of_subtypes_compiles_to_one_leg() {
    let cond = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::Subtype("Forest".into()),
            Filter::Subtype("Island".into()),
        ]),
    };
    let row = compile(&card(Some(cond)), &Subtypes::default()).expect("compiles");
    let l = &row.abilities[0].legs[0];
    assert_eq!(l.kind, leg::REQUIRES_CONTROL);
    assert_eq!(l.n, 1);
    assert_ne!(l.filter, ProgFilter::ANY);
}

/// A union across kinds (a card type or a power test) and a colour union:
/// each either compiles to a leg or refuses by name; never a silent drop.
#[test]
fn a_union_across_kinds_compiles_or_refuses_by_name() {
    let power = Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4));
    for f in [
        Filter::AnyOf(vec![Filter::Type(CardType::Artifact), power]),
        Filter::AnyOf(vec![
            Filter::Colour(gx_ir::filter::Colour::R),
            Filter::Colour(gx_ir::filter::Colour::G),
        ]),
    ] {
        let cond = ActCond::Controls { n: 1, filter: f };
        match compile(&card(Some(cond)), &Subtypes::default()) {
            Ok(row) => assert_eq!(row.abilities[0].legs[0].kind, leg::REQUIRES_CONTROL),
            Err(e) => panic!("refused: {e}"),
        }
    }
}

/// CR 602.5b, 105.2, 109.5: a colour count and a union of coloured creatures
/// each compile to one `REQUIRES_CONTROL` leg with the expected clause count.
#[test]
fn a_colour_and_coloured_union_compile_to_one_leg() {
    use gx_ir::filter::Colour;
    let two_red = ActCond::Controls {
        n: 2,
        filter: Filter::Colour(Colour::R),
    };
    let row = compile(&card(Some(two_red)), &Subtypes::default()).expect("compiles");
    let l = &row.abilities[0].legs[0];
    assert_eq!(l.kind, leg::REQUIRES_CONTROL);
    assert_eq!(l.n, 2);
    assert_eq!(l.filter.n, 1);

    let rg_creatures = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::AllOf(vec![
                Filter::Colour(Colour::R),
                Filter::Type(CardType::Creature),
            ]),
            Filter::AllOf(vec![
                Filter::Colour(Colour::G),
                Filter::Type(CardType::Creature),
            ]),
        ]),
    };
    let row = compile(&card(Some(rg_creatures)), &Subtypes::default()).expect("compiles");
    let l = &row.abilities[0].legs[0];
    assert_eq!(l.kind, leg::REQUIRES_CONTROL);
    assert_eq!(l.n, 1);
    assert_eq!(l.filter.n, 2);
}

/// CR 602.5b, 208.1, 404.1: a total power, a count of different powers and a
/// filtered graveyard count each compile to one never-paid leg of their own.
#[test]
fn a_total_or_graveyard_condition_compiles_to_its_leg() {
    use gx_prog::spell_legs as k;
    let creature = Filter::Type(CardType::Creature);
    for (cond, kind, n) in [
        (
            ActCond::TotalPower {
                n: 8,
                filter: creature.clone(),
            },
            k::REQUIRES_POWER_SUM,
            8,
        ),
        (
            ActCond::TotalPower {
                n: 300,
                filter: creature.clone(),
            },
            k::REQUIRES_POWER_SUM,
            300,
        ),
        (
            ActCond::DifferentPowers {
                n: 3,
                filter: creature.clone(),
            },
            k::REQUIRES_POWERS,
            3,
        ),
        (
            ActCond::YardWhere {
                n: 1,
                filter: Filter::Subtype("Elf".into()),
            },
            k::REQUIRES_YARD,
            1,
        ),
    ] {
        let st = Subtypes::default();
        let row = compile(&card(Some(cond.clone())), &st);
        let Ok(row) = row else {
            // A subtype the empty table does not name refuses by name.
            assert!(matches!(cond, ActCond::YardWhere { .. }));
            continue;
        };
        let l = &row.abilities[0].legs[0];
        assert_eq!((l.kind, l.n), (kind, n), "{cond:?}");
        assert_ne!(l.filter, ProgFilter::ANY);
    }
}

/// "Activate only if this entered this turn or you control a basic land"
/// (CR 602.5b) compiles to one `REQUIRES_CONTROL` count of one permanent whose
/// filter holds the source atom and the entered-this-turn atom of the source's
/// arm.
#[test]
fn a_union_with_the_source_compiles_to_one_count() {
    use gx_ir::filter::{ObjRef, Supertype};
    let cond = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::AllOf(vec![
                Filter::SameObject(ObjRef::Source),
                Filter::EnteredThisTurn,
            ]),
            Filter::AllOf(vec![
                Filter::Supertype(Supertype::Basic),
                Filter::Type(CardType::Land),
            ]),
        ]),
    };
    let row = compile(&card(Some(cond)), &Subtypes::default()).expect("compiles");
    let l = &row.abilities[0].legs;
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].kind, l[0].n), (leg::REQUIRES_CONTROL, 1));
    let f = &l[0].filter;
    let has = |k: u8| f.atoms[..usize::from(f.atoms_n)].iter().any(|a| a.kind == k);
    assert!(has(atom::SOURCE) && has(atom::FACT), "{f:?}");
}

/// Delirium (CR 602.5b, 205.2a) compiles to one graveyard leg with the
/// type-count bit and the count, over every card.
#[test]
fn delirium_compiles_to_a_yard_type_leg() {
    use gx_prog::spell_legs as k;
    let row = compile(&card(Some(ActCond::YardTypes {
            prop: gx_ir::arith::DistinctProp::CardTypes,
            n: 4,
        })), &Subtypes::default()).expect("compiles");
    let l = &row.abilities[0].legs;
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].kind, l[0].n), (k::REQUIRES_YARD, k::YARD_TYPES | 4));
    assert_eq!(l[0].filter, ProgFilter::ANY);
}

/// "Activate no more than three times each turn" compiles to one
/// `MAX_PER_TURN` leg with the count, and a count of 0 or 9 refuses.
#[test]
fn a_max_per_turn_condition_compiles_to_one_leg() {
    let row = compile(&card(Some(ActCond::MaxPerTurn(3))), &Subtypes::default()).expect("compiles");
    let l = &row.abilities[0].legs;
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].kind, l[0].n), (gx_prog::spell_legs::MAX_PER_TURN, 3));
    for n in [0, 9] {
        assert!(compile(&card(Some(ActCond::MaxPerTurn(n))), &Subtypes::default()).is_err());
    }
}

/// "Activate only if enchanted permanent is untapped" and "tap enchanted
/// creature" compile to a source-test leg with the host bit and a `TAP_HOST`
/// leg (CR 602.5, 701.26a).
#[test]
fn a_host_condition_and_a_host_tap_compile_to_their_legs() {
    let mut c = card(Some(ActCond::HostUntapped));
    if let Ability::Activated { cost, .. } = &mut c.abilities[0] {
        cost.parts = vec![CostPart::TapHost];
    }
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    let legs = &row.abilities[0].legs;
    assert!(legs.iter().any(|l| l.kind == leg::REQUIRES_CONTROL
        && l.n == leg::SOURCE_MATCHES | leg::HOST_UNTAPPED));
    assert!(
        legs.iter()
            .any(|l| l.kind == gx_prog::spell_legs::TAP_HOST)
    );
}

/// "Activate only if there are three or more brick counters on this", "only
/// if this is attacking or blocking" and "only if this doesn't have defender"
/// (CR 602.5b, 122.1, 506.4) compile to one source-test leg whose filter
/// holds the test: a counters atom, or a status or keyword test (no `ANY`).
#[test]
fn a_source_test_of_counters_combat_or_a_missing_keyword_compiles() {
    let counters = Filter::Counters {
        kind: gx_ir::effect::Counter::Bait,
        cmp: Cmp::Ge,
        value: Value::Fixed(3),
    };
    let row = compile(
        &card(Some(ActCond::SourceMatches(counters))),
        &Subtypes::default(),
    )
    .expect("compiles");
    let l = &row.abilities[0].legs[0];
    assert_eq!((l.kind, l.n), (leg::REQUIRES_CONTROL, leg::SOURCE_MATCHES));
    assert!(
        (0..usize::from(l.filter.atoms_n)).any(|i| l.filter.atoms[i].kind == atom::COUNTERS),
        "the counters atom compiled"
    );
    for f in [
        Filter::AnyOf(vec![Filter::Attacking, Filter::Blocking]),
        Filter::Not(Box::new(Filter::Keyword(
            gx_ir::keyword::Keyword::Defender,
        ))),
    ] {
        let row = compile(
            &card(Some(ActCond::SourceMatches(f.clone()))),
            &Subtypes::default(),
        )
        .expect("compiles");
        let l = &row.abilities[0].legs[0];
        assert_eq!((l.kind, l.n), (leg::REQUIRES_CONTROL, leg::SOURCE_MATCHES), "{f:?}");
        assert_ne!(l.filter, ProgFilter::ANY, "{f:?}");
    }
}

/// CR 602.5b, 102.2: an opponent condition compiles to one
/// `REQUIRES_OPPONENT` leg carrying the activator's own test of it: poison
/// counters (`OPP_POISON`), a this-turn tally (`ACT_HISTORY`), the turn
/// (`YOUR_TURN`), the graveyard's cards (`CARDS_IN`) or a count of permanents.
/// A form the leg does not read refuses by name.
#[test]
fn an_opponent_condition_compiles_to_one_opponent_leg() {
    use gx_ir::arith::History;
    use gx_ir::effect::Counter;
    use gx_ir::filter::{PlayerRef, Relation, Zone};
    use gx_ir::flow::Cond;
    use gx_prog::spell::tally;
    use gx_prog::spell_legs as k;
    let lands = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Controller(Relation::You),
        Filter::Type(CardType::Land),
    ]);
    let yard = Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), Filter::Owner(Relation::You)]);
    for (cond, n) in [
        (Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Value::Fixed(3)), k::OPP_POISON | 3),
        (
            Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Value::Fixed(1)),
            tally::ACT_HISTORY | 1,
        ),
        (
            Cond::Not(Box::new(Cond::ActivePlayerIs(PlayerRef::You))),
            leg::YOUR_TURN,
        ),
        (Cond::OpponentCount(yard, Cmp::Ge, Value::Fixed(8)), leg::CARDS_IN | 8),
        (Cond::OpponentCount(lands, Cmp::Ge, Value::Fixed(4)), 4),
    ] {
        let row = compile(&card(Some(ActCond::Opponent(cond.clone()))), &Subtypes::default())
            .expect("compiles");
        let legs = &row.abilities[0].legs;
        assert_eq!(legs.len(), 1, "{cond:?}");
        assert_eq!((legs[0].kind, legs[0].n), (k::REQUIRES_OPPONENT, n), "{cond:?}");
    }
    for cond in [
        Cond::OpponentCounters(Counter::Poison, Cmp::Le, Value::Fixed(3)),
        Cond::ActivePlayerIs(PlayerRef::You),
        Cond::OpponentCount(Filter::Type(CardType::Land), Cmp::Ge, Value::Fixed(4)),
    ] {
        assert_eq!(
            compile(&card(Some(ActCond::Opponent(cond))), &Subtypes::default()).err(),
            Some("engine:activation opponent condition".into())
        );
    }
    // CR 800.4i: an opponent who left is asked too, so only for what one did, never for what none did.
    let none = Cond::OpponentHistory(History::LifeLost, Cmp::Eq, Value::Fixed(0));
    assert_eq!(
        compile(&card(Some(ActCond::Opponent(none))), &Subtypes::default()).err(),
        Some("engine:m1p history of those who did not".into())
    );
}
