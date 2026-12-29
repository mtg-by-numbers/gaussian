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

/// CR 400.7j, 608.2h, 707.2, 707.9b: a token copy of a card exiled from your
/// graveyard as an activation cost records `EXILE_FROM_GRAVEYARD << 8 | BECAME`
/// and compiles `CREATE_TOKEN_COPY` / `CREATE_TOKEN_COPY_EXCEPT` over `ctx.event_a`.
#[test]
fn an_exiled_cards_token_copy_records_became_and_copies_event_a() {
    use gx_ir::cost::ManaCost;
    use gx_ir::tokens::{CopyExcept, CopyTokens};
    use gx_prog::copy;
    use gx_prog::spell_legs::BECAME;

    let copy_card = |parts: Vec<CostPart>, k: u8, count: i32, add_artifact: bool| Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Activated {
            cost: Cost { parts },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::CreateTokenCopies(Box::new(CopyTokens {
                    count: Value::Fixed(count),
                    who: PlayerRef::You,
                    of: ObjRef::Paid(k),
                    except: CopyExcept {
                        add_types: if add_artifact {
                            vec![CardType::Artifact]
                        } else {
                            Vec::new()
                        },
                        ..CopyExcept::default()
                    },
                    tapped: false,
                }))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };

    // Single exile from graveyard + AddCardTypes Artifact.
    let c = copy_card(vec![CostPart::Tap, exile_yard()], 1, 1, true);
    let row = compile(&c, &Subtypes::default()).expect("exile-copy compiles");
    let ab = &row.abilities[0];
    let want_rec = record(EXILE_FROM_GRAVEYARD, BECAME);
    assert!(
        ab.legs.iter().any(|l| l.kind == EXILE_FROM_GRAVEYARD && l.n == 1),
        "{:?}",
        ab.legs
    );
    assert!(
        ab.legs.iter().any(|l| l.kind == RECORD_PAID && l.n == want_rec),
        "{:?}",
        ab.legs
    );
    let packed = copy::pack_op(0, false, 1);
    let want_ops = gx_compile::routine::assemble_text(&format!(
        "CREATE_TOKEN_COPY_EXCEPT #{packed}, ctx.event_a, ctx.controller\nRET"
    ))
    .unwrap();
    assert_eq!(ab.ops, want_ops);

    // Two cards exiled, or the tap part, which moves nothing, name no one card.
    let two = match exile_yard() {
        CostPart::Move { set, to, .. } => CostPart::Move { set, to, count: 2 },
        other => panic!("{other:?}"),
    };
    for (part, k) in [(two, 1), (exile_yard(), 0)] {
        let c = copy_card(vec![CostPart::Tap, part], k, 1, true);
        assert_eq!(
            compile(&c, &Subtypes::default()).expect_err("refused"),
            "compile:paid object non-sacrifice"
        );
    }

    // `{X}` mana cost + exile an artifact card with MV == X from graveyard -> 2 copies.
    let x_exile = CostPart::Move {
        set: ObjSet::Zone {
            zone: Zone::Graveyard,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Artifact),
                Filter::Compare(Prop::ManaValue, gx_ir::value::Cmp::Eq, Value::X),
            ]),
        },
        count: 1,
        to: Destination::Exile,
    };
    let cx = copy_card(
        vec![CostPart::Mana(ManaCost { x: 1, ..Default::default() }), CostPart::Tap, x_exile],
        2,
        2,
        false,
    );
    let rx = compile(&cx, &Subtypes::default()).expect("x-exile-copy compiles");
    assert!(
        rx.abilities[0]
            .legs
            .iter()
            .any(|l| l.kind == RECORD_PAID && l.n == want_rec),
        "{:?}",
        rx.abilities[0].legs
    );

    // A sacrificed permanent is copied as it last existed: its payment writes the permanent, not
    // what it became (CR 608.2h), and its power takes X, so an `{X}` beside it is refused.
    let two_exile = CostPart::Move {
        set: zone(Zone::Graveyard, true, CardType::Creature),
        count: 2,
        to: Destination::Exile,
    };
    let sac = CostPart::Sacrifice {
        count: 1,
        set: zone(Zone::Battlefield, true, CardType::Creature),
    };
    assert!(compile(&copy_card(vec![two_exile], 0, 1, false), &Subtypes::default()).is_err());
    let of = compile(&copy_card(vec![sac.clone()], 0, 1, false), &Subtypes::default());
    let legs = &of.expect("sacrifice-copy compiles").abilities[0].legs;
    let object = gx_prog::spell_legs::OBJECT | gx_prog::filter::prop::POWER;
    assert!(
        (legs.iter()).any(|l| l.kind == RECORD_PAID && l.n & 0xFF == u16::from(object)),
        "{legs:?}"
    );
    let x = CostPart::Mana(ManaCost { x: 1, ..Default::default() });
    let beside = compile(&copy_card(vec![x, sac], 1, 1, false), &Subtypes::default());
    assert_eq!(beside.expect_err("refused"), "compile:paid object with x");
    // Exiling two cards, or pointing at a cost part that moves nothing, is refused.
    assert!(compile(&copy_card(vec![CostPart::Tap], 0, 1, false), &Subtypes::default()).is_err());
}
