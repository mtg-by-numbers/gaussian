//! Structural target-register counting (`gx_compile::routine`, CR 115.1, 111.1):
//! targets inside a created token's own abilities belong to the token face, not
//! the enclosing spell or ability creating that token.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Relation, Zone};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

fn token_with_targeted_ability() -> TokenFace {
    TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Mercenary".to_owned()],
        pt: Some((1, 1)),
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                any_player: false,
                sorcery: true,
                once_each_turn: false,
                cond: None,
                ..Limits::default()
            },
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::AllOf(vec![
                        Filter::Type(CardType::Creature),
                        Filter::Controller(Relation::You),
                    ]),
                    players: Players::All,
                }],
                effects: vec![Effect::Continuous(Continuous {
                    duration: gx_ir::continuous::Duration::EndOfTurn,
                    changes: vec![Change::Pump {
                        power: Amount::Fixed(1),
                        toughness: Amount::Fixed(0),
                    }],
                    on: Recipient::Target(0),
                })],
                ..Default::default()
            },
        }],
        ..TokenFace::default()
    }
}

/// CR 111.1, 115.1: an untargeted ETB trigger creating a token that has its own
/// targeted activated ability compiles with `targets == 0` on the outer trigger.
#[test]
fn untargeted_trigger_creating_targeted_token_compiles() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                    count: Value::Fixed(1),
                    who: PlayerRef::You,
                    face: token_with_targeted_ability(),
                }))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.triggers.len(), 1);
    assert!(row.triggers[0].targets.is_empty());
    assert_eq!(row.tokens.triggers[0].len(), 1);
    assert_eq!(row.tokens.triggers[0][0].row.abilities[0].targets.len(), 1);
}

/// CR 111.1, 115.1: a spell targeting a player to receive a token whose own
/// ability targets a creature compiles with 1 target on the spell and 1 on the
/// token's ability.
#[test]
fn targeted_spell_creating_targeted_token_counts_only_outer_target() {
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Player,
                filter: Filter::Any,
                players: Players::All,
            }],
            effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                count: Value::Fixed(1),
                who: PlayerRef::Target(0),
                face: token_with_targeted_ability(),
            }))],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.targets.len(), 1);
    assert_eq!(row.tokens.spell.len(), 1);
}

/// An outer routine that genuinely references an out-of-bounds target register
/// still refuses with `compile:target register`.
#[test]
fn genuine_out_of_bounds_target_still_refuses() {
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::AddCounters {
                on: ObjSet::One(ObjRef::Target(0)),
                counter: Counter::PlusOne,
                count: Value::Fixed(1),
            }],
            ..Default::default()
        })],
        ..Card::default()
    };
    let err = compile(&card, &Subtypes::default()).unwrap_err();
    assert_eq!(err, "compile:target register");
}
