//! `gx-front::lower::yard_cast`: the yard_cast lowering family: a card's own static ability that lets it be cast from its owner's graveyard or from exile (CR 601.3, 113.6).
//!
//! One `Scoped` ability of that zone around an `Ordinary` static that affects the controller and
//! has one change, a `PlayerRule::PlayPermission` of `CastSpell` for the source card alone, `filter`
//! `Any`, from the zone of the scope. The card is not exiled when it leaves the stack.
//!
//! | The permission's `terms.cost` | IR | CR |
//! |---|---|---|
//! | none, or `Normal` | `Casting::OwnFrom` with no parts | 601.3 |
//! | `Additional`: mana, one other part, and life beside that | `Casting::OwnFrom` of those parts | 118.8 |
//! | `Alternate`, of the graveyard | `Casting::YardCost` | 118.9 |
//! | `Using` `Mutate`, of the graveyard | `Casting::YardMutate` | 702.140a |
//!
//! A condition, of the scope or of a `Conditional` around the static, is `flow::condition`'s, and
//! `Casting::If` puts it around the way to cast.
//!
//! A counter that the card enters with after such a cast (the terms' `effects`) is an entry beside it, for a spell
//! cast by it alone ([`with_entry`], CR 614.1c).
//!
//! Refused by shape, under one name, `shape:graveyard cast permission`: any
//! other part of that permission — another player affected, another action, another set of
//! cards, another filter, another origin zone, several changes, a static
//! kind that is not `Ordinary`, two conditions. A `Scoped` ability of either zone that is
//! not this shape, and one scoped over another zone, returns `None`: the
//! cycling family answers as it does today (`super::cycling::ability`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::player_set;
use super::statics::check_keys;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::{AltCost, Casting};
use gx_ir::cost::Cost;
use gx_ir::enter::Entry;
use gx_ir::filter::{PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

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
/// a graveyard cast.
fn deny() -> Refusal {
    shape("graveyard cast permission")
}

/// The one zone `v` lists, when it is the graveyard or exile.
fn zone(v: &Value) -> Option<Zone> {
    match v.arr()? {
        [z] => match z.str()? {
            "Graveyard" => Some(Zone::Graveyard),
            "Exile" => Some(Zone::Exile),
            _ => None,
        },
        _ => None,
    }
}

/// The static the ability `a` is, and the condition a `Conditional` around it names.
fn held(a: &Value) -> Option<(&Value, Option<&Value>)> {
    match kind(a) {
        Some("Static") => Some((args(a), None)),
        Some("Conditional") => match field(args(a), "then").arr()? {
            [one] if kind(one) == Some("Static") => {
                Some((args(one), Some(field(args(a), "condition"))))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The `PlayPermission` `c` states, when it is one.
fn permission(c: &Value) -> Option<&Value> {
    match only(args(c)) {
        Some(("PlayPermission", p)) if kind(c) == Some("PlayerRule") => Some(p),
        _ => None,
    }
}

/// The ability a `Scoped` ability's arguments `x` lower to, when it is this
/// family's; `None` leaves today's path (`super::cycling::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    reading(x, false)
}

/// [`ability`], of a permission whose spell also enters as its terms' `effects` say when `entry`.
fn reading(x: &Value, entry: bool) -> Option<Result<Ability, Refusal>> {
    let a = field(x, "ability");
    let from = zone(field(x, "zones"))?;
    let (st, inner) = held(a)?;
    let changes = field(st, "changes").arr()?;
    // Another static is another family's, or today's refusal.
    changes.iter().find_map(permission)?;
    Some(lower((x, from, entry), (a, st, inner), changes))
}

/// A permission to cast the card from the graveyard, after which it enters with a counter: the permission,
/// and an entry that holds for a spell cast by it (CR 601.3, 614.1c). `None` for any other ability.
pub(super) fn with_entry(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Scoped") || zone(field(x, "zones")) != Some(Zone::Graveyard) {
        return None;
    }
    let (st, _) = held(field(x, "ability"))?;
    let [change] = field(st, "changes").arr()? else {
        return None;
    };
    let terms = field(permission(change)?, "terms");
    let effects = field(terms, "effects");
    if effects.arr().is_none_or(<[Value]>::is_empty) {
        return None;
    }
    Some(own_entry(x, terms))
}

/// The two abilities of [`with_entry`].
fn own_entry(x: &Value, terms: &Value) -> Result<Vec<Ability>, Refusal> {
    let by_it = || Cond::AltCostPaid(AltCost::OwnYard);
    let Some(enters) = super::player_rule::permit::entering(terms)? else {
        return Err(deny());
    };
    if enters.tapped || enters.creature {
        return Err(deny());
    }
    let counters = enters.counters;
    let way = reading(x, true).unwrap_or_else(|| Err(deny()))?;
    // CR 118.8, 118.9: a spell cast for another cost, or for more, is not known as one cast by this.
    let bare = |c: &Casting| matches!(c, Casting::OwnFrom(_, c) if c.parts.is_empty());
    let own = match &way {
        Ability::Casting(c) => match &**c {
            Casting::If(_, c) => bare(c),
            c => bare(c),
        },
        _ => false,
    };
    if !own {
        return Err(deny());
    }
    let counters = counters
        .into_iter()
        .map(|k| (k, Num::When(Box::new(by_it()), Box::new(Num::Fixed(1)))))
        .collect();
    let entry = Entry {
        counters,
        ..Entry::default()
    };
    Ok(vec![way, Ability::Enter(Box::new(entry))])
}

/// The way to cast from the zone `from` that `x` states, whose static is `st`, under the condition
/// it names.
fn lower(
    (x, from, entry): (&Value, Zone, bool),
    (a, st, inner): (&Value, &Value, Option<&Value>),
    changes: &[Value],
) -> Result<Ability, Refusal> {
    let [change] = changes else {
        return Err(deny());
    };
    let p = permission(change).ok_or_else(deny)?;
    // TC1-I363: a key this family does not read would lower a wider
    // permission, so it refuses by the key's shape instead.
    check_keys(x, &["zones", "condition", "ability"])?;
    check_keys(st, &["kind", "affected", "changes"])?;
    check_keys(p, &["action", "cards", "filter", "origins", "terms"])?;
    if inner.is_some() {
        check_keys(args(a), &["condition", "then"])?;
    }
    if !own_card(st, p) || zone(field(p, "origins")) != Some(from) {
        return Err(deny());
    }
    let way = way((from, entry), field(p, "terms"))?;
    let when = match (Some(field(x, "condition")).filter(|c| !c.is_null()), inner) {
        (None, None) => return Ok(Ability::Casting(Box::new(way))),
        (Some(c), None) | (None, Some(c)) => {
            if kind(c) == Some("Compare") {
                check_keys(args(c), &["left", "test"])?;
            }
            super::flow::condition(c)?
        }
        (Some(_), Some(_)) => return Err(deny()),
    };
    // CR 601.3: what else such a way asks is not joined to a condition.
    if !matches!(&way, Casting::OwnFrom(_, c) if c.parts.is_empty()) {
        return Err(deny());
    }
    let when = Casting::If(Box::new(when), Box::new(way));
    Ok(Ability::Casting(Box::new(when)))
}

/// Whether the static `st` lets its controller cast the source card, and no other, by the
/// permission `p`.
fn own_card(st: &Value, p: &Value) -> bool {
    let cards = field(p, "cards");
    kind(st) == Some("Ordinary")
        && matches!(only(field(st, "affected")), Some(("Players", who))
            if player_set(who).ok() == Some(PlayerSet::One(PlayerRef::You)))
        && field(p, "action").str() == Some("CastSpell")
        && kind(field(p, "filter")) == Some("Any")
        && kind(cards) == Some("One")
        && kind(args(cards)) == Some("Source")
}

/// The way to cast the permission's `terms` name: the mana cost, that and more (CR 118.8), or
/// from a graveyard, another cost in its place (CR 118.9). Any other term refuses.
fn way((from, entry): (Zone, bool), terms: &Value) -> Result<Casting, Refusal> {
    let own = || Casting::OwnFrom(from, Box::new(Cost { parts: Vec::new() }));
    if null(Some(terms)) {
        return Ok(own());
    }
    let cost = field(terms, "cost");
    let normal = cost.is_null() || cost.str() == Some("Normal");
    let keys = if entry {
        &["cost", "effects"][..]
    } else {
        &["cost"]
    };
    check_keys(terms, keys).map_err(|_| deny())?;
    // Each other term was judged at its default above: read.
    let others = terms.obj().unwrap_or(&[]).iter();
    for (_, v) in others.filter(|(k, _)| k != "effects" && (k != "cost" || normal)) {
        crate::fields::read(v);
    }
    let (added, parts) = match only(cost) {
        _ if normal => return Ok(own()),
        Some(("Using", k)) if from == Zone::Graveyard && k.str() == Some("Mutate") => {
            return Ok(Casting::YardMutate);
        }
        Some(("Using", k))
            if from == Zone::Graveyard && matches!(k.str(), Some("Blitz" | "Warp")) =>
        {
            return Ok(Casting::YardAlt);
        }
        Some(("Additional", c)) => (true, c),
        Some(("Alternate", c)) => (false, c),
        _ => return Err(deny()),
    };
    if kind(parts) != Some("Cost") {
        return Err(deny());
    }
    let cost = match added {
        true => super::casting::beside_own(args(parts))?,
        false => super::casting::alternative(args(parts))?,
    };
    match cost {
        Casting::AlternativeCost(c) if added => Ok(Casting::OwnFrom(from, c)),
        Casting::AlternativeCost(c) if from == Zone::Graveyard => Ok(Casting::YardCost(c)),
        _ => Err(deny()),
    }
}
