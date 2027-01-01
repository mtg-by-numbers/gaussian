//! Mobilize N (CR 702.181a): one attack trigger of the creature itself that
//! makes N 1/1 red Warrior creature tokens tapped and attacking
//! (`EnterState::Attacking`, so each token's controller chooses the
//! player or planeswalker it attacks, CR 508.4a, and none was declared as an
//! attacker, CR 508.4), then a delayed trigger at the next end step that holds
//! those tokens (`ObjSet::Created(0)`, CR 603.7c) and sacrifices them
//! (`ObjSet::Held`, CR 701.21a). Each instance is its own trigger with its own
//! tokens and its own sacrifice (CR 113.2c). N is read as the ability
//! resolves (CR 608.2h); a cost or a filter refuses by name. The wrong
//! compiles (`cr_compile_kw3`) leave the tokens in play and sacrifice every
//! token of the controller instead of the held ones.

use crate::json::Value;
use crate::lower::filter::number;
use crate::lower::{Refusal, null};
use crate::toggle;
use gx_ir::ability::{Ability, DelayedTrigger, Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{
    CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone,
};
use gx_ir::tokens::{CreateTokens, EnterState, TokenFace, TokensEnter};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Mobilize"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    (name == "Mobilize").then(|| mobilize(x))
}

fn mobilize(x: &Value) -> Result<Ability, Refusal> {
    let refused = || "engine:mechanic Mobilize".to_owned();
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let count = number(x.get("amount").unwrap_or(&Value::Null)).map_err(|_| refused())?;
    // Wrong compile (`cr_702_real_b`): N is never read, one token is made.
    let count = if toggle::on("mobilize-amount-ignored") {
        gx_ir::value::Value::Fixed(1)
    } else {
        count
    };
    let warriors = Effect::CreateTokens(Box::new(CreateTokens {
        count,
        who: PlayerRef::You,
        face: TokenFace {
            name: None,
            types: vec![CardType::Creature],
            supertypes: Vec::new(),
            subtypes: vec!["Warrior".to_owned()],
            colours: vec![Colour::R],
            pt: Some((1, 1)),
            abilities: Vec::new(),
            back: None,
            tapped: true,
        },
    }));
    let attacking = Effect::TokensEnter(Box::new(TokensEnter {
        make: warriors,
        state: EnterState::Attacking(None),
    }));
    let (hold, set) = if toggle::on("mobilize-sacrifices-every-token") {
        (
            None,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Token,
                    Filter::Controller(Relation::You),
                ]),
            },
        )
    } else {
        (Some(ObjSet::Created(0)), ObjSet::Held)
    };
    let mut effects = vec![attacking];
    if !toggle::on("mobilize-tokens-stay") {
        effects.push(Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event: TriggerEvent::Step {
                step: Step::End,
                players: PlayerSet::All,
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Sacrifice {
                    set,
                    players: PlayerSet::One(PlayerRef::You),
                    one: false,
                }],
                ..Default::default()
            },
            subject: None,
            once: true,
            next: true,
            hold,
            player: None,
            number: None,
            first: false,
            waits: None,
            combat: false,
        })));
    }
    Ok(Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    })
}
