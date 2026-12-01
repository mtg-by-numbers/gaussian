//! `gx-front::lower::cycling`: the cycling lowering family: abilities that work from a zone other than the battlefield, such as cycling (CR 702.29).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Ability::Scoped` of the hand wrapping an `Activated` ability | `Ability::Scoped` (`Scoped { zone: Hand, .. }`) | 113.6b |
//! | `ActivationOrigin::Cycling` (a search included: typecycling) | `Scoped.cycling` | 702.29a, 702.29e |
//! | `DiscardKind::Cycling` | a kind this family owns; the event itself is the discard family's | 702.29c |
//!
//! The wrapped ability lowers through `super::ability::ability` as any
//! activated one; its cost must discard the source itself (the usual
//! cycling shape, and what keeps a battlefield permanent that carries the
//! same ability from ever paying it, CR 113.6b). Refused by name:
//!
//! | Refusal | Stops |
//! |---|---|
//! | `shape:scoped <zone>` | a zone other than the hand, one name per zone (`graveyard`, `exile`, `stack`, `command`); several zones: `shape:scoped zones` |
//! | `shape:scoped condition` | a scope with a condition |
//! | `shape:scoped <kind>` | a wrapped ability that is not an activated one (`triggered`, `static`, ...) |
//! | `shape:scoped mana` | a mana ability (CR 605.1a) |
//! | `shape:scoped tap` | a `{T}` cost (a card in a hand has no tapped state) |
//! | `shape:scoped without discarding itself` | a hand ability whose cost does not discard the source |
//! | `ActivationOrigin::<kind>` | an origin other than ordinary or cycling |
//!
//! Typecycling's search body lowers through `super::library` once it takes
//! the search; until then the card refuses by that op's name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef};
use gx_ir::scoped::{ScopeZone, Scoped};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Ability::Scoped",
    "ActivationOrigin::Cycling",
    "DiscardKind::Cycling",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cycling/1";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The ability a `Scoped` ability's arguments `x` lower to (`super::ability::ability`'s `Scoped` arm): always an answer, so each refusal names its shape.
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    Some(scoped(x))
}

/// The zone of the scope: the hand alone.
fn zone(x: &Value) -> Result<ScopeZone, Refusal> {
    match field(x, "zones").arr().unwrap_or(&[]) {
        [z] => match z.str() {
            Some("Hand") => Ok(ScopeZone::Hand),
            Some(other) => Err(shape(&format!("scoped {}", other.to_ascii_lowercase()))),
            None => Err(shape("scoped zone")),
        },
        _ => Err(shape("scoped zones")),
    }
}

/// `a` (an `Activated` ability) with its origin set to `Ordinary`, so the
/// shared lowering takes it; cycling's meaning is kept in `Scoped.cycling`.
fn ordinary(a: &Value) -> Value {
    let Some(members) = a.obj() else {
        return a.clone();
    };
    Value::Obj(
        members
            .iter()
            .map(|(k, v)| match (k.as_str(), v.obj()) {
                ("args", Some(inner)) => (
                    k.clone(),
                    Value::Obj(
                        inner
                            .iter()
                            .map(|(n, w)| match n.as_str() {
                                "origin" => (n.clone(), Value::Str("Ordinary".into())),
                                _ => (n.clone(), w.clone()),
                            })
                            .collect(),
                    ),
                ),
                _ => (k.clone(), v.clone()),
            })
            .collect(),
    )
}

/// Whether the cost discards the source itself, the one card (CR 702.29a).
fn discards_itself(parts: &[CostPart]) -> bool {
    parts.iter().any(|p| {
        matches!(
            p,
            CostPart::Discard {
                count: 1,
                filter: Filter::SameObject(ObjRef::Source),
                random: false,
            }
        )
    })
}

fn scoped(x: &Value) -> Result<Ability, Refusal> {
    let zone = zone(x)?;
    if !null(x.get("condition")) {
        return Err(shape("scoped condition"));
    }
    let inner = field(x, "ability");
    if kind(inner) != Some("Activated") {
        return Err(shape(&format!(
            "scoped {}",
            kind(inner).unwrap_or("?").to_ascii_lowercase()
        )));
    }
    let origin = field(args(inner), "origin");
    let cycling = match origin.str() {
        Some("Ordinary") => false,
        _ if origin.get("Cycling").is_some() => true,
        _ => {
            let name = origin.str().or_else(|| {
                origin
                    .obj()
                    .and_then(|o| o.first())
                    .map(|(k, _)| k.as_str())
            });
            return Err(format!("ActivationOrigin::{}", name.unwrap_or("?")));
        }
    };
    let lowered = if cycling {
        super::ability::ability(&ordinary(inner))?
    } else {
        super::ability::ability(inner)?
    };
    let Ability::Activated { cost, body, .. } = &lowered else {
        return Err(shape("scoped ability"));
    };
    if body.effects.iter().any(|e| matches!(e, Effect::AddMana(_))) {
        return Err(shape("scoped mana"));
    }
    if cost.parts.contains(&CostPart::Tap) {
        return Err(shape("scoped tap"));
    }
    if !discards_itself(&cost.parts) {
        return Err(shape("scoped without discarding itself"));
    }
    Ok(Ability::Scoped(Box::new(Scoped {
        zone,
        cycling,
        ability: lowered,
    })))
}
