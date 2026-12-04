//! Scoped (hand-activated / cycling) abilities with continuous effects or
//! token creation (`gx_compile::cycling`, `gx_compile::layout`; CR 113.6b,
//! 602.1, 702.29).

gx_alloc::install!();

use gx_compile::cycling;
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

fn mana(generic: u8) -> CostPart {
    CostPart::Mana(ManaCost {
        generic,
        ..ManaCost::default()
    })
}

fn discard_self() -> CostPart {
    CostPart::Discard {
        count: 1,
        filter: Filter::SameObject(ObjRef::Source),
        random: false,
    }
}

fn hand_pump() -> Ability {
    Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Hand,
        cycling: false,
        ability: Ability::Activated {
            cost: Cost {
                parts: vec![mana(1), discard_self()],
            },
            limits: Limits::default(),
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                effects: vec![Effect::Continuous(Continuous {
                    duration: gx_ir::continuous::Duration::EndOfTurn,
                    changes: vec![Change::Pump {
                        power: Amount::Fixed(2),
                        toughness: Amount::Fixed(2),
                    }],
                    on: Recipient::Target(0),
                })],
            },
        },
    }))
}

fn hand_token() -> Ability {
    let face = TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Spirit".to_owned()],
        pt: Some((1, 1)),
        ..TokenFace::default()
    };
    Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Hand,
        cycling: false,
        ability: Ability::Activated {
            cost: Cost {
                parts: vec![mana(2), discard_self()],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                    count: Value::Fixed(1),
                    who: PlayerRef::You,
                    face,
                }))],
            },
        },
    }))
}

fn battlefield_draw() -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::Draw(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
        },
    }
}

/// CR 113.6b, 602.1: a hand-activated ability carrying a continuous effect
/// compiles and keeps its effect table aligned on its ability row.
#[test]
fn hand_ability_with_continuous_effect_compiles_aligned() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![hand_pump()],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    assert_eq!(row.abilities[0].zone, cycling::HAND);
    assert_eq!(row.effects.abilities.len(), 1);
    assert_eq!(row.effects.abilities[0].len(), 1);
    assert_eq!(row.tokens.abilities.len(), 1);
    assert!(row.tokens.abilities[0].is_empty());
}

/// CR 113.6b, 602.1: a hand-activated ability creating a token compiles and
/// keeps its token table aligned on its ability row.
#[test]
fn hand_ability_with_token_compiles_aligned() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        abilities: vec![hand_token()],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    assert_eq!(row.abilities[0].zone, cycling::HAND);
    assert_eq!(row.tokens.abilities.len(), 1);
    assert_eq!(row.tokens.abilities[0].len(), 1);
    assert_eq!(row.effects.abilities.len(), 1);
    assert!(row.effects.abilities[0].is_empty());
}

/// A battlefield ability followed by a scoped effect ability keeps both
/// `tokens.abilities` and `effects.abilities` aligned with `abilities`.
#[test]
fn mixed_battlefield_and_scoped_abilities_stay_row_aligned() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![battlefield_draw(), hand_pump(), hand_token()],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 3);
    assert_eq!(row.abilities[0].zone, 0);
    assert_eq!(row.abilities[1].zone, cycling::HAND);
    assert_eq!(row.abilities[2].zone, cycling::HAND);
    assert_eq!(row.effects.abilities.len(), 3);
    assert!(row.effects.abilities[0].is_empty());
    assert_eq!(row.effects.abilities[1].len(), 1);
    assert!(row.effects.abilities[2].is_empty());
    assert_eq!(row.tokens.abilities.len(), 3);
    assert!(row.tokens.abilities[0].is_empty());
    assert!(row.tokens.abilities[1].is_empty());
    assert_eq!(row.tokens.abilities[2].len(), 1);
}
