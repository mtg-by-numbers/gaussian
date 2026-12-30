//! Mobilize's attack trigger (CR 702.181a, 508.4, 603.7c, 701.21a) compiles:
//! tokens made tapped and attacking are collected (`COLLECT_NEXT`), and the
//! delayed trigger that sacrifices the held set is one `DELAY` carrying the
//! held index. The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, DelayedTrigger, Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::tokens::{CreateTokens, EnterState, TokenFace, TokensEnter};
use gx_ir::value::Value;

fn warriors(count: Value) -> Effect {
    Effect::TokensEnter(Box::new(TokensEnter {
        make: Effect::CreateTokens(Box::new(CreateTokens {
            count,
            who: PlayerRef::You,
            face: TokenFace {
                types: vec![CardType::Creature],
                subtypes: vec!["Warrior".into()],
                colours: vec![Colour::R],
                pt: Some((1, 1)),
                tapped: true,
                ..TokenFace::default()
            },
        })),
        state: EnterState::Attacking(None),
    }))
}

fn sacrifice_them() -> Effect {
    Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: TriggerEvent::Step { step: Step::End, players: PlayerSet::All },
        body: Body {
            effects: vec![Effect::Sacrifice {
                players: PlayerSet::One(PlayerRef::You),
                set: ObjSet::Held,
                one: false,
            }],
            ..Default::default()
        },
        subject: None,
        once: true,
        next: true,
        hold: Some(ObjSet::Created(0)),
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    }))
}

fn creature(count: Value) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                effects: vec![warriors(count), sacrifice_them()],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// The trigger rows of the compiled creature: the attack trigger and the
/// delayed trigger it creates.
fn compiled(card: &Card) -> usize {
    layout::compile(card, &Subtypes::default())
        .expect("mobilize compiles")
        .triggers
        .len()
}

/// A constant number of Warriors compiles; so does a count read as the ability
/// resolves (the creature's power, as its last-known value, CR 608.2h).
#[test]
fn mobilize_compiles_with_a_constant_and_with_a_power() {
    assert_eq!(compiled(&creature(Value::Fixed(2))), 2);
    let power = Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)));
    assert_eq!(compiled(&creature(power)), 2);
}
