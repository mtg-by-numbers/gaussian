//! `gx-front::lower::casting::xcost`: the parts of a spell's additional cost
//! that pay the X announced with the spell, though no mana symbol shows it
//! (CR 107.3a, 601.2b): "discard X cards" ([`CostPart::Announced`]) and "exile X
//! cards from your graveyard".
//!
//! Only an `AdditionalCost` reads them: the shared cost lowering
//! (`ability::cost_part`) keeps its refusals, so an activated ability's "discard
//! X cards" stays `shape:discard count` and its X exile `shape:cost move count`.
//! A random discard of X and a part that names a target stay refused.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#algorithms).

use crate::json::Value;
use crate::lower::filter::{filter, set};
use crate::lower::{Refusal, empty, kind, shape};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};

/// The cost `c`, its parts lowered with this module's first and the shared
/// cost lowering for the rest.
pub(super) fn cost(c: &Value) -> Result<Cost, Refusal> {
    let parts = c.get("parts").and_then(Value::arr).unwrap_or(&[]);
    Ok(Cost {
        parts: parts
            .iter()
            .map(|p| part(p).unwrap_or_else(|| crate::lower::ability::cost_part(p)))
            .collect::<Result<_, _>>()?,
    })
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn is_x(c: &Value) -> bool {
    kind(c) == Some("AnnouncedX")
}

/// `p` as an X part, or `None` for any other part (the shared lowering's).
fn part(p: &Value) -> Option<Result<CostPart, Refusal>> {
    let (k, a) = match p.obj()? {
        [(k, a)] => (k.as_str(), a),
        _ => return None,
    };
    match k {
        // CR 701.9a, 107.3a: not at random; a random discard of X stays refused.
        "Discard"
            if is_x(field(a, "count")) && !matches!(a.get("random"), Some(Value::Bool(true))) =>
        {
            Some(filter(field(a, "filter")).map(|filter| {
                CostPart::times_x(CostPart::Discard {
                    count: 1,
                    filter,
                    random: false,
                })
            }))
        }
        "Move" => exile_x(a),
        // CR 701.68a, 107.3a.
        "Keyword" if field(a, "action").str() == Some("Blight") && is_x(field(a, "amount")) => {
            Some(Ok(CostPart::times_x(CostPart::Blight(1))))
        }
        _ => None,
    }
}

/// "Exile X cards from your graveyard" (CR 406.2, 107.3a): one selection of
/// the caster's graveyard, `Exactly(AnnouncedX)`, to face-up exile.
fn exile_x(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let [sel] = field(a, "selections").arr()? else {
        return None;
    };
    let x = field(sel, "choose").get("Exactly").is_some_and(is_x);
    let dest = field(a, "destination").get("Exile")?;
    if !x
        || field(dest, "visibility").str() != Some("FaceUp")
        || !empty(dest.get("arrival").and_then(|r| r.get("counters")))
        || !empty(dest.get("arrival").and_then(|r| r.get("states")))
    {
        return None;
    }
    Some(set(field(sel, "objects")).and_then(|set| match &set {
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players,
            ..
        } if *players == Some(PlayerSet::One(PlayerRef::You)) => {
            Ok(CostPart::times_x(CostPart::Move {
                set,
                count: 1,
                to: Destination::Exile,
            }))
        }
        _ => Err(shape("additional cost parts")),
    }))
}
