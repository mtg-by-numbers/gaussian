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
//! | `PlayPermission` (bare, or with the normal cost) `PlayLand` of cards in the graveyard, `origins` `Graveyard` | `Change::PlayLandsFromGraveyard(filter)` | 305.1, 305.2, 601.3 |
//! | `PlayPermission` with terms, `CastSpell` of cards in the graveyard, the hand (`cost` `Free`) or the top card of the library, `origins` that zone, terms `limit` `EachTurn` 1, `during` absent or the controller's turns | `Change::PlayLimited { from, filter, free, your_turn }` | 118.9, 601.3, 514.2 |
//!
//! `PlayLand` over the top card of the library is the first row's permission
//! limited to land cards (the filter and `Type(Land)`), with no look, spend-as
//! or rider.
//!
//! The first row's terms may also carry the one rider "gains a keyword until
//! end of turn" (`SpellEffect` `AddAbilityUntil` of a plain keyword and
//! `EndOfTurn`, CR 611.2c), which lowers to `Change::PlayFromTopGrant`.
//!
//! Refused by shape (never dropped): any other rider in the terms' `effects`
//! (`shape:play permission rider`), any other term (`shape:play permission terms`), a spend-as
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
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};

/// The parser kinds this lane lowers (joined to `lower::lowered`): each
/// permission's own kind, the payload variants the census names, and the
/// vocabulary of its terms.
pub const KINDS: &[&str] = &[
    "CardPlayAction::PlayLand",
    "PlayerRule::Visibility",
    "PlayerRule::SpendManaAs",
    "VisibilityAudience::AffectedPlayer",
    "PlayerRef::Affected",
    "PlayCost::Normal",
    "PlayCost::Free",
    "ManaPayment::Spells",
    "SpendAs::AnyColor",
    "SpendAs::AnyType",
    "PlayLimit::OnePerCardType",
    "PlayLimit::EachTurn",
    "TypeClass::Permanent",
    "ObjectSet::Take",
    "SequenceEnd::Top",
];

/// This lane's hooks: a static of play permissions.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether this lane lowers the rider's operand kinds inside ability `a`
/// (CR 611.2c): only when the whole static lowers to a granting permission.
fn exempt(a: &Value, k: &str) -> bool {
    matches!(
        k,
        "Operand::List"
            | "Operand::Ability"
            | "Operand::Duration"
            | "Operand::Term[SpellEffect/AddAbilityUntil]"
    ) && matches!(
        ability(a),
        Some(Ok(Ability::Static(StaticAbility { changes, .. })))
            if matches!(changes.as_slice(), [Change::PlayFromTopGrant { .. }])
    )
}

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
        Some(("PlayPermission", p)) => origin(p) == Some("Library") || yard_lands(p),
        _ => false,
    }
}

/// Whether `p` plays lands from the graveyard (`PlayLand`, origin `Graveyard`).
fn yard_lands(p: &Value) -> bool {
    origin(p) == Some("Graveyard") && p.get("action").and_then(Value::str) == Some("PlayLand")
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
    zone_filter(v, zone).is_some_and(|f| kind(f) == Some("Any"))
}

/// The filter of a `Zone` of the affected player's cards in `zone`, when it is
/// that shape (any filter: the caller judges it).
fn zone_filter<'a>(v: &'a Value, zone: &str) -> Option<&'a Value> {
    if kind(v) != Some("Zone") {
        return None;
    }
    let z = args(v);
    let ok = kind(z) == Some("Card")
        && z.get("scope")
            .and_then(|s| s.get("Players"))
            .is_some_and(|p| {
                p.get("zone").and_then(Value::str) == Some(zone)
                    && kind(p.get("players").unwrap_or(&Value::Null)) == Some("One")
                    && matches!(
                        kind(args(p.get("players").unwrap_or(&Value::Null))),
                        Some("Affected" | "AbilityController")
                    )
            });
    ok.then(|| z.get("filter").unwrap_or(&Value::Null))
}

/// Land subtypes (CR 205.3i): a `Subtype` filter of one of these passes lands only.
const LAND_SUBTYPES: &[&str] = &[
    "Plains", "Island", "Swamp", "Mountain", "Forest", "Desert", "Gate", "Lair", "Locus", "Mine",
    "Power-Plant", "Tower", "Urza's", "Cave", "Town", "Sphere",
];

/// Whether `f` (a parser filter) passes only lands: the land type, a land
/// subtype, or an `AllOf`/`AnyOf` whose every (or, for `AllOf`, some) member does.
fn only_lands(f: &Value) -> bool {
    match kind(f) {
        Some("CardType") => args(f).str() == Some("Land"),
        Some("Subtype") => args(f).str().is_some_and(|n| LAND_SUBTYPES.contains(&n)),
        Some("AllOf") => args(f).arr().is_some_and(|m| m.iter().any(only_lands)),
        Some("AnyOf") => args(f)
            .arr()
            .is_some_and(|m| !m.is_empty() && m.iter().all(only_lands)),
        _ => false,
    }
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
    // Each other term was judged at its default here (CR 601.2, 118.9), so read.
    for (_, v) in entries.iter().filter(|(k, _)| !read.contains(&k.as_str())) {
        crate::fields::read(v);
    }
    Ok(())
}

/// A permission's `PlayPermission` node and its terms (`None` for a bare one).
fn permission(p: &Value) -> (&Value, Option<&Value>) {
    (p, p.get("terms").filter(|t| !t.is_null()))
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
    let mut grant = None;
    if let Some(t) = terms {
        plain_terms(t, &["cost", "effects"])?;
        if t.get("cost").and_then(Value::str) != Some("Normal") {
            return Err(shape("play permission terms"));
        }
        grant = granted(t.get("effects"))?;
    }
    // CR 305.1: "play lands from the top" is the same permission limited to
    // land cards; it carries no look, spend-as or rider of its own here.
    let lands = node.get("action").and_then(Value::str) == Some("PlayLand");
    if lands && (look || spend.is_some() || grant.is_some()) {
        return Err(shape("play permission"));
    }
    if (!lands && node.get("action").and_then(Value::str) != Some("CastSpell"))
        || origin(node) != Some("Library")
        || !top_card(node.get("cards").unwrap_or(&Value::Null))
    {
        return Err(shape("play permission"));
    }
    let spell_filter = if lands {
        match spells(node)? {
            Filter::Any => Filter::Type(CardType::Land),
            f => Filter::AllOf(vec![Filter::Type(CardType::Land), f]),
        }
    } else {
        spells(node)?
    };
    // CR 609.4b: "spend mana as though it were mana of any type" over exactly
    // the spells the permission covers.
    let (any_mana_type, any_colour) = match spend {
        None => (false, false),
        Some(s) => {
            let how = s.get("spend_as").and_then(Value::str);
            let same = matches!(how, Some("AnyColor" | "AnyType"))
                && s.get("on")
                    .and_then(|o| o.get("Spells"))
                    .zip(node.get("filter"))
                    .is_some_and(|(a, b)| a == b);
            if !same {
                return Err(shape("spend mana as"));
            }
            (how == Some("AnyType"), how == Some("AnyColor"))
        }
    };
    let filter = Box::new(spell_filter);
    Ok(match grant {
        None => Change::PlayFromTop {
            filter,
            look,
            any_mana_type,
            any_colour,
        },
        Some(grant) => Change::PlayFromTopGrant {
            filter,
            look,
            any_mana_type,
            any_colour,
            grant,
        },
    })
}

/// The keyword a permission's `effects` grant the cast spell until end of turn
/// (CR 611.2c): exactly one `SpellEffect` `AddAbilityUntil` term whose operands
/// are a plain keyword and the `EndOfTurn` duration. Any other effect or
/// operand refuses by name (`shape:play permission rider`), never dropped.
fn granted(effects: Option<&Value>) -> Result<Option<Keyword>, Refusal> {
    let Some(list) = effects.filter(|e| !e.is_null()) else {
        return Ok(None);
    };
    let bad = || shape("play permission rider");
    let [one] = list.arr().ok_or_else(bad)? else {
        return Err(bad());
    };
    let (Some("List"), [term]) = (kind(one), args(one).arr().unwrap_or(&[])) else {
        return Err(bad());
    };
    let t = args(term);
    let [what, how] = t.get("operands").and_then(Value::arr).ok_or_else(bad)? else {
        return Err(bad());
    };
    let named = kind(term) == Some("Term")
        && t.get("family").and_then(Value::str) == Some("SpellEffect")
        && t.get("form").and_then(Value::str) == Some("AddAbilityUntil")
        && kind(how) == Some("Duration")
        && args(how).str() == Some("EndOfTurn")
        && kind(what) == Some("Ability");
    let word = args(what);
    let keyword = kind(word) == Some("Keyword");
    let name = kind(args(word)).and_then(Keyword::of);
    match (named && keyword, name) {
        (true, Some(k)) => Ok(Some(k)),
        _ => Err(bad()),
    }
}

/// `PlayLandsFromGraveyard` from a lone `PlayLand` permission over the
/// affected player's graveyard (the zone's own filter must pass lands only), bare or with the normal cost and nothing else
/// (CR 305.1, 305.2, 601.3): a term that limits or times it refuses by shape.
fn yard_land_rule(p: &Value) -> Result<Change, Refusal> {
    let (node, terms) = permission(p);
    let cards = node.get("cards").unwrap_or(&Value::Null);
    // The release writes "lands from your graveyard" as a zone whose filter
    // names the land: take it and join it with the permission's own.
    let Some(zone) = zone_filter(cards, "Graveyard") else {
        return Err(shape("play permission"));
    };
    if kind(zone) != Some("Any") && !only_lands(zone) {
        return Err(shape("play permission"));
    }
    if let Some(t) = terms {
        plain_terms(t, &["cost"])?;
        if !matches!(t.get("cost").and_then(Value::str), None | Some("Normal")) {
            return Err(shape("play permission terms"));
        }
    }
    let own = spells(node)?;
    let joined = if kind(zone) == Some("Any") {
        own
    } else if own == Filter::Any {
        filter(zone)?
    } else {
        Filter::AllOf(vec![filter(zone)?, own])
    };
    Ok(Change::PlayLandsFromGraveyard(Box::new(joined)))
}

/// Whether the permission's terms limit it to one use each turn
/// (`PlayLimit::EachTurn`, any count: a count but one refuses in [`limited`]).
fn each_turn(p: &Value) -> bool {
    permission(p)
        .1
        .and_then(|t| t.get("limit"))
        .is_some_and(|l| l.get("EachTurn").is_some())
}

/// `PlayLimited` from a lone `CastSpell` permission limited to one use each
/// turn, over the affected player's graveyard, hand (for free) or the top
/// card of their library (CR 118.9, 601.3, 514.2); "during each of your
/// turns" or no `during`. Any other term refuses by shape.
fn limited(p: &Value) -> Result<Change, Refusal> {
    let (node, Some(t)) = permission(p) else {
        return Err(shape("play permission"));
    };
    let cards = node.get("cards").unwrap_or(&Value::Null);
    let from = match origin(node) {
        Some("Graveyard") if zone_cards(cards, "Graveyard") => Zone::Graveyard,
        Some("Hand") if zone_cards(cards, "Hand") => Zone::Hand,
        Some("Library") if top_card(cards) => Zone::Library,
        _ => return Err(shape("play permission")),
    };
    if node.get("action").and_then(Value::str) != Some("CastSpell") {
        return Err(shape("play permission"));
    }
    plain_terms(t, &["cost", "during", "limit"])?;
    let once = t.get("limit").and_then(|l| l.get("EachTurn")).and_then(Value::int) == Some(1);
    let free = match t.get("cost").and_then(Value::str) {
        Some("Normal") => false,
        Some("Free") => true,
        _ => return Err(shape("play permission terms")),
    };
    let during = t.get("during").unwrap_or(&Value::Null);
    let your_turn = match during {
        Value::Null => false,
        // The affected player is the controller: `you` admits no other subject.
        d if kind(d) == Some("One")
            && matches!(kind(args(d)), Some("AbilityController" | "Affected")) =>
        {
            true
        }
        _ => return Err(shape("play permission terms")),
    };
    // A hand card is cast for its own cost anyway: only the free cast is a permission.
    if !once || (from == Zone::Hand && !free) {
        return Err(shape("play permission terms"));
    }
    Ok(Change::PlayLimited {
        from,
        filter: Box::new(spells(node)?),
        free,
        your_turn,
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
            [("PlayPermissionWith", p)] if each_turn(p) => limited(p)?,
            [("PlayPermission" | "PlayPermissionWith", p)] if yard_lands(permission(p).0) => {
                yard_land_rule(p)?
            }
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
