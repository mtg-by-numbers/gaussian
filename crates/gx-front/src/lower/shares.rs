//! `gx-front::lower::shares`: the filters that compare an object with an earlier
//! target: the same name (CR 201.2a), a shared colour (CR 105.2) and a shared card
//! type (CR 205.2a). Compile lowers only a target reference (CR 115.3).

use super::filter::obj_ref;
use super::{Refusal, args, evsubj, kind, shape};
use crate::json::Value;
use gx_ir::filter::{CardType, ColourAmong, Filter, ObjRef, ObjSet, Relation, SetProp, SharedProp};
use gx_ir::statics::StaticCond;

/// The node kind `total_word::share` writes for the later of two targets of one word that have a
/// property in common, or none; never in parsed card data.
pub(super) const ALIKE: &str = "gx-targets-alike";

/// The property named `v`.
fn property(v: Option<&Value>) -> Result<SharedProp, Refusal> {
    match v.and_then(Value::str) {
        Some("Colors") => Ok(SharedProp::Colours),
        Some("CardTypes") => Ok(SharedProp::CardTypes),
        Some("CreatureTypes") => Ok(SharedProp::CreatureTypes),
        // Wrong lowering (scenario mutant, CR 110.4): kindred is one of them.
        Some("PermanentTypes") if crate::toggle::on("kindred-is-a-permanent-type") => {
            Ok(SharedProp::CardTypes)
        }
        Some("PermanentTypes") => Ok(SharedProp::PermanentTypes),
        _ => Err(shape("shared property")),
    }
}

/// The filter of an [`ALIKE`] node with arguments `a` (CR 601.2c).
pub(super) fn alike(a: &Value) -> Result<Filter, Refusal> {
    let ObjRef::Target(first) = obj_ref(a.get("with").unwrap_or(&Value::Null))? else {
        return Err(shape("shares with a reference"));
    };
    let none = a.get("some") == Some(&Value::Bool(false));
    let prop = property(a.get("property"))?;
    Ok(Filter::Alike { prop, first, none })
}

/// Whether [`filter`] reads the kind `k`.
pub(super) fn reads(k: &str) -> bool {
    matches!(
        k,
        "SharesNameWith" | "Shares" | "SharesNameWithAny" | "SharesWithAny"
    ) || k == "SharesNameWithAnother"
        || matches!(k, "SharesMostCommonColor" | "SharesColorWithAny")
}

/// The filter of release kind `k` ([`reads`]) with arguments `a`.
pub(super) fn filter(k: &str, a: &Value) -> Result<Filter, Refusal> {
    if k == "SharesNameWith" {
        // CR 201.2a, 603.2: "with the same name as that spell", in a cast trigger's body.
        if a.get("kind").and_then(Value::str) == Some("EventSubject") && evsubj::in_cast_body() {
            return Ok(Filter::SharesNameWith(ObjRef::EventSubject));
        }
        // CR 607.2a, 607.3: "the exiled card", which is each of them when there are several.
        let one = super::filter::linked_one(a);
        return one.map_or_else(
            || obj_ref(a).map(Filter::SharesNameWith),
            |set| with_set(SetProp::Name, set),
        );
    }
    if k == "SharesNameWithAny" {
        return with_set(SetProp::Name, a);
    }
    if k == "SharesNameWithAnother" {
        // CR 201.2a: the object itself is one of the set, and not another.
        return match with_set(SetProp::Name, a)? {
            Filter::SharesWithSet(p, set) => Ok(Filter::SharesWithOther(p, set)),
            f => Ok(f),
        };
    }
    if k == "SharesWithAny" {
        let p = match a.get("property").and_then(Value::str) {
            Some("LandTypes") => SetProp::LandTypes,
            Some("CreatureTypes") => SetProp::CreatureTypes,
            Some("CardTypes") => SetProp::CardTypes,
            Some("Colors") => SetProp::Colours,
            _ => return Err(shape("shared property")),
        };
        return with_set(p, a.get("with").unwrap_or(&Value::Null));
    }
    if k != "Shares" {
        return colour_among(k, a);
    }
    if let Some(set) = a.get("with").and_then(the_exiled_card)
        && a.get("property").and_then(Value::str) == Some("CardTypes")
    {
        return with_set(SetProp::CardTypes, set);
    }
    let prop = property(a.get("property"))?;
    let with = a.get("with").unwrap_or(&Value::Null);
    if with.get(crate::lower::results::HOW).is_some() {
        let p = match a.get("property").and_then(Value::str) {
            Some("CreatureTypes") => SetProp::CreatureTypes,
            Some("CardTypes") => SetProp::CardTypes,
            Some("Colors") => SetProp::Colours,
            Some("LandTypes") => SetProp::LandTypes,
            _ => return Err(shape("shared property")),
        };
        return with_set(p, with);
    }
    match obj_ref(with)? {
        r @ ObjRef::Target(_) => Ok(Filter::SharesWith(prop, r)),
        // CR 205.3m, 608.2h: a creature type shared with the source's host, now or last known.
        r @ ObjRef::AttachedToSourceLki if prop == SharedProp::CreatureTypes => {
            Ok(Filter::SharesWith(prop, r))
        }
        // CR 205.3m, 603.2, 608.2h: something shared with the object a trigger's event is about.
        r @ ObjRef::EventSubject => Ok(Filter::SharesWith(prop, r)),
        // CR 608.2c, 608.2h: with the object an instruction before this one chose or moved, or paid.
        r @ (ObjRef::Picked(_) | ObjRef::TargetBecame(_) | ObjRef::Paid(0)) => {
            Ok(Filter::SharesWith(prop, r))
        }
        // CR 109.3, 613.4c: something shared with the object a static changes.
        r @ ObjRef::Bound(_) => Ok(Filter::SharesWith(prop, r)),
        // CR 105.2, 205.3m, 608.2h: a creature type or colour shared with the source itself.
        r @ ObjRef::Source if matches!(prop, SharedProp::CreatureTypes | SharedProp::Colours) => {
            Ok(Filter::SharesWith(prop, r))
        }
        _ => Err(shape("shares with a reference")),
    }
}

/// The set of the cards exiled with the source, when `v` is the one card of it (CR 607.2a). With more than
/// one each of them is meant (CR 607.3).
fn the_exiled_card(v: &Value) -> Option<&Value> {
    let a = (kind(v) == Some("Query")).then(|| args(v))?;
    let set = a
        .get("objects")
        .filter(|_| a.get("index").and_then(Value::int) == Some(0))?;
    let with = args(set)
        .get("filter")
        .filter(|_| kind(set) == Some("Zone"))?;
    (kind(with) == Some("ExiledWith") && kind(args(with)) == Some("Source")).then_some(set)
}

/// "Shares `p` with an object of the set `v`" (CR 109.3, 201.2a). The set is one of objects in the
/// game, not of the ones an instruction chose, moved or showed.
fn with_set(p: SetProp, v: &Value) -> Result<Filter, Refusal> {
    if let Some(r) = super::results::set(v) {
        let set = r?;
        return Ok(Filter::SharesWithSet(p, Box::new(set)));
    }
    match super::filter::set(v)? {
        set @ ObjSet::Zone { .. } => Ok(Filter::SharesWithSet(p, Box::new(set))),
        _ => Err(shape("shares with a set")),
    }
}

/// Whether the set `a` is one of permanents, whoever controls them, and the filter on it.
fn permanents(a: &Value) -> Result<(bool, Option<Filter>), Refusal> {
    let set = a.get("args").unwrap_or(&Value::Null);
    let on_battlefield = a.get("kind").and_then(Value::str) == Some("Zone")
        && set.get("kind").and_then(Value::str) == Some("Permanent")
        && set
            .get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Battlefield");
    let inner = set.get("filter").map(super::filter::filter).transpose()?;
    Ok((on_battlefield, inner))
}

/// A static's condition `c` on the colours of permanents: "[colour] is the most common color among all permanents or is
/// tied for most common" (CR 105.1), without the tie or of another set a shape refusal; or "they all
/// share a color" (CR 105.2): as many of a set as there are in it have a colour in common. `None` where
/// something else is asked.
pub(super) fn colours(c: &Value) -> Result<Option<StaticCond>, Refusal> {
    let a = args(c);
    let set = a.get("objects");
    if kind(c) == Some("MostCommonColor") {
        super::statics::cond_keys(a, &["color", "objects", "tied"])?;
        let all = set.map(permanents).transpose()? == Some((true, Some(Filter::Any)));
        let tied = matches!(a.get("tied"), Some(Value::Bool(true)));
        let colour = a.get("color").and_then(super::enter::colour_word);
        let colour = colour.filter(|_| all && tied);
        let colour = colour.ok_or_else(|| shape("most common colour"))?;
        return Ok(Some(StaticCond::MostCommonColour(colour)));
    }
    let some = a
        .get("constraints")
        .filter(|_| kind(c) == Some("SubsetMeets"));
    let [of] = some.and_then(Value::arr).unwrap_or(&[]) else {
        return Ok(None);
    };
    if of.get("CommonProperty").and_then(Value::str) != Some("Colors") {
        return Ok(None);
    }
    let n = a.get("amount").filter(|n| kind(n) == Some("CountObjects"));
    let counted = n.map(|n| permanents(args(n))).transpose()?;
    let equal = a.get("comparison").and_then(Value::str) == Some("Equal");
    match set.map(permanents).transpose()? {
        every if !equal || every != counted => Err(shape("colour shared by some")),
        Some((true, Some(of))) => Ok(Some(StaticCond::ShareColour(Box::new(of)))),
        _ => Err(shape("colour shared by some")),
    }
}

/// "Shares a colour with the most common colour among all permanents" (`SharesMostCommonColor`) or
/// "with a creature you control" (`SharesColorWithAny`; CR 105.1, 105.2, 109.4): `a` holds the set,
/// which must be exactly that; any other set is a shape refusal.
fn colour_among(k: &str, a: &Value) -> Result<Filter, Refusal> {
    let (on_battlefield, inner) = permanents(a)?;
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
