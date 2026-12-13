//! A discarded or exiled card, or a tapped creature, read by the effect as a
//! number (CR 400.7j, 602.2b, 608.2h): the paying leg stays and a
//! `spell_legs::RECORD_PAID` leg names its kind and the number, so the engine
//! writes the number as X when the object is paid. Any other part, number or
//! second leg of the kind refuses by name.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs::{EXILE_FROM_GRAVEYARD, RECORD_PAID};

fn zone(z: Zone, you: bool, ty: CardType) -> ObjSet {
    ObjSet::Zone {
        zone: z,
        players: you.then_some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Type(ty),
    }
}

fn discard(count: u8, random: bool) -> CostPart {
    CostPart::Discard {
        count,
        filter: if random {
            Filter::Any
        } else {
            Filter::Type(CardType::Creature)
        },
        random,
    }
}

fn exile_yard() -> CostPart {
    CostPart::Move {
        set: zone(Zone::Graveyard, true, CardType::Creature),
        count: 1,
        to: Destination::Exile,
    }
}

fn tap() -> CostPart {
    CostPart::TapUntapped {
        count: 1,
        set: zone(Zone::Battlefield, true, CardType::Creature),
    }
}

/// [`reads`] of one number.
fn legs_of(parts: Vec<CostPart>, p: Prop) -> Result<Vec<Leg>, String> {
    reads(parts, &[p])
}

/// "`parts`: you gain life equal to the paid object's `p`", once for each of
/// `props` (the paid part is the first that is not `{T}`).
fn reads(parts: Vec<CostPart>, props: &[Prop]) -> Result<Vec<Leg>, String> {
    let k = parts.iter().position(|p| *p != CostPart::Tap).unwrap_or(0);
    let gain = |&p: &Prop| {
        let n = Value::Expr(Box::new(Expr::Of(p, ObjRef::Paid(k as u8))));
        Effect::GainLife(PlayerSet::One(PlayerRef::You), n)
    };
    let c = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: props.iter().map(gain).collect(),
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    compile(&c, &Subtypes::default()).map(|r| r.abilities[0].legs.clone())
}

fn record(kind: u8, code: u8) -> u16 {
    u16::from(kind) << 8 | u16::from(code)
}

/// The recording leg of a compiled ability, with the paying leg before it.
fn recorded(parts: Vec<CostPart>, p: Prop) -> (u8, u16) {
    let legs = legs_of(parts, p).expect("compiles");
    let r = legs.iter().find(|l| l.kind == RECORD_PAID).expect("record");
    (legs[0].kind, r.n)
}

#[test]
fn a_discarded_cards_mana_value_is_recorded() {
    assert_eq!(
        recorded(vec![discard(1, false)], Prop::ManaValue),
        (leg::DISCARD, record(leg::DISCARD, prop::MANA_VALUE))
    );
}

#[test]
fn a_random_discards_mana_value_is_recorded() {
    assert_eq!(
        recorded(vec![discard(1, true)], Prop::ManaValue),
        (
            leg::DISCARD_RANDOM,
            record(leg::DISCARD_RANDOM, prop::MANA_VALUE)
        )
    );
}

#[test]
fn a_tapped_creatures_power_is_recorded() {
    assert_eq!(
        recorded(vec![CostPart::Tap, tap()], Prop::Power).1,
        // CR 608.2h: the leg also carries the creature itself.
        record(leg::TAP_UNTAPPED, prop::POWER | gx_prog::spell_legs::OBJECT)
    );
}

#[test]
fn an_exiled_cards_power_and_mana_value_are_recorded() {
    for (p, code) in [
        (Prop::Power, prop::POWER),
        (Prop::ManaValue, prop::MANA_VALUE),
    ] {
        assert_eq!(
            recorded(vec![exile_yard()], p),
            (EXILE_FROM_GRAVEYARD, record(EXILE_FROM_GRAVEYARD, code))
        );
    }
}

/// CR 400.7j, 602.2b: a second, different number of a discarded, tapped or
/// exiled object has no record, so the body would read 0 for it: refused,
/// though the first number alone compiles.
#[test]
fn a_second_number_of_a_discarded_tapped_or_exiled_object_refuses() {
    for (part, first, second) in [
        (discard(1, false), Prop::ManaValue, Prop::Power),
        (discard(1, true), Prop::ManaValue, Prop::Power),
        (tap(), Prop::Power, Prop::Toughness),
        (exile_yard(), Prop::Power, Prop::ManaValue),
        (exile_yard(), Prop::ManaValue, Prop::Power),
    ] {
        assert!(reads(vec![part.clone()], &[first]).is_ok(), "{part:?}");
        assert_eq!(
            reads(vec![part.clone()], &[first, second]).expect_err("refused"),
            "compile:paid object two reads",
            "{part:?}"
        );
    }
}

#[test]
fn other_numbers_parts_and_second_legs_refuse_by_name() {
    let refused = |parts: Vec<CostPart>, p| legs_of(parts, p).expect_err("refused");
    // A discarded card's power, a tapped creature's mana value.
    assert_eq!(
        refused(vec![discard(1, false)], Prop::Power),
        "compile:paid object prop"
    );
    assert_eq!(
        refused(vec![tap()], Prop::ManaValue),
        "compile:paid object prop"
    );
    // Two cards: the number is of one object.
    assert_eq!(
        refused(vec![discard(2, false)], Prop::ManaValue),
        "compile:paid object non-sacrifice"
    );
    // Life is no object.
    assert_eq!(
        refused(vec![CostPart::PayLife(Value::Fixed(1))], Prop::ManaValue),
        "compile:paid object non-sacrifice"
    );
}
