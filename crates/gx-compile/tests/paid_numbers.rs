//! A sacrificed object's power, toughness or mana value becomes the ability's X
//! (CR 400.7j, 608.2h): "sacrifice a creature: you gain life equal to the
//! sacrificed creature's toughness" marks `spell_legs::SACRIFICE_TOUGHNESS`, a
//! power read `spell_legs::SACRIFICE_POWER`, a mana value read
//! `spell_legs::SACRIFICE_MANA_VALUE`, and "another" mana value
//! `spell_legs::SACRIFICE_OTHER_MANA_VALUE`. Two different numbers of the one
//! "another" sacrificed object compile: the first is X, the second a
//! `RECORD_PAID` leg with the `SECOND` flag. Three numbers, a second number of
//! a sacrifice that may take the source, or an `{X}` cost refuse
//! `compile:paid object two reads` or `compile:paid object with x`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::Library;
use gx_ir::value::{Cmp, Value};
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
                ..Default::default()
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
        (
            Prop::ManaValue,
            true,
            gx_prog::spell_legs::SACRIFICE_OTHER_MANA_VALUE,
        ),
    ] {
        assert_eq!(
            leg_of(&card(sacrifice(another), of(p), None)),
            Ok(want),
            "{p:?} another={another}"
        );
    }
}

fn two_legs(c: &Card) -> Result<Vec<(u8, u16)>, String> {
    compile(c, &Subtypes::default())
        .map(|r| r.abilities[0].legs.iter().map(|l| (l.kind, l.n)).collect())
}

/// CR 602.2b, 400.7j: the first number is X, the second rides a `RECORD_PAID`
/// leg of the sacrifice leg's kind, flagged `SECOND`.
#[test]
fn two_numbers_of_another_compile_with_a_second_record() {
    use gx_prog::filter::prop;
    use gx_prog::spell_legs::{RECORD_PAID, SACRIFICE_OTHER_TOUGHNESS, SECOND};
    let both = card(sacrifice(true), of(Prop::Toughness), Some(of(Prop::Power)));
    let want = vec![
        (SACRIFICE_OTHER_TOUGHNESS, 1),
        (
            RECORD_PAID,
            u16::from(SACRIFICE_OTHER_TOUGHNESS) << 8 | u16::from(SECOND | prop::POWER),
        ),
    ];
    assert_eq!(two_legs(&both), Ok(want));
    // The other order makes power X and toughness the second.
    let swapped = card(sacrifice(true), of(Prop::Power), Some(of(Prop::Toughness)));
    let legs = two_legs(&swapped).expect("compiles");
    assert_eq!(legs[0].0, leg::SACRIFICE_OTHER_POWER);
    assert_eq!(
        legs[1].1,
        u16::from(leg::SACRIFICE_OTHER_POWER) << 8 | u16::from(SECOND | prop::TOUGHNESS)
    );
}

#[test]
fn two_numbers_of_a_sacrifice_that_may_take_the_source_refuse() {
    let both = card(sacrifice(false), of(Prop::Power), Some(of(Prop::Toughness)));
    assert_eq!(
        leg_of(&both),
        Err("compile:paid object two reads".to_owned())
    );
}

#[test]
fn three_numbers_refuse() {
    let mut c = card(sacrifice(true), of(Prop::Power), Some(of(Prop::Toughness)));
    if let Ability::Activated { body, .. } = &mut c.abilities[0] {
        body.effects
            .push(Effect::GainLife(PlayerSet::One(PlayerRef::You), of(Prop::ManaValue)));
    }
    assert_eq!(
        leg_of(&c),
        Err("compile:paid object two reads".to_owned())
    );
}

#[test]
fn two_numbers_with_an_x_in_the_cost_refuse() {
    let mut cost = sacrifice(true);
    cost.parts.insert(
        0,
        CostPart::Mana(ManaCost {
            x: 1,
            ..ManaCost::default()
        }),
    );
    let at = |p| Value::Expr(Box::new(Expr::Of(p, ObjRef::Paid(1))));
    let c = card(cost, at(Prop::Toughness), Some(at(Prop::Power)));
    assert_eq!(leg_of(&c), Err("compile:paid object with x".to_owned()));
}

/// CR 400.7j, 109.2: "{2}, {T}, sacrifice another artifact: search your library
/// for an artifact card with mana value equal to 1 plus the sacrificed
/// artifact's mana value, put it onto the battlefield".
#[test]
fn search_for_one_plus_another_sacrificed_artifacts_mana_value_compiles() {
    let cost = Cost {
        parts: vec![
            CostPart::Mana(ManaCost {
                generic: 2,
                ..ManaCost::default()
            }),
            CostPart::Tap,
            CostPart::Sacrifice {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Permanent,
                        Filter::Type(CardType::Artifact),
                        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
                    ]),
                },
                count: 1,
            },
        ],
    };
    let one_plus_mv = Value::Expr(Box::new(Expr::Add(
        Value::Fixed(1),
        Value::Expr(Box::new(Expr::Of(Prop::ManaValue, ObjRef::Paid(2)))),
    )));
    let c = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost,
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Library(Box::new(Library::Search {
                    searcher: PlayerRef::You,
                    owner: PlayerRef::You,
                    filter: Filter::AllOf(vec![
                        Filter::Type(CardType::Artifact),
                        Filter::Compare(Prop::ManaValue, Cmp::Eq, one_plus_mv),
                    ]),
                    max: 1,
                    exact: false,
                    into: 0,
                }))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&c, &Subtypes::default()).expect("search with another mana value compiles");
    assert_eq!(
        row.abilities[0].legs[0].kind,
        gx_prog::spell_legs::SACRIFICE_OTHER_MANA_VALUE
    );
}

/// CR 107.4f, 400.7j: a Phyrexian pip pushes a `FLEX_PIP` leg before the
/// sacrifice leg; `paid::mark` must still locate and mark the sacrifice leg.
#[test]
fn flex_pip_before_sacrifice_marks_mana_value_leg() {
    let mut m = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    m.flex.push(FlexPip::Phyrexian(Colour::G));
    let cost = Cost {
        parts: vec![
            CostPart::Mana(m),
            CostPart::Tap,
            CostPart::Sacrifice {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Permanent,
                        Filter::Type(CardType::Creature),
                    ]),
                },
                count: 1,
            },
        ],
    };
    let c = card(
        cost,
        Value::Expr(Box::new(Expr::Of(Prop::ManaValue, ObjRef::Paid(2)))),
        None,
    );
    let row = compile(&c, &Subtypes::default()).expect("flex pip + sacrifice compiles");
    assert_eq!(row.abilities[0].legs[0].kind, leg::FLEX_PIP);
    assert_eq!(
        row.abilities[0].legs[1].kind,
        gx_prog::spell_legs::SACRIFICE_MANA_VALUE
    );
}
