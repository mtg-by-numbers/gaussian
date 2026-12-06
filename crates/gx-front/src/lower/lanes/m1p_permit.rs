//! `gx-front::lower::lanes::m1p_permit`: the M1P-4 lane's lowering: the static
//! play permissions of a player (CR 601.3, 118.9, 305.2, 401.5, 609.4b).
//!
//! A `Static` over its controller whose changes are `PlayerRule`s of these
//! shapes lowers to one `Change`:
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `PlayPermission` (bare, or with plain terms) `CastSpell` of the top card of the library, `origins` `Library`, with `Visibility` of that card to the affected player and `SpendManaAs` `AnyColor` over the same spells, each optional | `Change::PlayFromTop { filter, look, any_mana_type }` | 601.3, 401.5, 609.4b |
//! | `PlayPermission` with terms, `CastSpell` of cards in the hand, `origins` `Hand`, terms `cost` `Free` | `Change::CastFromHandFree(filter)` | 118.9, 601.3 |
//! | `PlayPermission` with terms, `Either` of cards in the graveyard, `origins` `Graveyard`, terms `during` the controller's turns and `limit` `OnePerCardType` `Permanent` | `Change::PlayFromGraveyardPerType` | 305.2, 601.3, 205.2a |
//!
//! Refused by shape (never dropped): a rider in the terms' `effects`
//! (`shape:play permission rider`: no IR node carries a granted effect on the
//! cast spell), any other term (`shape:play permission terms`), a spend-as
//! over other spells than the permission's (`shape:spend mana as`), a
//! `Visibility` that is not the top card of the library to its controller
//! (`shape:library visibility`), a permission with cast effects or a counter
//! payment (`shape:play permission cast effects`, `shape:play permission
//! counter payment`: its own rule until schema 238, which nothing lowers) and
//! any other part of such a static (`shape:play permission`). A static none of whose changes is one of these
//! returns `None`: today's path and today's refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::filter;
use super::super::{Refusal, args, kind, null, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::statics::{Scope, StaticAbility};

/// The parser kinds this lane lowers (joined to `lower::lowered`): each
/// permission's own kind, the payload variants the census names, and the
/// vocabulary of its terms.
pub const KINDS: &[&str] = &[
    "PlayerRule::PlayPermissionWith",
    "PlayerRule::Visibility",
    "PlayerRule::SpendManaAs",
    "VisibilityAudience::AffectedPlayer",
    "PlayerRef::Affected",
    "PlayCost::Normal",
    "PlayCost::Free",
    "ManaPayment::Spells",
    "SpendAs::AnyColor",
    "PlayLimit::OnePerCardType",
    "TypeClass::Permanent",
    "ObjectSet::Take",
    "SequenceEnd::Top",
];

/// This lane's hooks: a static of play permissions.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

/// The one-entry object's key and value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// What one `PlayerRule` change of the static is, by its payload's key. A
/// `PlayPermission` that names terms answers `PlayPermissionWith`, the rule it
/// was until schema 239 folded the terms into the permission.
fn payload(c: &Value) -> Option<(&str, &Value)> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match only(args(c))? {
        ("PlayPermission", p) if !null(p.get("terms")) => Some(("PlayPermissionWith", p)),
        other => Some(other),
    }
}

/// Refuses a permission whose cast effects or counter payment would be
/// dropped (never lowered: each was its own rule until schema 238).
fn no_extras(k: &str, p: &Value) -> Result<(), Refusal> {
    for extra in ["cast_effects", "counter_payment"] {
        if k.starts_with("PlayPermission") && !null(p.get(extra)) {
            return Err(shape(&format!(
                "play permission {}",
                extra.replace('_', " ")
            )));
        }
    }
    Ok(())
}

/// Whether `c` is a change this lane owns: a permission with terms, a
/// visibility, a spend-as, or a plain permission from the library.
fn owned(c: &Value) -> bool {
    match payload(c) {
        Some(("PlayPermissionWith" | "Visibility" | "SpendManaAs", _)) => true,
        Some(("PlayPermission", p)) => origin(p) == Some("Library"),
        _ => false,
    }
}

/// The one origin zone of a permission.
fn origin(p: &Value) -> Option<&str> {
    match p.get("origins")?.arr()? {
        [Value::Str(z)] => Some(z),
        _ => None,
    }
}

/// Whether `v` is "the affected player's" zone `zone`: any card of it.
fn zone_cards(v: &Value, zone: &str) -> bool {
    if kind(v) != Some("Zone") {
        return false;
    }
    let z = args(v);
    kind(z.get("filter").unwrap_or(&Value::Null)) == Some("Any")
        && kind(z) == Some("Card")
        && z.get("scope")
            .and_then(|s| s.get("Players"))
            .is_some_and(|p| {
                p.get("zone").and_then(Value::str) == Some(zone)
                    && kind(p.get("players").unwrap_or(&Value::Null)) == Some("One")
                    && kind(args(p.get("players").unwrap_or(&Value::Null))) == Some("Affected")
            })
}

/// Whether `v` is the top card of the affected player's library.
fn top_card(v: &Value) -> bool {
    kind(v) == Some("Take")
        && args(v).get("from").and_then(Value::str) == Some("Top")
        && kind(args(v).get("count").unwrap_or(&Value::Null)) == Some("Constant")
        && args(args(v).get("count").unwrap_or(&Value::Null)).int() == Some(1)
        && zone_cards(args(v).get("objects").unwrap_or(&Value::Null), "Library")
}

/// The terms of a permission, every one at its default except those the caller
/// names (`cost`, `during` and `limit` are read by the caller).
fn plain_terms(t: &Value, read: &[&str]) -> Result<(), Refusal> {
    let Some(entries) = t.obj() else {
        return Err(shape("play permission terms"));
    };
    for (k, v) in entries {
        if read.contains(&k.as_str()) {
            continue;
        }
        let inert =
            v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty);
        if inert {
            continue;
        }
        // CR 611.2c: a granted effect on the cast spell has no IR node here.
        return Err(shape(if k == "effects" {
            "play permission rider"
        } else {
            "play permission terms"
        }));
    }
    Ok(())
}

/// A permission's `PlayPermission` node and its terms (`None` for a bare one).
fn permission(p: &Value) -> (&Value, Option<&Value>) {
    // Schema 235's `PlayPermissionWith` wraps the permission.
    match p.get("permission") {
        Some(inner) => (
            inner.get("PlayPermission").unwrap_or(&Value::Null),
            p.get("terms"),
        ),
        None => (p, p.get("terms").filter(|t| !t.is_null())),
    }
}

/// The spell filter of a permission over cards in zone `zone`.
fn spells(p: &Value) -> Result<Filter, Refusal> {
    filter(p.get("filter").unwrap_or(&Value::Null))
}

/// `PlayFromTop` from a static's payloads (CR 601.3, 401.5, 609.4b).
fn top(parts: &[(&str, &Value)]) -> Result<Change, Refusal> {
    let mut perm = None;
    let (mut look, mut spend) = (false, None);
    for &(k, v) in parts {
        match k {
            "PlayPermission" | "PlayPermissionWith" if perm.is_none() => perm = Some(v),
            "Visibility" => {
                let ok = v.get("audience").and_then(Value::str) == Some("AffectedPlayer")
                    && top_card(v.get("objects").unwrap_or(&Value::Null));
                if !ok || look {
                    return Err(shape("library visibility"));
                }
                look = true;
            }
            "SpendManaAs" if spend.is_none() => spend = Some(v),
            _ => return Err(shape("play permission")),
        }
    }
    let Some(p) = perm else {
        return Err(shape("library visibility"));
    };
    let (node, terms) = permission(p);
    if let Some(t) = terms {
        plain_terms(t, &["cost"])?;
        if t.get("cost").and_then(Value::str) != Some("Normal") {
            return Err(shape("play permission terms"));
        }
    }
    if node.get("action").and_then(Value::str) != Some("CastSpell")
        || origin(node) != Some("Library")
        || !top_card(node.get("cards").unwrap_or(&Value::Null))
    {
        return Err(shape("play permission"));
    }
    let spell_filter = spells(node)?;
    // CR 609.4b: "spend mana as though it were mana of any type" over exactly
    // the spells the permission covers.
    let any_mana_type = match spend {
        None => false,
        Some(s) => {
            let same = s.get("spend_as").and_then(Value::str) == Some("AnyColor")
                && s.get("on")
                    .and_then(|o| o.get("Spells"))
                    .zip(node.get("filter"))
                    .is_some_and(|(a, b)| a == b);
            if !same {
                return Err(shape("spend mana as"));
            }
            true
        }
    };
    Ok(Change::PlayFromTop {
        filter: Box::new(spell_filter),
        look,
        any_mana_type,
    })
}

/// `CastFromHandFree` or `PlayFromGraveyardPerType` from a lone permission
/// with terms.
fn with_terms(p: &Value) -> Result<Change, Refusal> {
    let (node, Some(t)) = permission(p) else {
        return Err(shape("play permission"));
    };
    let cards = node.get("cards").unwrap_or(&Value::Null);
    match (origin(node), t.get("cost").and_then(Value::str)) {
        // CR 118.9: cast from the hand without paying the mana cost.
        (Some("Hand"), Some("Free"))
            if node.get("action").and_then(Value::str) == Some("CastSpell")
                && zone_cards(cards, "Hand") =>
        {
            plain_terms(t, &["cost"])?;
            Ok(Change::CastFromHandFree(Box::new(spells(node)?)))
        }
        // CR 305.2, 601.3: a land and one permanent spell of each type, each
        // of the controller's turns, from the graveyard.
        (Some("Graveyard"), Some("Normal"))
            if node.get("action").and_then(Value::str) == Some("Either")
                && zone_cards(cards, "Graveyard")
                && kind(node.get("filter").unwrap_or(&Value::Null)) == Some("Any")
                && t.get("limit")
                    .and_then(|l| l.get("OnePerCardType"))
                    .and_then(Value::str)
                    == Some("Permanent")
                && kind(t.get("during").unwrap_or(&Value::Null)) == Some("One")
                && kind(args(t.get("during").unwrap_or(&Value::Null)))
                    == Some("AbilityController") =>
        {
            plain_terms(t, &["cost", "during", "limit"])?;
            Ok(Change::PlayFromGraveyardPerType)
        }
        _ => Err(shape("play permission")),
    }
}

/// The subject: this static's controller, and no other player set.
fn you(affected: &Value) -> Result<(), Refusal> {
    let players = affected
        .get("Players")
        .ok_or_else(|| shape("play permission players"))?;
    match super::super::filter::player_set(players)? {
        PlayerSet::One(PlayerRef::You) => Ok(()),
        _ => Err(shape("play permission players")),
    }
}

/// One ability, before `WithPresentation` is unwrapped: a static of play
/// permissions.
fn ability(a: &Value) -> Answer<Ability> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Static") {
        return None;
    }
    let x = args(a);
    if kind(x) != Some("Ordinary") {
        return None;
    }
    let changes = x.get("changes")?.arr()?;
    if !changes.iter().any(owned) {
        return None;
    }
    Some((|| {
        super::super::statics::check_keys(x, &["kind", "affected", "changes"])?;
        you(x.get("affected").unwrap_or(&Value::Null))?;
        let parts: Vec<(&str, &Value)> = changes
            .iter()
            .map(|c| payload(c).ok_or_else(|| shape("play permission")))
            .collect::<Result<_, _>>()?;
        parts.iter().try_for_each(|(k, p)| no_extras(k, p))?;
        let change = match parts.as_slice() {
            [("PlayPermissionWith", p)] if origin(permission(p).0) != Some("Library") => {
                with_terms(p)?
            }
            _ => top(&parts)?,
        };
        Ok(Ability::Static(StaticAbility {
            scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
            changes: vec![change],
            cond: None,
        }))
    })())
}
