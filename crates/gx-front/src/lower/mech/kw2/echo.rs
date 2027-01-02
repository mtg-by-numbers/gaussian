//! Echo (CR 702.30a): at your upkeep, if it came under your control since your
//! last upkeep, sacrifice it unless you pay the cost. It expands into an upkeep trigger whose
//! intervening "if" is [`Cond::EchoDue`] (CR 603.4; the engine's "echo due"
//! mark, `gx-core::act::echo`), an optional payment, and "sacrifice this" when
//! it was not paid. Only a mana echo cost lowers; any other cost refuses
//! `engine:mechanic Echo`. The wrong compile (`cr_compile_r8`) keeps the
//! permanent when the payment is declined.

use super::super::{Refusal, cost, kw3, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;

/// The mechanic name this module lowers.
pub const NAME: &str = "Echo";

/// Whether echo, evoke, dash, blitz, buyback, spectacle, freerunning or a
/// `kw3` mechanic lowers mechanic `m`.
pub fn lowers(m: &str) -> bool {
    m == NAME
        || m == super::evoke::NAME
        || m == super::impending::NAME
        || m == super::buyback::NAME
        || m == super::squad::NAME
        || m == super::offspring::NAME
        || m == super::spectacle::NAME
        || m == super::freerunning::NAME
        || m == super::freerunning::PROWL
        || m == super::surge::NAME
        || m == super::undaunted::NAME
        || super::dash::lowers(m)
        || kw3::lowers(m)
}

/// The lowering of mechanic `name` (`x` is the node's `args`): echo here,
/// spectacle in `spectacle`, freerunning in `freerunning`, any other name
/// through `kw3`, `None` when none lowers it.
pub fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name != NAME {
        return super::spectacle::mechanic(name, x)
            .or_else(|| super::freerunning::mechanic(name, x))
            .or_else(|| super::surge::mechanic(name, x))
            .or_else(|| super::undaunted::mechanic(name, x))
            .or_else(|| kw3::mechanic(name, x));
    }
    let refused = || format!("engine:mechanic {NAME}");
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let mana = x.get("cost").map(cost).and_then(Result::ok);
    Some(match mana.as_ref().and_then(mana_only) {
        Some(m) if plain => Ok(echo(m)),
        _ => Err(refused()),
    })
}

/// The echo trigger for mana cost `m` (CR 702.30a, 603.4, 118.12).
fn echo(m: gx_ir::cost::ManaCost) -> Ability {
    let sacrifice = Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::One(ObjRef::Source),
        one: false,
    };
    let then = if toggle::on("echo-sacrifice-dropped") {
        Vec::new()
    } else {
        vec![sacrifice]
    };
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![
                Effect::Intervening(Cond::EchoDue),
                Effect::Pay(Box::new(Pay {
                    cost: Cost {
                        parts: vec![CostPart::Mana(m)],
                    },
                })),
                Effect::If {
                    cond: Cond::Not(Box::new(Cond::Paid(0))),
                    then,
                    otherwise: Vec::new(),
                },
            ],
            ..Default::default()
        },
    }
}
