//! `gx-front::lower::shares`: the filters that compare an object with an earlier
//! target: the same name (CR 201.2a), a shared colour (CR 105.2) and a shared card
//! type (CR 205.2a). Compile lowers only a target reference (CR 115.3).

use super::filter::obj_ref;
use super::{Refusal, evsubj, shape};
use crate::json::Value;
use gx_ir::filter::{CardType, ColourAmong, Filter, ObjRef, Relation, SharedProp};

/// The release kinds [`filter`] lowers.
pub(super) const KINDS: [&str; 4] = [
    "SharesNameWith",
    "Shares",
    "SharesMostCommonColor",
    "SharesColorWithAny",
];

/// The filter of release kind `k` (`SharesNameWith` or `Shares`) with arguments `a`.
pub(super) fn filter(k: &str, a: &Value) -> Result<Filter, Refusal> {
    if k == "SharesNameWith" {
        // CR 201.2a, 603.2: "with the same name as that spell", in a cast trigger's body.
        if a.get("kind").and_then(Value::str) == Some("EventSubject") && evsubj::in_cast_body() {
            return Ok(Filter::SharesNameWith(ObjRef::EventSubject));
        }
        return Ok(Filter::SharesNameWith(obj_ref(a)?));
    }
    if k != "Shares" {
        return colour_among(k, a);
    }
    let prop = match a.get("property").and_then(Value::str) {
        Some("Colors") => SharedProp::Colours,
        Some("CardTypes") => SharedProp::CardTypes,
        Some("CreatureTypes") => SharedProp::CreatureTypes,
        _ => return Err(shape("shared property")),
    };
    match obj_ref(a.get("with").unwrap_or(&Value::Null))? {
        r @ ObjRef::Target(_) => Ok(Filter::SharesWith(prop, r)),
        // CR 205.3m, 608.2h: a creature type shared with the source's host, now or last known.
        r @ ObjRef::AttachedToSourceLki if prop == SharedProp::CreatureTypes => {
            Ok(Filter::SharesWith(prop, r))
        }
        // CR 205.3m, 603.2, 608.2h: a creature type shared with the object a trigger's event is about.
        r @ ObjRef::EventSubject if prop == SharedProp::CreatureTypes => {
            Ok(Filter::SharesWith(prop, r))
        }
        // CR 205.3m, 608.2h: a creature type shared with the source itself, now or last known.
        r @ ObjRef::Source if prop == SharedProp::CreatureTypes => Ok(Filter::SharesWith(prop, r)),
        _ => Err(shape("shares with a reference")),
    }
}

/// Whether `a` (a `Shares`'s arguments) compares creature types with the source's
/// current-or-last-known host (CR 205.3m, 608.2h).
pub(super) fn on_host_types(a: &Value) -> bool {
    let w = a.get("with").unwrap_or(&Value::Null);
    a.get("property").and_then(Value::str) == Some("CreatureTypes")
        && w.get("kind").and_then(Value::str) == Some("AttachedToCurrentOrLastKnown")
        && w.get("args")
            .and_then(|x| x.get("kind"))
            .and_then(Value::str)
            == Some("Source")
}

/// "Shares a colour with the most common colour among all permanents" (`SharesMostCommonColor`) or
/// "with a creature you control" (`SharesColorWithAny`; CR 105.1, 105.2, 109.4): `a` holds the set,
/// which must be exactly that; any other set is a shape refusal.
fn colour_among(k: &str, a: &Value) -> Result<Filter, Refusal> {
    let set = a.get("args").unwrap_or(&Value::Null);
    let on_battlefield = a.get("kind").and_then(Value::str) == Some("Zone")
        && set.get("kind").and_then(Value::str) == Some("Permanent")
        && set
            .get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Battlefield");
    let inner = set.get("filter").map(super::filter::filter).transpose()?;
    let yours = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    match (k, inner) {
        ("SharesMostCommonColor", Some(Filter::Any)) if on_battlefield => {
            Ok(Filter::SharesColourAmong(ColourAmong::MostCommonPermanents))
        }
        ("SharesColorWithAny", Some(f)) if on_battlefield && f == yours => {
            Ok(Filter::SharesColourAmong(ColourAmong::YourCreatures))
        }
        _ => Err(shape("colour among set")),
    }
}
