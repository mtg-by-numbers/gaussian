//! Extort (CR 702.101a), afflict (702.130a) and melee (702.121a): three
//! printed keywords that are one triggered ability over parts the engine has.
//! Each instance is its own ability, so each triggers separately (702.101b,
//! 702.130b, 702.121b). An afflict amount that is not a positive constant, or
//! any keyword with a cost or filter it does not print, refuses
//! `engine:mechanic <name>`. The wrong compiles (`cr_keywords_1`) read the
//! amount wrongly.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value as Num;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 3] = ["Extort", "Afflict", "Melee"];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("cost")) && null(x.get("filter"));
    let unit = plain && null(x.get("amount"));
    Some(match name {
        "Extort" if unit => Ok(extort()),
        "Melee" if unit => Ok(melee()),
        "Afflict" if plain => super::amount(x).map(afflict).ok_or_else(refused),
        "Extort" | "Melee" | "Afflict" => Err(refused()),
        _ => return None,
    })
}

/// One body of a single effect.
fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

/// CR 702.101a: a cast trigger with an optional payment of white or black
/// mana; when it is made, each opponent loses 1 life and the controller gains
/// what was lost in all. The loss and the gain are two effects under one
/// payment; the gain reads what the loss did.
fn extort() -> Ability {
    // The hybrid symbol {W/B} is one payment of white or of black: a resolving
    // payment holds no hybrid symbol, so the payer picks the colour first.
    let pay = |c: usize| {
        let mut mana = ManaCost::default();
        mana.pips[c] = 1;
        Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::Mana(mana)],
            },
        }))
    };
    let paid = || Cond::Any(vec![Cond::Paid(0), Cond::Paid(1)]);
    let gain = if toggle::on("extort-gains-one") {
        Num::Fixed(1)
    } else {
        Num::Expr(Box::new(Expr::Performed(1)))
    };
    Ability::Triggered {
        event: TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::Any,
        },
        body: body(vec![
            Effect::ChooseOne(Box::new([vec![pay(0)], vec![pay(2)]])),
            Effect::If {
                cond: paid(),
                then: vec![Effect::LoseLife(
                    PlayerSet::Opponents(PlayerRef::You),
                    Num::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
            Effect::If {
                cond: paid(),
                then: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), gain)],
                otherwise: Vec::new(),
            },
        ]),
    }
}

/// CR 702.130a: once this creature is blocked, the player it attacks loses N
/// life.
fn afflict(n: i32) -> Ability {
    let n = if toggle::on("afflict-loses-one") {
        1
    } else {
        n
    };
    Ability::Triggered {
        event: TriggerEvent::BecomesBlocked(Filter::SameObject(ObjRef::Source)),
        body: body(vec![Effect::LoseLife(
            PlayerSet::One(PlayerRef::DefendingPlayerOf(ObjRef::Source)),
            Num::Fixed(n),
        )]),
    }
}

/// CR 702.121a: on attacking, this creature gets +1/+1 until end of turn for
/// each opponent its controller attacked with a creature. The tally is the
/// turn's, as the engine keeps no per-combat one: an extra combat counts the
/// opponents of the first.
fn melee() -> Ability {
    let bonus = if toggle::on("melee-pumps-one") {
        Num::Fixed(1)
    } else {
        Num::Expr(Box::new(Expr::OpponentsAttacked(PlayerRef::You)))
    };
    Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: body(vec![Effect::Continuous(Continuous {
            duration: Duration::EndOfTurn,
            changes: vec![Change::PumpExpr {
                power: bonus.clone(),
                toughness: bonus,
            }],
            on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
        })]),
    }
}
