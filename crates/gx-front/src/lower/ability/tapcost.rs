//! `gx-front::lower::ability::tapcost`: a cost that taps other permanents,
//! "tap three untapped Zombies you control" (CR 602.2b) and crew or saddle N
//! (CR 702.122a, 702.171a), lowered to [`CostPart::TapUntapped`] and
//! [`CostPart::TapPower`].
//!
//! | Parser shape | Lowers to |
//! |---|---|
//! | `ChangeTapState { tapped: true, selections: [one, choose: Exactly(Constant n)] }` | `TapUntapped { count, set }` |
//! | `ChangeTapState { tapped: true, selections: [one, choose: Exactly(AnnouncedX)] }` | `TapX { set }` (the X no mana symbol shows, CR 107.3a, 601.2b) |
//! | `ChangeTapState { tapped: true, selections: [`One(AttachedTo(Source))`, choose: null] }` | `TapHost` ("tap enchanted creature", CR 701.26a) |
//! | `Constrained { constraints: [one total power >= N], part: the ChangeTapState above with `AnyNumber` }` | `TapPower { power, set }` |
//!
//! The `Not Tapped` atom goes: the leg taps untapped permanents only
//! (CR 602.2b, 702.122a). The set must be a battlefield zone set the
//! activator controls: the engine's leg taps the activator's permanents, so a
//! tap of an opponent's permanent or of one designated object is not a shape
//! this lowering can carry (`shape:tap cost`).
//!
//! A `ChangeTapState` with `tapped: false` is "untap this" (CR 107.6) and is
//! left to the shared arm, which takes only the `{Q}` symbol; a count of
//! `AnyNumber` outside crew's power constraint stays refused by that count's
//! name, because that count lowers in this one cost position only.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::set;
use super::{Refusal, args, field, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// The cost part `k` with arguments `a` lowers to, or `None` for another
/// key's arm.
pub(super) fn part(k: &str, a: &Value) -> Option<Result<CostPart, Refusal>> {
    match k {
        // `tapped: false` is the shared arm's "untap this" (CR 107.6).
        "ChangeTapState" if taps(a) => Some(tap(a)),
        "Constrained" => Some(power(a)),
        _ => None,
    }
}

/// Whether the change taps (`tapped: true`).
fn taps(a: &Value) -> bool {
    matches!(a.get("tapped"), Some(Value::Bool(true)))
}

/// A `Constant` count of at most 255 objects (CR 107.1).
fn constant(v: &Value) -> Option<u8> {
    (kind(v) == Some("Constant"))
        .then(|| args(v).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
}

/// The one selection of a tap, after every presentation field that could
/// change its meaning: a `symbol` cost taps by symbol, not by a set of the
/// activator's objects (CR 107.5).
fn one_selection(a: &Value) -> Result<&Value, Refusal> {
    if matches!(a.get("symbol"), Some(Value::Bool(true))) {
        return Err(shape("tap cost"));
    }
    match field(a, "selections").arr() {
        Some([sel]) => Ok(sel),
        _ => Err(shape("tap cost")),
    }
}

/// Whether `f` says the objects are the activator's ("you control",
/// CR 109.5): the leg taps only its activator's permanents, so a filter that
/// leaves it open, or says the opposite, is not a shape it can carry. Only a
/// conjunction is searched, so "you don't control" never counts.
fn controls(f: &Filter) -> bool {
    let you = Filter::Controller(Relation::You);
    match f {
        x if *x == you => true,
        Filter::AllOf(v) => v.iter().any(controls),
        _ => false,
    }
}

/// Drops every atom equal to `drop` from a conjunction at any depth,
/// collapsing what is left.
fn without(f: Filter, drop: &Filter) -> Filter {
    if f == *drop {
        return Filter::Any;
    }
    let Filter::AllOf(v) = f else {
        return f;
    };
    let mut rest: Vec<Filter> = v
        .into_iter()
        .map(|x| without(x, drop))
        .filter(|x| *x != Filter::Any)
        .collect();
    match rest.len() {
        0 => Filter::Any,
        1 => rest.pop().unwrap_or(Filter::Any),
        _ => Filter::AllOf(rest),
    }
}

/// The objects a tap cost picks from: a shared battlefield zone set the
/// activator controls. `untapped` drops the "not tapped" atom, which the leg
/// itself enforces (CR 602.2b).
fn tap_set(v: &Value, untapped: bool) -> Result<ObjSet, Refusal> {
    let set = set(v)?;
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players,
        filter,
    } = set
    else {
        return Err(shape("tap cost"));
    };
    if !(players.is_none() || players == Some(PlayerSet::One(PlayerRef::You))) || !controls(&filter)
    {
        return Err(shape("tap cost"));
    }
    let not_tapped = Filter::Not(Box::new(Filter::Tapped));
    let filter = if untapped {
        without(filter, &not_tapped)
    } else {
        filter
    };
    Ok(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    })
}

/// Why a count refuses: "any number" is a count this module lowers only as
/// crew's power tap (CR 702.122a), so elsewhere it keeps its own name.
fn count_refusal(c: &Value) -> Refusal {
    match c.str() {
        Some("AnyNumber") => "Count::AnyNumber".to_owned(),
        _ => shape("tap cost"),
    }
}

/// "Tap enchanted creature" (CR 602.2b, 701.26a): the one object the source is
/// attached to, no set and no count.
fn is_host(sel: &Value) -> bool {
    let one = field(sel, "objects");
    let host = args(one);
    kind(one) == Some("One")
        && kind(host) == Some("AttachedTo")
        && kind(args(host)) == Some("Source")
        && field(sel, "choose").is_null()
}

/// "Tap `count` untapped objects of the set you control" (CR 602.2b).
fn tap(a: &Value) -> Result<CostPart, Refusal> {
    let sel = one_selection(a)?;
    if is_host(sel) {
        return Ok(CostPart::TapHost);
    }
    let choose = field(sel, "choose");
    if choose.get("Exactly").and_then(kind) == Some("AnnouncedX") {
        return Ok(CostPart::TapX {
            set: tap_set(field(sel, "objects"), true)?,
        });
    }
    let Some(count) = constant(choose.get("Exactly").unwrap_or(&Value::Null)) else {
        return Err(count_refusal(choose));
    };
    Ok(CostPart::TapUntapped {
        count,
        set: tap_set(field(sel, "objects"), true)?,
    })
}

/// A crew ability's resolution ends with its Vehicle becoming crewed (CR 702.122e), which
/// a "whenever this Vehicle becomes crewed" trigger hears; any other ability is unchanged.
pub(super) fn crewed(a: Ability, crew: bool) -> Ability {
    match a {
        Ability::Activated {
            cost,
            limits,
            mut body,
        } if crew => {
            body.effects
                .push(Effect::KeywordAct(Box::new(KeywordAct::BecomeCrewed)));
            Ability::Activated { cost, limits, body }
        }
        a => a,
    }
}

/// Crew N's cost (CR 702.122a): "tap any number of untapped objects of the
/// set you control with total power N or more".
fn power(a: &Value) -> Result<CostPart, Refusal> {
    let Some([c]) = field(a, "constraints").arr() else {
        return Err(shape("tap cost"));
    };
    let Some([(k, tp)]) = c.obj() else {
        return Err(shape("tap cost"));
    };
    if k != "TotalProperty"
        || field(tp, "property").str() != Some("Power")
        || field(tp, "comparison").str() != Some("GreaterOrEqual")
    {
        return Err(shape("tap cost"));
    }
    let Some(power) = constant(field(tp, "amount")) else {
        return Err(shape("tap cost"));
    };
    let Some([(k, inner)]) = field(a, "part").obj() else {
        return Err(shape("tap cost"));
    };
    if k != "ChangeTapState" || !taps(inner) {
        return Err(shape("tap cost"));
    }
    let sel = one_selection(inner)?;
    if field(sel, "choose").str() != Some("AnyNumber") {
        return Err(shape("tap cost"));
    }
    Ok(CostPart::TapPower {
        power,
        set: tap_set(field(sel, "objects"), false)?,
    })
}

/// How many `choose: "AnyNumber"` counts the ability value `v` holds.
fn any_number(v: &Value) -> usize {
    match v {
        Value::Obj(entries) => entries
            .iter()
            .map(|(k, x)| {
                usize::from(k == "choose" && x.str() == Some("AnyNumber")) + any_number(x)
            })
            .sum(),
        Value::Arr(items) => items.iter().map(any_number).sum(),
        _ => 0,
    }
}

/// The "any number"s of the crew abilities `v` holds below it, each an
/// `Activated` value whose own cost [`handles_own`] takes: the crew of a
/// Vehicle token recipe the ability creates (CR 702.122a), a crew a static
/// grants beside other changes (CR 613.1f) or one a copy's exception adds
/// (CR 707.9a).
fn nested_crews(v: &Value) -> usize {
    match v {
        Value::Obj(_) if kind(v) == Some("Activated") && handles_own(v) => any_number(v),
        Value::Obj(entries) => entries.iter().map(|(_, x)| nested_crews(x)).sum(),
        Value::Arr(items) => items.iter().map(nested_crews).sum(),
        _ => 0,
    }
}

/// Whether the ability value `a`'s own cost is exactly crew's power tap, so
/// a `Count::AnyNumber` in it is the one position that count lowers. It is
/// also the crew cost of each crew ability `a` holds (a token recipe's, a
/// static's grant, a copy exception's; CR 702.122a), when those are every
/// "any number" in it. Any other "any number" in the same ability — a
/// sacrifice, a recipe that is not a crew — keeps the count's refusal, so
/// `judge` may not leave the kind out of its missing set. The other parts
/// around the crew refuse or lower by their own kinds.
pub(crate) fn handles(a: &Value) -> bool {
    if handles_own(a) {
        return true;
    }
    let crews = nested_crews(a);
    crews > 0 && any_number(a) == crews
}

/// [`handles`] without the token recipes: `a`'s own crew cost.
fn handles_own(a: &Value) -> bool {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        let Some(inner) = args(a).get("ability") else {
            return false;
        };
        a = inner;
    }
    // CR 613.1f, 702.122a: a static that grants exactly one such ability.
    if kind(a) == Some("Static") {
        let changes = field(args(a), "changes").arr().unwrap_or(&[]);
        return matches!(changes, [g] if kind(g) == Some("GrantAbility")
            && handles_own(args(g)) && any_number(a) == 1);
    }
    if kind(a) != Some("Activated") {
        return false;
    }
    let parts = field(args(a), "cost")
        .get("parts")
        .and_then(Value::arr)
        .unwrap_or(&[]);
    let crew = parts
        .iter()
        .filter(|p| {
            matches!(p.obj(), Some([(k, v)]) if part(k, v).is_some_and(|r| matches!(r, Ok(CostPart::TapPower { .. }))))
        })
        .count();
    crew == 1 && any_number(a) == crew
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn json(s: &str) -> Value {
        parse(s.as_bytes()).expect("sample JSON parses")
    }

    const CREW: &str = r#"{"kind":"Activated","args":{"body":{"instructions":[]},"cost":{"parts":[{"Constrained":{"constraints":[{"TotalProperty":{"amount":{"args":3,"kind":"Constant"},"comparison":"GreaterOrEqual","property":"Power"}}],"part":{"ChangeTapState":{"selections":[{"choose":"AnyNumber","objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}}}]},"origin":"Crew"}}"#;

    /// CR 702.122a: crew's own cost is the one position `AnyNumber` lowers.
    #[test]
    fn a_crew_cost_handles_its_any_number() {
        assert!(handles(&json(CREW)));
    }

    /// CR 613.1f: a static granting crew lowers its own "any number" too,
    /// beside other changes, which refuse or lower by their own kinds.
    #[test]
    fn a_static_granting_crew_handles_it() {
        let st = format!(
            r#"{{"kind":"Static","args":{{"affected":null,"changes":[{{"kind":"GrantAbility","args":{CREW}}}],"kind":"Ordinary"}}}}"#
        );
        assert!(handles(&json(&st)));
        let two = format!(
            r#"{{"kind":"Static","args":{{"changes":[{{"kind":"GrantAbility","args":{CREW}}},{{"kind":"GrantKeyword","args":{{"kind":"Flying"}}}}]}}}}"#
        );
        assert!(handles(&json(&two)), "a second change is not a count");
        let sac = format!(
            r#"{{"kind":"Static","args":{{"changes":[{{"kind":"GrantAbility","args":{CREW}}},{{"kind":"X","args":{{"choose":"AnyNumber"}}}}]}}}}"#
        );
        assert!(!handles(&json(&sac)), "a second any-number is not crew's");
    }

    /// CR 707.9a, 702.122a: a copy's exception that adds crew lowers its count.
    #[test]
    fn a_copy_exception_adding_crew_handles_it() {
        let copy = format!(
            r#"{{"kind":"Replacement","args":{{"change":{{"Entry":{{"CopyOf":{{"exceptions":[{{"kind":"SetCardTypes","args":["Artifact"]}},{{"kind":"AddAbilities","args":[{CREW}]}}]}}}}}}}}}}"#
        );
        assert!(handles(&json(&copy)));
    }

    /// Another key, or a second "any number", keeps the count's refusal.
    #[test]
    fn any_other_shape_does_not() {
        assert!(!handles(&json(r#"{"kind":"Triggered","args":{}}"#)));
        let twinned = CREW.replace(
            r#""body":{"instructions":[]}"#,
            r#""body":{"instructions":[{"args":{"choose":"AnyNumber"},"kind":"Effect"}]}"#,
        );
        assert!(
            !handles(&json(&twinned)),
            "a second any-number is not crew's"
        );
    }
}
