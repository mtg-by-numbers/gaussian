//! Dash (CR 702.109a), blitz (CR 702.152a), warp (CR 702.185a) and sneak (CR 702.190a): an
//! alternative cost with a rider on the permanent the spell becomes.
//!
//! CR 702.109a: "Dash [cost]" means an alternative cost to cast the spell; if
//! it was paid, the permanent returns to its owner's hand at the next end
//! step and has haste. CR 702.152a: blitz is the same with a sacrifice
//! instead of the return, and a draw when it dies. CR 702.185a: warp is offered only from
//! the hand, grants no haste, and exiles the permanent at the beginning of
//! the next end step with permission for its owner to cast it from exile on
//! a later turn. CR 702.190a-b: sneak is paid with the return of an unblocked creature in the
//! declare blockers step, and the permanent enters tapped and attacking.
//!
//! One printed ability lowers to the alternative cost
//! (`Casting::AlternativeCost`, by `lower::casting::alternative`, so a cost
//! part it does not take refuses by that family's name), then the rider
//! (`Casting::DashRider`, `Casting::BlitzRider` or `Casting::WarpRider`,
//! which the engine reads as the spell resolves:
//! `gx-core::control::cast::origin::rider`), and for blitz
//! a dies trigger whose "if" is [`Cond::AltCostPaid`] (CR 603.4: the ability
//! exists only while the blitz cost was paid; a leaves-the-battlefield
//! trigger reads the permanent as it last existed, CR 603.10a). The wrong
//! compiles (`cr_compile_kw2b`) drop the rider or the draw trigger.

use super::super::kw3::beam::with_return;
use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::lower::presented;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::casting::{AltCost, Casting};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

/// The mechanic names this module lowers (`WarpX`: a warp cost with `{X}`, CR 107.3b).
pub const NAMES: [&str; 5] = ["Dash", "Blitz", "Warp", "WarpX", "Sneak"];

/// The abilities a printed dash or blitz ability `a` lowers to, or `None`
/// when `a` is neither. A cost the alternative-cost family refuses, or an
/// amount or filter on the node, refuses `engine:mechanic <name>` or that
/// family's name.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let a = presented(a);
    let x = args(a);
    let name = x.get("mechanic").and_then(Value::str)?;
    if kind(a) != Some("Mechanic") || !NAMES.contains(&name) {
        return None;
    }
    let refused = || Some(Err(format!("engine:mechanic {name}")));
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return refused();
    }
    if name == "Sneak" {
        // CR 509.1h, 702.190a: an unblocked creature the caster controls goes back.
        let unblocked = Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Attacking,
            Filter::Unblocked,
        ]);
        return Some(with_return(x, name, unblocked, Destination::Hand).map(|c| {
            [Casting::AlternativeCost(Box::new(c)), Casting::SneakRider]
                .map(|c| Ability::Casting(Box::new(c)))
                .into()
        }));
    }
    let Some(cost) = x.get("cost").filter(|c| !c.is_null()) else {
        return refused();
    };
    let blitz = name == "Blitz";
    let warp = matches!(name, "Warp" | "WarpX");
    Some(crate::lower::casting::alternative(cost).map(|c| {
        let mut out = vec![Ability::Casting(Box::new(c))];
        let (rider, dropped) = if blitz {
            (Casting::BlitzRider, "blitz-rider-dropped")
        } else if warp {
            (Casting::WarpRider, "warp-rider-dropped")
        } else {
            (Casting::DashRider, "dash-rider-dropped")
        };
        if !toggle::on(dropped) {
            out.push(Ability::Casting(Box::new(rider)));
        }
        if blitz && !toggle::on("blitz-draw-dropped") {
            out.push(draw());
        }
        out
    }))
}

/// Whether this module lowers mechanic `m`.
pub fn lowers(m: &str) -> bool {
    NAMES.contains(&m)
}

/// Blitz's "When this creature dies, draw a card", held while the blitz cost
/// was paid (CR 702.152a, 603.4, 603.10a).
fn draw() -> Ability {
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![
                Effect::Intervening(Cond::AltCostPaid(AltCost::Blitz)),
                Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1)),
            ],
            ..Default::default()
        },
    }
}
