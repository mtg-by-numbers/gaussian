//! `gx-front::lower::ability::tapcost`: a cost that taps other permanents,
//! "tap three untapped Zombies you control" (CR 602.2b) and crew or saddle N
//! (CR 702.122a, 702.171a), lowered to [`CostPart::TapUntapped`] and
//! [`CostPart::TapPower`].
//!
//! | Parser shape | Lowers to |
//! |---|---|
//! | `ChangeTapState { tapped: true, selections: [one, choose: Exactly(Constant n)] }` | `TapUntapped { count, set }` |
//! | `ChangeTapState { tapped: true, selections: [one, choose: Exactly(AnnouncedX)] }` | `Announced { X, TapUntapped }` (the X no mana symbol shows, CR 107.3a, 601.2b) |
//! | `ChangeTapState { tapped: false, selections: [a set, choose: Exactly(Constant n)] }` | `UntapTapped { count, set }` (CR 701.26b) |
//! | `ChangeTapState { tapped: true, selections: [`One(AttachedTo(Source))`, choose: null] }` | `TapHost` ("tap enchanted creature", CR 701.26a) |
//! | `Constrained { constraints: [one total power >= N], part: the ChangeTapState above with `AnyNumber` }` | `TapPower { power, set, of: Neither }`, or `Crew` in a crew ability ([`crewed`]) |
//! | `Constrained { constraints: [different names, a common name or owner, or one total mana value >= N], part }` | `Together { part, how }` |
//! | `Teamwork(N)` | `TapPower { power: N, set: creatures you control, of: Neither }` (CR 702.194a) |
//! | `Mechanic { mechanic: Saddle, amount: N }` ([`saddle`]) | an activated ability at sorcery speed: `TapPower { power: N, set: other creatures you control, of: Saddle }`, then `Become(Saddled)` |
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
use super::{Refusal, args, field, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, Limits};
use gx_ir::cost::{Cost, CostPart, PowerTap, Together};
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// The cost part `k` with arguments `a` lowers to, or `None` for another
/// key's arm.
pub(super) fn part(k: &str, a: &Value) -> Option<Result<CostPart, Refusal>> {
    match k {
        // `tapped: false` of the source is the shared arm's "untap this" (CR 107.6).
        "ChangeTapState" if taps(a) => Some(tap(a)),
        "ChangeTapState" => untap(a),
        "Constrained" => Some(together(a).unwrap_or_else(|| power(a))),
        // CR 702.194a: teamwork N taps creatures the caster controls.
        "Teamwork" => Some(
            (a.int().and_then(|n| u8::try_from(n).ok()))
                .map(|n| creatures(n, PowerTap::Neither, Vec::new()))
                .ok_or_else(|| shape("tap cost")),
        ),
        _ => None,
    }
}

/// Whether the change taps (`tapped: true`).
fn taps(a: &Value) -> bool {
    matches!(a.get("tapped"), Some(Value::Bool(true)))
}

/// A `Constant` count of at most 255 objects (CR 107.1).
fn constant(v: &Value) -> Option<u8> {
    crate::lower::constant(v).and_then(|n| u8::try_from(n).ok())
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
/// activator controls. The atom `held`, "not tapped" or "tapped", is dropped: the
/// leg itself enforces it (CR 602.2b).
fn tap_set(v: &Value, held: Option<&Filter>) -> Result<ObjSet, Refusal> {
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
    let filter = match held {
        Some(held) => without(filter, held),
        None => filter,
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

/// "Untap `count` tapped objects of the set you control" (CR 602.2b, 701.26b): the leg itself takes only
/// tapped ones. `None` where no number of a set is chosen.
fn untap(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let sel = one_selection(a).ok()?;
    let count = constant(field(sel, "choose").get("Exactly")?)?;
    let set = tap_set(field(sel, "objects"), Some(&Filter::Tapped));
    Some(set.map(|set| CostPart::UntapTapped { count, set }))
}

/// "Tap `count` untapped objects of the set you control" (CR 602.2b).
fn tap(a: &Value) -> Result<CostPart, Refusal> {
    let sel = one_selection(a)?;
    if is_host(sel) {
        return Ok(CostPart::TapHost);
    }
    let not_tapped = Filter::Not(Box::new(Filter::Tapped));
    let choose = field(sel, "choose");
    if choose.get("Exactly").and_then(kind) == Some("AnnouncedX") {
        return Ok(CostPart::times_x(CostPart::TapUntapped {
            count: 1,
            set: tap_set(field(sel, "objects"), Some(&not_tapped))?,
        }));
    }
    let Some(count) = constant(choose.get("Exactly").unwrap_or(&Value::Null)) else {
        return Err(count_refusal(choose));
    };
    Ok(CostPart::TapUntapped {
        count,
        set: tap_set(field(sel, "objects"), Some(&not_tapped))?,
    })
}

/// A crew ability's cost is told as crew's (CR 702.122b), and its resolution ends with its Vehicle
/// becoming crewed (CR 702.122e), which a "whenever this Vehicle becomes crewed" trigger hears;
/// any other ability is unchanged.
pub(super) fn crewed(a: Ability, crew: bool) -> Ability {
    match a {
        Ability::Activated {
            mut cost,
            limits,
            mut body,
        } if crew => {
            for part in &mut cost.parts {
                if let CostPart::TapPower { of, .. } = part {
                    *of = PowerTap::Crew;
                }
            }
            body.effects
                .push(Effect::KeywordAct(Box::new(KeywordAct::BecomeCrewed)));
            Ability::Activated { cost, limits, body }
        }
        a => a,
    }
}

/// A cost part whose objects have to go together in one way; `None` for what [`power`] reads.
fn together(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let [c] = field(a, "constraints").arr()? else {
        return None;
    };
    let how = match (c.str(), c.obj()) {
        (Some("DifferentNames"), _) => Together::DifferentNames,
        (_, Some([(k, of)])) if k == "CommonProperty" => match of.str() {
            Some("Names") => Together::SameName,
            Some("Owners") => Together::OneOwner,
            _ => return None,
        },
        (_, Some([(k, t)]))
            if k == "TotalProperty"
                && field(t, "property").str() == Some("ManaValue")
                && field(t, "comparison").str() == Some("GreaterOrEqual") =>
        {
            Together::ManaValue(constant(field(t, "amount"))?)
        }
        _ => return None,
    };
    let part = super::costs::cost_part(field(a, "part")).map(Box::new);
    Some(part.map(|part| CostPart::Together { part, how }))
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
        set: tap_set(field(sel, "objects"), None)?,
        of: PowerTap::Neither,
    })
}

/// "Tap any number of creatures you control with total power N or more", of those that pass `more` too.
fn creatures(power: u8, of: PowerTap, more: Vec<Filter>) -> CostPart {
    let mut all = vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ];
    all.extend(more);
    CostPart::TapPower {
        power,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(all),
        },
        of,
    }
}

/// Saddle N (CR 702.171a): crew's cost, over creatures and without its bonus, at sorcery speed;
/// the source becomes saddled. `None` when `x` is more than a constant N.
pub(in crate::lower) fn saddle(x: &Value) -> Option<Ability> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return None;
    }
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    Some(Ability::Activated {
        cost: Cost {
            parts: vec![creatures(
                constant(field(x, "amount"))?,
                PowerTap::Saddle,
                vec![other],
            )],
        },
        limits: Limits {
            sorcery: !crate::toggle::on("saddle-any-time"),
            ..Limits::default()
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::KeywordAct(Box::new(KeywordAct::Become(
                gx_ir::filter::Designation::Saddled,
                ObjSet::One(ObjRef::Source),
            )))],
            ..Default::default()
        },
    })
}
