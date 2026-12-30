//! Printed `Keyword::Ward(cost)` compiles into `kw::WARD` and the face's ward
//! cost in `row.mech.ward` (CR 702.21a), the cost the engine's ward trigger
//! reads through `Program::ward_cost`; its coloured symbols count towards
//! the colour identity (CR 903.4). `Keyword::WardLife(n)` compiles into
//! `kw::WARD` and `row.mech.ward_life` (CR 119.4), read through
//! `Program::ward_life`, and refuses `engine:ward life` past 15. A face with
//! two wards refuses `engine:ward twice` (CR 702.21b: each would trigger; the
//! face holds one cost); a cost of other parts puts its mana in `row.mech.ward` and
//! each other part in `row.ward_legs` (`Program::ward_parts`); a flex pip refuses `engine:flex pip in ability cost`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::value::Value;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
use gx_prog::spell::{GENERIC, leg};

fn creature_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities,
        ..Card::default()
    }
}

fn generic(n: u8) -> ManaCost {
    ManaCost {
        generic: n,
        ..ManaCost::default()
    }
}

#[test]
fn printed_ward_sets_bit_and_cost() {
    let st = Subtypes::default();
    let row = compile(
        &creature_with(vec![Ability::Keyword(Keyword::Ward(generic(2)))]),
        &st,
    )
    .expect("ward creature compiles");
    assert_ne!(row.keywords & kw::WARD, 0);
    let mut want = [0u8; 8];
    want[GENERIC] = 2;
    assert_eq!(want, [0, 0, 0, 0, 0, 0, 0, 2]);
    assert_eq!(row.mech.ward, Some(want));
    assert!(row.abilities.is_empty(), "ward adds no activated ability");
}

#[test]
fn coloured_ward_keeps_its_lanes() {
    let st = Subtypes::default();
    let mut cost = generic(1);
    cost.pips[Colour::U as usize] = 2;
    let row = compile(
        &creature_with(vec![Ability::Keyword(Keyword::Ward(cost))]),
        &st,
    )
    .expect("ward creature compiles");
    assert_eq!(row.mech.ward, Some([0, 2, 0, 0, 0, 0, 0, 1]));
}

/// CR 903.4: a ward cost's mana symbols are in the rules text, so they count
/// towards the colour identity.
#[test]
fn ward_cost_colours_the_identity() {
    let mut cost = generic(1);
    cost.pips[Colour::U as usize] = 1;
    let c = creature_with(vec![Ability::Keyword(Keyword::Ward(cost))]);
    assert_eq!(identity(&c), 1 << (Colour::U as u8));
}

#[test]
fn no_ward_no_cost() {
    let st = Subtypes::default();
    let row = compile(&creature_with(vec![Ability::Keyword(Keyword::Flying)]), &st)
        .expect("flyer compiles");
    assert_eq!(row.keywords & kw::WARD, 0);
    assert_eq!(row.mech.ward, None);
}

#[test]
fn two_wards_refuse() {
    let st = Subtypes::default();
    let card = creature_with(vec![
        Ability::Keyword(Keyword::Ward(generic(2))),
        Ability::Keyword(Keyword::Ward(generic(2))),
    ]);
    assert_eq!(compile(&card, &st).unwrap_err(), "engine:ward twice");
}

#[test]
fn flex_ward_refuses() {
    let st = Subtypes::default();
    let mut cost = generic(1);
    assert!(cost.flex.push(FlexPip::Phyrexian(Colour::B)));
    let card = creature_with(vec![Ability::Keyword(Keyword::Ward(cost))]);
    assert_eq!(
        compile(&card, &st).unwrap_err(),
        "engine:flex pip in ability cost"
    );
}

/// CR 702.21a, 119.4: "ward - pay N life" sets the ward bit and the life
/// amount, and holds no mana cost.
#[test]
fn printed_life_ward_sets_bit_and_n() {
    let st = Subtypes::default();
    let row = compile(
        &creature_with(vec![Ability::Keyword(Keyword::WardLife(2))]),
        &st,
    )
    .expect("life ward creature compiles");
    assert_ne!(row.keywords & kw::WARD, 0);
    assert_eq!(row.mech.ward_life, 2);
    assert_eq!(row.mech.ward, None, "a life ward holds no mana");
    assert!(row.abilities.is_empty(), "ward adds no activated ability");
}

/// The ward code's low byte holds N, so past 15 the compile refuses.
#[test]
fn a_life_ward_over_15_refuses() {
    let st = Subtypes::default();
    let card = creature_with(vec![Ability::Keyword(Keyword::WardLife(16))]);
    assert_eq!(compile(&card, &st).unwrap_err(), "engine:ward life");
}

/// CR 702.21b: a mana ward and a life ward on one face is two wards, and the
/// face holds one cost.
#[test]
fn a_mana_and_a_life_ward_refuse() {
    let st = Subtypes::default();
    let card = creature_with(vec![
        Ability::Keyword(Keyword::WardLife(2)),
        Ability::Keyword(Keyword::Ward(generic(2))),
    ]);
    assert_eq!(compile(&card, &st).unwrap_err(), "engine:ward twice");
}

/// CR 702.21b, 119.4b: `WardLife(0)` collides with the `0` sentinel for no
/// life ward and must be refused both alone and beside another ward.
#[test]
fn ward_life_zero_is_refused_by_compiler() {
    let st = Subtypes::default();
    let alone = creature_with(vec![Ability::Keyword(Keyword::WardLife(0))]);
    assert_eq!(compile(&alone, &st).unwrap_err(), "engine:ward life");

    let beside = creature_with(vec![
        Ability::Keyword(Keyword::WardLife(0)),
        Ability::Keyword(Keyword::Ward(generic(2))),
    ]);
    assert_eq!(compile(&beside, &st).unwrap_err(), "engine:ward life");
}

fn ward_of(parts: Vec<CostPart>) -> Ability {
    Ability::Keyword(Keyword::WardCost(Box::new(Cost { parts })))
}

fn discard(random: bool) -> CostPart {
    CostPart::Discard {
        count: 1,
        filter: Filter::Any,
        random,
    }
}

fn sacrifice(filter: Filter) -> CostPart {
    CostPart::Sacrifice {
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        },
        count: 1,
    }
}

/// CR 702.21a, 118.3: the mana is the ward's, every other part a leg of it.
#[test]
fn a_ward_of_other_parts_keeps_its_mana_and_its_legs() {
    let st = Subtypes::default();
    let row = |parts| compile(&creature_with(vec![ward_of(parts)]), &st).expect("compiles");
    let both = row(vec![
        CostPart::Mana(generic(3)),
        CostPart::PayLife(Value::Fixed(3)),
    ]);
    assert_ne!(both.keywords & kw::WARD, 0);
    assert_eq!(both.mech.ward, Some([0, 0, 0, 0, 0, 0, 0, 3]));
    assert_eq!(both.mech.ward_life, 0);
    let kinds = |r: &gx_compile::layout::Row| -> Vec<(u8, u16)> {
        r.ward_legs.iter().map(|l| (l.kind, l.n)).collect()
    };
    assert_eq!(kinds(&both), [(leg::LIFE, 3)]);
    let one = row(vec![discard(false)]);
    assert_eq!(one.mech.ward, Some([0; 8]));
    assert_eq!(kinds(&one), [(leg::DISCARD, 1)]);
    // CR 701.9b, 701.68a: a card drawn at random, and counters on a creature of the payer.
    assert_eq!(kinds(&row(vec![discard(true)])), [(leg::DISCARD_RANDOM, 1)]);
    let blight = row(vec![CostPart::Blight(2)]);
    assert_eq!(kinds(&blight), [(gx_prog::spell_legs::BLIGHT, 2)]);
    let creature = row(vec![sacrifice(Filter::Type(CardType::Creature))]);
    assert_eq!(kinds(&creature), [(leg::SACRIFICE, 1)]);
    assert_ne!(creature.ward_legs[0].filter, gx_prog::filter::Filter::ANY);
}

/// A part no real card was played with refuses by name, and never as no cost.
#[test]
fn a_ward_part_the_payment_was_not_played_with_refuses() {
    let st = Subtypes::default();
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    for part in [
        sacrifice(other),
        CostPart::Tap,
        CostPart::PayEnergy(1),
        CostPart::PayLife(Value::Fixed(0)),
    ] {
        let got = compile(&creature_with(vec![ward_of(vec![part.clone()])]), &st);
        let why = got.expect_err("refuses");
        assert!(
            why == "engine:ward cost" || why.starts_with("engine:cost"),
            "{part:?}: {why}"
        );
    }
}

/// CR 702.21b: a ward of other parts beside another ward is two wards.
#[test]
fn a_ward_of_other_parts_beside_another_refuses() {
    let st = Subtypes::default();
    let two = |a| creature_with(vec![a, ward_of(vec![discard(false)])]);
    for a in [
        Ability::Keyword(Keyword::Ward(generic(2))),
        Ability::Keyword(Keyword::WardLife(2)),
        ward_of(vec![discard(false)]),
    ] {
        assert_eq!(compile(&two(a), &st).unwrap_err(), "engine:ward twice");
    }
    let mana = || CostPart::Mana(generic(1));
    let card = creature_with(vec![ward_of(vec![mana(), mana()])]);
    assert!(compile(&card, &st).is_err(), "two mana parts");
}
