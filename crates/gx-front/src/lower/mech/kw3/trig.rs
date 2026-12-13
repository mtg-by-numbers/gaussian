//! Extort (CR 702.101a) and afflict (702.130a): two printed keywords that are
//! one triggered ability over parts the engine has. Each instance is its own
//! ability, so each triggers separately (702.101b, 702.130b). An afflict amount that is not a positive constant, or
//! any keyword with a cost or filter it does not print, refuses
//! `engine:mechanic <name>`. The wrong compiles (`cr_keywords_1`) read the
//! amount wrongly.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::{Expr, History};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, CopySpell, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value as Num;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 3] = ["Extort", "Afflict", "Storm"];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("cost")) && null(x.get("filter"));
    let unit = plain && null(x.get("amount"));
    Some(match name {
        "Extort" if unit => Ok(extort()),
        "Afflict" if plain => super::amount(x).map(afflict).ok_or_else(refused),
        "Storm" if unit => Ok(storm()),
        "Extort" | "Afflict" | "Storm" => Err(refused()),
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

/// CR 702.40a: a cast trigger of the spell itself that copies it once for each
/// other spell cast before it this turn, by any player. The pended trigger
/// carries the count through this cast (`ctx.event_n`), so a spell cast in
/// response does not move it; one is taken off for this spell. Copies are not
/// cast (CR 707.10), so they add to no count.
fn storm() -> Ability {
    // Wrong lowerings: the tally read as the trigger resolves, or own spells only.
    let tally = |players| Num::Expr(Box::new(Expr::TurnHistory(players, History::SpellsCast)));
    let all = if toggle::on("storm-reads-tally-at-resolution") {
        tally(PlayerSet::All)
    } else if toggle::on("storm-counts-own-spells") {
        tally(PlayerSet::One(PlayerRef::You))
    } else {
        Num::Expr(Box::new(Expr::EventAmount))
    };
    let before = if toggle::on("storm-counts-itself") {
        all
    } else {
        Num::Expr(Box::new(Expr::Sub(all, Num::Fixed(1))))
    };
    Ability::Triggered {
        event: TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::SameObject(ObjRef::Source),
        },
        body: body(vec![Effect::CopySpell(Box::new(CopySpell {
            spell: ObjRef::Source,
            controller: PlayerRef::You,
            times: before,
            retarget: true,
        }))]),
    }
}
