//! `gx-front::lower::yard_cast`: the yard_cast lowering family: a card's own static ability that lets it be cast from its owner's graveyard while they control a permanent with a subtype (CR 601.3, 113.6).
//!
//! Lowered, to `Casting::FromGraveyardWhileControl(<subtype>)`: one `Scoped`
//! ability of the graveyard whose condition is "you control a permanent with
//! this subtype" (`flow::controls` over a lone `Subtype` filter, a minimum of
//! one, the ability's controller), wrapping an `Ordinary` static that affects the
//! controller and has one change, a `PlayerRule::PlayPermission` of
//! `CastSpell` for the source card alone, `filter` `Any`, from the graveyard.
//! The permission is at the card's own mana cost, and the card is not exiled
//! when it leaves the stack (CR 601.3, 113.6; the engine's record,
//! `gx_prog::casting::Casting::yard_subtype`, which `gx-compile` fills).
//!
//! Refused by shape, under one name, `shape:graveyard cast permission`: any
//! other part of that permission — a threshold other than one, another
//! condition or another player affected, another action, another set of
//! cards, another filter, another origin zone, several changes, a static
//! kind that is not `Ordinary`. A `Scoped` ability of the graveyard that is
//! not this shape, and one scoped over another zone, returns `None`: the
//! cycling family answers as it does today (`super::cycling::ability`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::player_set;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "PlayerRule::PlayPermission",
    "CardPlayAction::CastSpell",
    "EventZone::Graveyard",
    // An alternative-cost cast of this card from its owner's graveyard (CR 601.3, 118.9).
    "Operand::Cost",
    "PlayCost::Alternate",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "yard_cast/4";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The key of a one-entry object, and its value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// This family's one refusal: the permission is not the shape CR 601.3 gives
/// a graveyard cast held on a subtype.
fn deny() -> Result<Ability, Refusal> {
    Err(shape("graveyard cast permission"))
}

/// Whether the ability is scoped over the graveyard alone.
fn graveyard_scope(x: &Value) -> bool {
    matches!(
        field(x, "zones").arr(),
        Some([Value::Str(z)]) if z == "Graveyard"
    )
}

/// Whether the static's changes hold a `PlayPermission` (this family's rule)
/// at all: another static is another family's, or today's refusal.
fn has_permission(st: &Value) -> bool {
    field(st, "changes").arr().unwrap_or(&[]).iter().any(|c| {
        matches!(only(args(c)), Some(("PlayPermission", p)) if super::play::bare(p))
            && kind(c) == Some("PlayerRule")
    })
}

/// The subtype the scope's condition names, when the condition is "you
/// control a permanent with this subtype" (CR 109.5).
fn subtype(c: &Value) -> Option<String> {
    let v = super::flow::controls(c)?;
    if kind(v.player) != Some("AbilityController") || v.minimum != 1 {
        return None;
    }
    let f = v.filter;
    match (kind(f), args(f).str()) {
        (Some("Subtype"), Some(name)) => Some(super::filter::subtype(name).to_owned()),
        _ => None,
    }
}

/// Whether the permission's origins are the graveyard alone.
fn from_graveyard(p: &Value) -> bool {
    matches!(
        field(p, "origins").arr(),
        Some([Value::Str(z)]) if z == "Graveyard"
    )
}

/// The permission's body, when every part is the shape this family lowers.
fn permission(st: &Value) -> Option<&Value> {
    if kind(st) != Some("Ordinary") {
        return None;
    }
    let affected = field(st, "affected");
    if !matches!(affected.obj(), Some([(k, _)]) if k == "Players")
        || player_set(field(affected, "Players")).ok() != Some(PlayerSet::One(PlayerRef::You))
    {
        return None;
    }
    let [change] = field(st, "changes").arr()? else {
        return None;
    };
    if kind(change) != Some("PlayerRule") {
        return None;
    }
    let ("PlayPermission", p) = only(args(change))? else {
        return None;
    };
    let cards = field(p, "cards");
    if !super::play::bare(p)
        || field(p, "action").str() != Some("CastSpell")
        || kind(field(p, "filter")) != Some("Any")
        || kind(cards) != Some("One")
        || kind(args(cards)) != Some("Source")
        || !from_graveyard(p)
    {
        return None;
    }
    Some(p)
}

/// The ability a `Scoped` ability's arguments `x` lower to, when it is this
/// family's; `None` leaves today's path (`super::cycling::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if !graveyard_scope(x) {
        return None;
    }
    let inner = field(x, "ability");
    if kind(inner) != Some("Static") {
        return None;
    }
    if has_costed_permission(args(inner)) {
        return Some(lower_costed(x));
    }
    if !has_permission(args(inner)) {
        return None;
    }
    Some(lower(x))
}

/// The `PlayPermission` of the static's one change, when it names terms.
fn termed_permission(st: &Value) -> Option<&Value> {
    let [change] = field(st, "changes").arr()? else {
        return None;
    };
    let ("PlayPermission", p) = only(args(change))? else {
        return None;
    };
    (kind(change) == Some("PlayerRule") && !super::null(p.get("terms"))).then_some(p)
}

/// Whether the static's one change is a permission whose terms name a cost to
/// pay in place of the mana cost (CR 118.9): this family's second shape.
fn has_costed_permission(st: &Value) -> bool {
    termed_permission(st).is_some_and(|p| {
        only(field(field(p, "terms"), "cost")).is_some_and(|(k, _)| k == "Alternate")
    })
}

/// An alternative-cost cast of this card from its owner's graveyard
/// (CR 601.3, 118.9): the permission with no condition, the
/// source card alone and every other term at its default, to
/// `Casting::YardCost`; any other part refuses `shape:graveyard cast permission`.
fn lower_costed(x: &Value) -> Result<Ability, Refusal> {
    let st = args(field(x, "ability"));
    let (Some(p), true) = (termed_permission(st), super::null(x.get("condition"))) else {
        return deny();
    };
    super::statics::check_keys(x, &["zones", "condition", "ability"])?;
    super::statics::check_keys(st, &["kind", "affected", "changes"])?;
    super::statics::check_keys(
        p,
        &[
            "action",
            "cards",
            "filter",
            "origins",
            "terms",
            "cast_effects",
            "counter_payment",
        ],
    )?;
    let terms = field(p, "terms");
    let inert = |v: &Value| {
        v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty)
    };
    let plain = terms
        .obj()
        .is_some_and(|o| o.iter().all(|(k, v)| k == "cost" || inert(v)));
    let affected = field(st, "affected");
    let you = matches!(affected.obj(), Some([(k, _)]) if k == "Players")
        && player_set(field(affected, "Players")).ok() == Some(PlayerSet::One(PlayerRef::You));
    let cards = field(p, "cards");
    if !plain
        || !you
        || kind(st) != Some("Ordinary")
        || field(p, "action").str() != Some("CastSpell")
        || kind(field(p, "filter")) != Some("Any")
        || kind(cards) != Some("One")
        || kind(args(cards)) != Some("Source")
        || !from_graveyard(p)
        || !super::null(p.get("cast_effects"))
        || !super::null(p.get("counter_payment"))
    {
        return deny();
    }
    // Each term but the cost was judged at its default above (CR 118.9): read.
    for (_, v) in terms
        .obj()
        .unwrap_or(&[])
        .iter()
        .filter(|(k, _)| k != "cost")
    {
        crate::fields::read(v);
    }
    let Some(("Alternate", cost)) = only(field(terms, "cost")) else {
        return deny();
    };
    match super::casting::alternative(args(cost))? {
        Casting::AlternativeCost(c) => Ok(Ability::Casting(Box::new(Casting::YardCost(c)))),
        _ => deny(),
    }
}

/// The graveyard cast permission `x` states, or this family's shape refusal.
fn lower(x: &Value) -> Result<Ability, Refusal> {
    let st = args(field(x, "ability"));
    let (Some(name), Some(p)) = (subtype(field(x, "condition")), permission(st)) else {
        return deny();
    };
    // TC1-I363: a key this family does not read would lower an unconditional
    // permission, so it refuses by the key's shape instead.
    super::statics::check_keys(x, &["zones", "condition", "ability"])?;
    // The condition's own keys are `flow::controls`'s, an exact shape.
    super::statics::check_keys(st, &["kind", "affected", "changes"])?;
    super::statics::check_keys(p, &["action", "cards", "filter", "origins"])?;
    Ok(Ability::Casting(Box::new(
        Casting::FromGraveyardWhileControl(name),
    )))
}
