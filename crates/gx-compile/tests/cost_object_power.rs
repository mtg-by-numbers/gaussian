//! The object an activated ability's cost sacrificed becomes the ability's X
//! (`leg::SACRIFICE_OTHER_POWER`, CR 400.7j, 608.2h): the cost part's leg is
//! marked, the routine reads `ctx.x` where the token count goes, and every
//! other use of a paid object refuses `compile:paid object`. Hand-built IR
//! only; the engine half is `gx-core`'s `sacrifice_power_x`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Limits, Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::spell::leg;

/// "Another creature": the sacrifice's set, minus the source (CR 109.2).
/// `nested` is the release's shape, which wraps the atom in the set's
/// card-kind conjunction; the flat one is what `parts::leg` reads as
/// `leg::SACRIFICE_OTHER` on its own.
fn another_creature(nested: bool) -> ObjSet {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let not_source = Filter::AllOf(vec![Filter::Type(CardType::Creature), other]);
    let filter = if nested {
        Filter::AllOf(vec![Filter::Permanent, not_source])
    } else {
        Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ])
    };
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

/// "{B}, {T}, sacrifice another creature": the sacrifice is part 2.
fn cost(nested: bool) -> Cost {
    Cost {
        parts: vec![
            CostPart::Mana(ManaCost {
                pips: [0, 0, 1, 0, 0, 0],
                ..ManaCost::default()
            }),
            CostPart::Tap,
            CostPart::Sacrifice {
                set: another_creature(nested),
                count: 1,
            },
        ],
    }
}

/// The `CreateTokens` amount: `props` of a paid cost object.
fn token_body(o: ObjRef, p: Prop) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
            count: Value::Expr(Box::new(Expr::Of(p, o))),
            who: PlayerRef::You,
            face: TokenFace::default(),
        }))],
        ..Default::default()
    }
}

/// A body that gains life equal to `n`.
fn gain(n: Value) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), n)],
        ..Default::default()
    }
}

fn activated(cost: Cost, body: Body) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost,
            limits: Limits {
                any_player: false,
                sorcery: false,
                once_each_turn: false,
                cond: None,
                ..Limits::default()
            },
            body,
        }],
        ..Card::default()
    }
}

fn refused(card: &Card) -> String {
    compile(card, &Subtypes::default())
        .err()
        .unwrap_or_default()
}

/// CR 400.7j, 608.2h: the sacrifice leg is marked and the token count reads
/// the X the leg writes, both for the release's nested "another" filter and
/// for the flat one.
#[test]
fn the_paid_object_marks_the_leg_and_feeds_x() {
    for nested in [true, false] {
        let card = activated(cost(nested), token_body(ObjRef::Paid(2), Prop::Power));
        let row = compile(&card, &Subtypes::default()).expect("the ability compiles");
        assert_eq!(row.abilities.len(), 1);
        let ab = &row.abilities[0];
        assert!(ab.tap, "{{T}} is part of the cost");
        assert_eq!(ab.legs.len(), 1, "{:?}", ab.legs);
        assert_eq!(
            ab.legs[0].kind,
            leg::SACRIFICE_OTHER_POWER,
            "nested={nested}"
        );
        assert_eq!(ab.legs[0].n, 1);
        let want = assemble_text(
            "BATCH_OPEN\n\
             LOAD r1, ctx.x\n\
             LE r2, r1, #0\n\
             JUMP_IF r2, #7\n\
             CREATE_TOKEN r0, #0, ctx.controller\n\
             SUB r1, r1, #1\n\
             JUMP #2\n\
             BATCH_CLOSE\n\
             RET",
        )
        .expect("the expected ops assemble");
        assert_eq!(format!("{:?}", ab.ops), format!("{want:?}"));
    }
}

/// CR 109.2: a sacrifice that may take the source cannot be the paid object's
/// leg, so there is no "another" to read the power of.
#[test]
fn a_sacrifice_of_the_source_itself_is_refused() {
    let card = activated(
        Cost {
            parts: vec![
                CostPart::Tap,
                CostPart::Sacrifice {
                    set: ObjSet::One(ObjRef::Source),
                    count: 1,
                },
            ],
        },
        token_body(ObjRef::Paid(1), Prop::Power),
    );
    assert_eq!(refused(&card), "compile:paid object leg kind");
}

/// CR 400.7j: the paid object's toughness is the other recording leg's
/// (`paid_numbers` has the rest).
#[test]
fn a_paid_objects_toughness_marks_the_toughness_leg() {
    let card = activated(cost(true), token_body(ObjRef::Paid(2), Prop::Toughness));
    let row = compile(&card, &Subtypes::default()).expect("the ability compiles");
    assert_eq!(
        row.abilities[0].legs[0].kind,
        gx_prog::spell_legs::SACRIFICE_OTHER_TOUGHNESS
    );
}

/// CR 400.7j: the paid object is the sacrifice, not a `{T}` part.
#[test]
fn a_paid_tap_part_is_refused() {
    let card = activated(cost(true), token_body(ObjRef::Paid(1), Prop::Power));
    assert_eq!(refused(&card), "compile:paid object non-sacrifice");
}

/// CR 400.7j: only an activated ability has cost parts, so a trigger that
/// reads a paid object is refused.
#[test]
fn a_triggered_body_with_a_paid_object_is_refused() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep,
                players: PlayerSet::One(PlayerRef::You),
            },
            body: gain(Value::Expr(Box::new(Expr::Of(
                Prop::Power,
                ObjRef::Paid(2),
            )))),
        }],
        ..Card::default()
    };
    assert_eq!(refused(&card), "compile:paid object outside activation");
}

/// CR 107.3c: an activated ability's X is only readable when a leg writes it.
#[test]
fn x_without_a_paid_leg_is_still_refused() {
    let card = activated(
        Cost {
            parts: vec![CostPart::Tap],
        },
        gain(Value::X),
    );
    assert_eq!(refused(&card), "engine:activated X");
}
