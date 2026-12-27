//! `gx-front::lower::player_rule::named`: a permission a player has for a time to play the cards an
//! earlier instruction put into exile (CR 601.3, 611.2a, 118.9, 609.4b).
//!
//! `CreateContinuousEffect` over one player with one `PlayPermission` whose `cards` are what a move
//! `r` of the same body made is [`Effect::PlayGrant`]; each term is one of its fields:
//!
//! | Parser node | Field | CR |
//! |---|---|---|
//! | `duration` `EndOfTurn`, `UntilEndOfNextTurn`, `UntilNext` (`EndStepBegins`), `UntilNextTurn`, `DuringNextTurn`, `WhileExiled`, `WhileAnyExiled`, of the player | `until` | 611.2a, 502.4, 400.7 |
//! | `action` `CastSpell` or `Either` | `cast_only` | 305.1 |
//! | `cost` `Normal` or `Free`, `spend_as` | `price` | 118.9, 609.4b |
//! | `filter` | `spells` | 601.3e |
//!
//! The cards are written as a transition, its first result or the cards in exile among them;
//! [`ability`] writes the one form the reader of moved sets takes, `InZone(Exile, Transition)`: a
//! card a replacement sent elsewhere is no exiled card (CR 614.6). A set that an earlier
//! instruction kept (`library::until`'s exile) is taken as it is. It takes the permissions that the
//! engine's older marks have no room for ([`wants`]); the others stay with `lanes::m1p_impulse`.
//!
//! Every other term, duration or player refuses `shape:permission to play named cards`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::only;
use crate::fields;
use crate::json::Value;
use crate::lower::effect_on::{in_exile, moved};
use crate::lower::filter::{filter, player_ref, set};
use crate::lower::lanes::m1_thisway::with;
use crate::lower::lanes::pick_set::KEPT_SET;
use crate::lower::statics::check_keys;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, GrantPrice, GrantUntil, PlayGrant};
use gx_ir::filter::ObjSet;

fn deny() -> Refusal {
    shape("permission to play named cards")
}

/// The one permission of the arguments `a` of a `CreateContinuousEffect`, over cards in exile that
/// an instruction moved or [`one_form`] names.
fn permission(a: &Value) -> Option<&Value> {
    let [change] = a.get("changes")?.arr()? else {
        return None;
    };
    let ("PlayPermission", p) = (kind(change) == Some("PlayerRule"))
        .then(|| only(args(change)))
        .flatten()?
    else {
        return None;
    };
    let exile = matches!(p.get("origins")?.arr()?, [Value::Str(z)] if z == "Exile");
    let cards = p.get("cards")?;
    (exile && (cards_of(cards).is_some() || one_set(cards))).then_some(p)
}

/// Whether `cards` is a set the reader of sets takes as it is: the one form of a move's cards, or
/// a set an earlier instruction kept (`lanes::pick_set::KEPT_SET`), which holds cards in exile.
fn one_set(cards: &Value) -> bool {
    matches!(kind(cards), Some("InZone" | KEPT_SET))
}

/// The one player the effect is about.
fn player(a: &Value) -> Option<&Value> {
    let p = a.get("affected")?.get("Players")?;
    (kind(p) == Some("One")).then(|| args(p))
}

/// Whether the permission `p` of the effect `a` says something that the older marks can't hold.
fn wants(a: &Value, p: &Value) -> bool {
    let d = a.get("duration").unwrap_or(&Value::Null);
    let term = |k: &str| {
        p.get("terms")
            .and_then(|t| t.get(k))
            .filter(|v| !null(Some(v)))
    };
    let held = d.get("WhileExiled").is_some() || d.get("WhileAnyExiled").is_some();
    let upkeep = d
        .get("UntilNext")
        .and_then(|u| u.get("point"))
        .and_then(Value::str)
        == Some("UpkeepBegins");
    term("cost").and_then(Value::str) == Some("Free")
        || p.get("filter").and_then(kind) != Some("Any")
        || !held && (term("spend_as").is_some() || term("condition").is_some())
        || upkeep
        || d.get("UntilNextTurn").is_some()
        || d.get("DuringNextTurn").is_some()
        || player(a).and_then(kind) != Some("AbilityController")
}

/// Whether `v` names a library.
fn library(v: &Value) -> bool {
    match v {
        Value::Str(s) => s == "Library",
        Value::Obj(m) => m.iter().any(|(_, x)| library(x)),
        Value::Arr(xs) => xs.iter().any(library),
        _ => false,
    }
}

/// Whether the result `r` is what an instruction in `v` moved from elsewhere than a library.
fn from_elsewhere(v: &Value, r: &Value) -> bool {
    let own = v.get("operation").is_some_and(|op| {
        v.get("result") == Some(r)
            && kind(op) == Some("Move")
            && !args(op).get("objects").is_none_or(library)
    });
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| from_elsewhere(x, r)),
        Value::Arr(xs) => xs.iter().any(|x| from_elsewhere(x, r)),
        _ => false,
    }
}

/// Whether some permission in `v`, a part of the ability `all`, is one this module takes.
fn any(v: &Value, all: &Value) -> bool {
    let own = kind(v) == Some("CreateContinuousEffect")
        && permission(args(v)).is_some_and(|p| {
            let next = || args(v).get("duration")?.get("UntilEndOfNextTurn");
            p.get("cards")
                .and_then(cards_of)
                .is_some_and(|r| wants(args(v), p) || next().is_some() && from_elsewhere(all, r))
        });
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| any(x, all)),
        Value::Arr(xs) => xs.iter().any(|x| any(x, all)),
        _ => false,
    }
}

/// The move whose cards a permission's `cards` are: as [`moved`], or the cards in exile among them.
fn cards_of(cards: &Value) -> Option<&Value> {
    moved(cards).or_else(|| {
        let z = args(cards);
        let exile = z.get("scope")?.get("Shared")?.str()? == "Exile";
        let set = z.get("filter").filter(|f| kind(f) == Some("InSet"))?;
        (exile && kind(cards) == Some("Zone") && kind(z) == Some("Card"))
            .then(|| moved(args(set)))
            .flatten()
    })
}

/// `v` with the cards of each permission over moved cards in the one form.
fn one_form(v: &Value) -> Value {
    if kind(v) == Some("PlayerRule")
        && let Some(("PlayPermission", p)) = only(args(v))
        && let Some(cards) = p.get("cards")
        && let Some(r) = cards_of(cards)
    {
        let p = with(p, "cards", in_exile(r));
        return with(v, "args", Value::Obj(vec![("PlayPermission".into(), p)]));
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), one_form(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(one_form).collect()),
        _ => v.clone(),
    }
}

/// Credits the cards of each permission of `v`, which the one form names another way.
fn credit(v: &Value) {
    if let Some(cards) = v.get("PlayPermission").and_then(|p| p.get("cards")) {
        fields::consume(cards, "CR 400.7: the cards the move put into exile");
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| credit(x)),
        Value::Arr(xs) => xs.iter().for_each(credit),
        _ => {}
    }
}

/// An ability with a permission of this module, lowered from a copy with it in the one form.
pub fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    if !any(a, a) {
        return None;
    }
    let copy = one_form(a);
    let since = fields::mark();
    let r = crate::lower::ability::ability(&copy);
    if r.is_ok() {
        fields::read_rewritten(since, a, &copy);
        credit(a);
    }
    Some(r)
}

/// How long the permission of the effect `a` lasts for the player `who`.
fn until(a: &Value, who: &Value, cards: &Value) -> Option<GrantUntil> {
    let d = a.get("duration")?;
    if d.str() == Some("EndOfTurn") {
        return Some(GrantUntil::EndOfTurn);
    }
    let same = |v: &Value| (v == who).then_some(());
    match only(d)? {
        ("UntilEndOfNextTurn", p) => same(p).map(|()| GrantUntil::EndOfNextTurn),
        ("UntilNextTurn", p) => same(p).map(|()| GrantUntil::NextTurn),
        ("DuringNextTurn", p) => same(p).map(|()| GrantUntil::DuringNextTurn),
        ("UntilNext", u) => {
            let p = u.get("players").filter(|p| kind(p) == Some("One"))?;
            same(args(p))?;
            match u.get("point")?.str()? {
                "EndStepBegins" => Some(GrantUntil::NextEndStep),
                // An upkeep can be skipped, and then the next one ends it (CR 500.11): not built.
                _ => None,
            }
        }
        // Each card's permission ends as it leaves, whether or not another stays.
        ("WhileExiled" | "WhileAnyExiled", x) => {
            let r = moved(x).or_else(|| moved(args(x).get("objects")?))?;
            let own = moved(args(cards).get("objects")?)?;
            (r == own).then_some(GrantUntil::WhileThere)
        }
        _ => None,
    }
}

/// The price of a permission's terms; `None` for any other term. No card has a condition on such a
/// permission, so one is refused.
fn terms(p: &Value) -> Option<GrantPrice> {
    let Some(t) = p.get("terms").filter(|t| !t.is_null()) else {
        return Some(GrantPrice::Own);
    };
    let (mut free, mut spend) = (false, None);
    for (k, _) in t.obj()? {
        let v = t.get(k)?;
        let inert =
            v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty);
        match (k.as_str(), v.str()) {
            _ if inert => {}
            ("cost", Some("Normal")) => {}
            ("cost", Some("Free")) => free = true,
            ("spend_as", Some("AnyColor")) => spend = Some(GrantPrice::AnyColour),
            ("spend_as", Some("AnyType")) => spend = Some(GrantPrice::AnyType),
            _ => return None,
        }
    }
    match (free, spend) {
        (true, None) => Some(GrantPrice::Free),
        (false, s) => Some(s.unwrap_or(GrantPrice::Own)),
        (true, Some(_)) => None,
    }
}

/// One `CreateContinuousEffect` by its arguments: a permission in the one form, else `None`.
pub(super) fn effect(a: &Value) -> Option<Result<Effect, Refusal>> {
    let p = permission(a).filter(|p| p.get("cards").is_some_and(one_set))?;
    Some(grant(a, p))
}

fn grant(a: &Value, p: &Value) -> Result<Effect, Refusal> {
    check_keys(
        a,
        &[
            "kind",
            "affected",
            "changes",
            "duration",
            "evaluation",
            "source",
        ],
    )?;
    check_keys(p, &["action", "cards", "filter", "origins", "terms"])?;
    let who = player(a).ok_or_else(deny)?;
    let node = p.get("cards").ok_or_else(deny)?;
    let until = until(a, who, node).ok_or_else(deny)?;
    let price = terms(p).ok_or_else(deny)?;
    let cards = match set(node)? {
        s @ (ObjSet::MovedWhere(..) | ObjSet::Moved(_)) => s,
        _ => return Err(deny()),
    };
    Ok(Effect::PlayGrant(Box::new(PlayGrant {
        cards,
        player: player_ref(who)?,
        until,
        cast_only: match p.get("action").and_then(Value::str) {
            Some("Either") => false,
            Some("CastSpell") => true,
            _ => return Err(deny()),
        },
        price,
        spells: filter(p.get("filter").ok_or_else(deny)?)?,
        cond: None,
    })))
}
