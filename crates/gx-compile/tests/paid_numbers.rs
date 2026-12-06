//! A sacrificed object's toughness or mana value, or the power of one the
//! source itself may be, becomes the ability's X (CR 400.7j, 608.2h): "sacrifice
//! a creature: you gain life equal to the sacrificed creature's toughness"
//! marks `spell_legs::SACRIFICE_TOUGHNESS`, a power read
//! `spell_legs::SACRIFICE_POWER` and a mana value read
//! `spell_legs::SACRIFICE_MANA_VALUE`, each of which may take the source. Two different numbers of the one object, or the mana value of
//! "another", keep the refusal `compile:paid object`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;
use gx_prog::spell::leg;

/// "Sacrifice a creature" (`another`: "another creature") at part 0.
fn sacrifice(another: bool) -> Cost {
    let mut all = vec![Filter::Permanent, Filter::Type(CardType::Creature)];
    if another {
        all.push(Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))));
    }
    Cost {
        parts: vec![CostPart::Sacrifice {
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(all),
            },
            count: 1,
        }],
    }
}

fn of(p: Prop) -> Value {
    Value::Expr(Box::new(Expr::Of(p, ObjRef::Paid(0))))
}

/// An artifact creature: "`cost`: you gain `a` life, then `b` life".
fn card(cost: Cost, a: Value, b: Option<Value>) -> Card {
    let gain = |n| Effect::GainLife(PlayerSet::One(PlayerRef::You), n);
    let mut effects = vec![gain(a)];
    effects.extend(b.map(gain));
    Card {
        types: vec![CardType::Artifact, CardType::Creature],
        abilities: vec![Ability::Activated {
            cost,
            limits: Limits {
                any_player: false,
                sorcery: false,
                once_each_turn: false,
                cond: None,
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects,
            },
        }],
        ..Card::default()
    }
}

fn leg_of(c: &Card) -> Result<u8, String> {
    compile(c, &Subtypes::default()).map(|r| r.abilities[0].legs[0].kind)
}

#[test]
fn each_number_marks_its_leg() {
    for (p, another, want) in [
        (Prop::Power, false, gx_prog::spell_legs::SACRIFICE_POWER),
        (Prop::Power, true, leg::SACRIFICE_OTHER_POWER),
        (
            Prop::Toughness,
            false,
            gx_prog::spell_legs::SACRIFICE_TOUGHNESS,
        ),
        (
            Prop::Toughness,
            true,
            gx_prog::spell_legs::SACRIFICE_OTHER_TOUGHNESS,
        ),
        (
            Prop::ManaValue,
            false,
            gx_prog::spell_legs::SACRIFICE_MANA_VALUE,
        ),
    ] {
        assert_eq!(
            leg_of(&card(sacrifice(another), of(p), None)),
            Ok(want),
            "{p:?} another={another}"
        );
    }
}

#[test]
fn two_numbers_or_another_mana_value_refuse() {
    let refused = Err("compile:paid object".to_owned());
    let both = card(sacrifice(false), of(Prop::Power), Some(of(Prop::Toughness)));
    assert_eq!(leg_of(&both), refused);
    let mv = card(sacrifice(true), of(Prop::ManaValue), None);
    assert_eq!(leg_of(&mv), refused);
}
