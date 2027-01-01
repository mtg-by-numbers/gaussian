//! `gx-front::lower::casting`: the casting lowering family: ways to cast a spell other than the printed one (CR 601.2b, 601.2f, 118.9, 702.34a).
//!
//! Lowered, to [`Casting`]:
//!
//! - a `Permission` of origin `Flashback` from the card's owner's graveyard,
//!   for an instant or sorcery, whose spell is exiled when it leaves the
//!   stack (CR 702.34a), at a cost that is mana only (`Mana`), the card's own
//!   mana cost (`ManaCostOf` the source), or at most one mana part beside one
//!   supported non-mana leg (fixed positive life, battlefield sacrifice,
//!   non-random discard, tap of untapped permanents you control, or supported
//!   zone move);
//! - a `ReduceCost` of the spell itself ([`amount::own`]) by constant amounts or
//!   by a number, generic or one colour (CR 601.2f, 118.7);
//! - an `AdditionalCost` that is mana only, once and not optional, or that has
//!   one discard, chosen or at random, sacrifice, fixed life payment, tap of untapped
//!   permanents, counters put on a permanent, or supported zone move (and at most one mana part), or
//!   "pay X life", "discard X cards" or "exile X cards from your graveyard",
//!   the X announced with the spell (`xcost`), to
//!   `Casting::AdditionalCost` (CR 601.2b, 601.2h, 118.3, 118.8);
//! - an `AlternativeCost` whose parts are empty (`{0}`), mana, or mana plus
//!   at most one non-mana leg: tap of `n` untapped permanents its caster
//!   controls, zone sacrifice, non-random discard, fixed life payment, or zone
//!   move (CR 118.3, 118.9, 601.2b, 601.2h);
//! - a `Flash` permission whose additional cost is mana only (flash for a
//!   mana surcharge), to `Casting::FlashFor` (CR 601.3c,
//!   702.8a); any other cost is `shape:flash cost`.
//!
//! Refused by shape, each counted under its own name:
//! `shape:additional cost parts` (any other part, a second non-mana part), `shape:alternative cost
//! parts` (a part of an alternative cost outside mana plus at most one
//! supported non-mana leg, or a second non-mana leg),
//! `shape:alternative cost taps` (a tap selection that is not one `Exactly n`),
//! `shape:conditional cast cost` (`Ability::CostBranch`, or a rule under an `If` this family does not lower),
//! `shape:cast permission` (another origin, another zone, another player, a
//! rider that is not the flashback exile), `shape:flashback cost` (a cost with
//! a part that is not mana), `shape:cost amounts` (several amounts, one of them
//! a number), `shape:counted cost colour`, `shape:cost colour` and
//! `shape:cost symbol`; a number no reader names keeps its own refusal.
//! Any other `CastingRule` (spend as any type, ...) returns `None`:
//! today's refusal by its kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub(super) mod amount;
pub(super) mod as_cast;
pub(super) mod when;
mod xcost;

use super::filter::colour;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use amount::mana_of;
use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost, Pips};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;

/// The key of a one-entry object, and its value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => {
            crate::fields::read(x);
            Some((k.as_str(), x))
        }
        _ => None,
    }
}

/// The symbols of a mana cost: generic counts and single colours.
fn symbols(syms: &Value) -> Result<Pips, Refusal> {
    let mut out = Vec::new();
    for s in syms.arr().ok_or_else(|| shape("cost symbol"))? {
        match only(s) {
            Some(("Generic", n)) => out.push((
                None,
                n.int()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or_else(|| shape("cost symbol"))?,
            )),
            Some(("Color", c)) => out.push((
                Some(mana_of(
                    c.str()
                        .and_then(colour)
                        .ok_or_else(|| shape("cost symbol"))?,
                )),
                1,
            )),
            _ => return Err(shape("cost symbol")),
        }
    }
    Ok(out)
}

/// The parts of a cost: `[Mana]` is its symbols, `[ManaCostOf Source]` the
/// card's own cost (`None`); any other part is `why`.
fn mana_cost(cost: &Value, why: &str) -> Result<Option<Pips>, Refusal> {
    let parts = cost
        .get("parts")
        .and_then(Value::arr)
        .ok_or_else(|| shape(why))?;
    match parts {
        [p] => match only(p) {
            Some(("Mana", syms)) => symbols(syms).map(Some),
            Some(("ManaCostOf", of)) if kind(of) == Some("Source") => Ok(None),
            _ => Err(shape(why)),
        },
        _ => Err(shape(why)),
    }
}

/// A flashback permission (CR 702.34a): from the owner's graveyard, to be cast
/// by the owner, an instant or sorcery, exiled on leaving the stack.
fn permission(p: &Value) -> Result<Casting, Refusal> {
    let bad = || shape("cast permission");
    if p.get("origin").and_then(Value::str) != Some("Flashback")
        || p.get("leave_stack").and_then(Value::str) != Some("Exile")
    {
        return Err(bad());
    }
    let owner = |v: Option<&Value>| {
        v.is_some_and(|v| {
            kind(v) == Some("OwnerOf") && v.get("args").is_some_and(|s| kind(s) == Some("Source"))
        })
    };
    let from = p
        .get("from")
        .and_then(|f| f.get("Players"))
        .ok_or_else(bad)?;
    let one = from.get("players").ok_or_else(bad)?;
    if from.get("zone").and_then(Value::str) != Some("Graveyard")
        || kind(one) != Some("One")
        || !owner(one.get("args"))
        || !owner(p.get("player"))
    {
        return Err(bad());
    }
    // CR 702.34a: flashback is of an instant or sorcery card.
    let req = p.get("require").ok_or_else(bad)?;
    let types = req.get("args").and_then(Value::arr).ok_or_else(bad)?;
    let named = |t: &str| {
        types
            .iter()
            .any(|x| kind(x) == Some("CardType") && x.get("args").and_then(Value::str) == Some(t))
    };
    if kind(req) != Some("AnyOf") || types.len() != 2 || !named("Instant") || !named("Sorcery") {
        return Err(bad());
    }
    let cost = p.get("cost").ok_or_else(|| shape("flashback cost"))?;
    let parts = cost
        .get("parts")
        .and_then(Value::arr)
        .ok_or_else(|| shape("flashback cost"))?;
    if matches!(parts, [one] if matches!(only(one), Some(("Mana" | "ManaCostOf", _)))) {
        return Ok(Casting::Flashback(
            match mana_cost(cost, "flashback cost") {
                Ok(Some(pips)) => FlashCost::Mana(pips),
                Ok(None) => FlashCost::Printed,
                // CR 107.3a, 107.4e: with `{X}` or a hybrid symbol it is no list of pips.
                Err(_) => flashback_cost(parts)?,
            },
        ));
    }
    flashback_cost(parts).map(Casting::Flashback)
}

/// Whether a lowered non-mana cost part is supported in a flashback cost
/// (CR 702.34a, 118.3): fixed positive life payment, fixed-count battlefield
/// sacrifice, non-random discard, fixed-count tap of untapped permanents you
/// control, or a supported zone move.
fn supported_flashback_part(part: &CostPart) -> bool {
    let you = Some(PlayerSet::One(PlayerRef::You));
    match part {
        CostPart::PayLife(gx_ir::value::Value::Fixed(n)) => *n > 0 && u16::try_from(*n).is_ok(),
        CostPart::Sacrifice {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    ..
                },
            count,
        }
        | CostPart::TapUntapped {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    ..
                },
            count,
        } => *count > 0 && (players.is_none() || *players == you),
        CostPart::Discard {
            count,
            random: false,
            ..
        } => *count > 0,
        CostPart::Move { set, count, to } => move_additional(set, *count, *to),
        CostPart::Behold(..) => true,
        _ => false,
    }
}

/// A flashback cost with at most one supported non-mana leg and at most one mana
/// part, in either order (CR 702.34a, 118.3); any other shape keeps
/// `shape:flashback cost`.
fn flashback_cost(parts: &[Value]) -> Result<FlashCost, Refusal> {
    let bad = || shape("flashback cost");
    if parts.is_empty() || parts.len() > 2 {
        return Err(bad());
    }
    let (mut mana, mut leg) = (None, None);
    for p in parts {
        match only(p) {
            Some(("Mana", syms)) if mana.is_none() => {
                mana = Some(super::ability::mana_cost(syms).map_err(|_| bad())?)
            }
            Some(("Life" | "Sacrifice" | "Discard" | "ChangeTapState" | "Move" | "Behold", _))
                if leg.is_none() =>
            {
                let part = super::ability::cost_part(p).map_err(|_| bad())?;
                if !supported_flashback_part(&part) {
                    return Err(bad());
                }
                leg = Some(part);
            }
            _ => return Err(bad()),
        }
    }
    let parts = mana.map(CostPart::Mana).into_iter().chain(leg).collect();
    Ok(FlashCost::Cost(Box::new(Cost { parts })))
}

/// Reads `{"TargetsBeyond": n}` from an additional cost's `repetition` field.
fn targets_beyond(v: &Value) -> Option<u8> {
    let (k, n) = only(v)?;
    (k == "TargetsBeyond")
        .then(|| n.int().and_then(|n| u8::try_from(n).ok()))
        .flatten()
}

/// A required additional cost repeated per target past `beyond` (CR 601.2c,
/// 601.2f, 118.9d): mana parts and at most one fixed positive life payment
/// (CR 119.4, 118.3); any other part refuses `shape:per-target cost parts`.
fn per_target_additional(parts: &[Value], beyond: u8) -> Result<Casting, Refusal> {
    let bad = || shape("per-target cost parts");
    let mut out = Vec::with_capacity(parts.len());
    let mut life = false;
    for p in parts {
        match only(p) {
            Some(("Mana", syms)) => out.push(CostPart::Mana(super::ability::mana_cost(syms)?)),
            Some(("Life", n))
                if !life && n.get("kind").and_then(Value::str) == Some("Constant") =>
            {
                let n = n.get("args").and_then(Value::int).ok_or_else(bad)?;
                let n = i32::try_from(n)
                    .ok()
                    .filter(|&n| n > 0 && n <= i32::from(u16::MAX));
                life = true;
                out.push(CostPart::PayLife(gx_ir::value::Value::Fixed(
                    n.ok_or_else(bad)?,
                )));
            }
            _ => return Err(bad()),
        }
    }
    Ok(Casting::PerTarget {
        cost: Box::new(Cost { parts: out }),
        beyond,
    })
}

/// A required additional cost, once (CR 601.2b) or per target past `beyond`
/// (CR 601.2c, 601.2f): mana only, or once with one discard, sacrifice, fixed
/// life, tap, or move part (CR 601.2h, 118.3, 118.8), beside at most one mana
/// part.
fn additional(a: &Value) -> Result<Casting, Refusal> {
    let cost = a.get("cost").unwrap_or(&Value::Null);
    let req = a.get("optional") == Some(&Value::Bool(false));
    let parts = cost.get("parts").and_then(Value::arr).unwrap_or(&[]);
    // CR 601.2b, 118.8b, 701.59c: "you may collect evidence N", "you may reveal a Dragon card".
    if optional_part(a).is_some() {
        let c = Box::new(xcost::cost(cost)?);
        return Ok(match as_cast::noted() {
            Some(k) => Casting::OptionalOr(c, Box::new(k)),
            None => Casting::KickerCost(c),
        });
    }
    if req
        && !parts.is_empty()
        && let Some(beyond) = a.get("repetition").and_then(targets_beyond)
    {
        return per_target_additional(parts, beyond);
    }
    // CR 601.2b: "you may sacrifice any number" is the choice of a number, none among them.
    let req = req || parts.iter().any(super::lanes::paid_cast::is_any_number);
    let once = req && a.get("repetition").and_then(Value::str) == Some("Once");
    let mana = parts
        .iter()
        .all(|p| only(p).is_some_and(|(k, _)| k == "Mana"));
    if !once || parts.is_empty() {
        return Err(shape("additional cost parts"));
    }
    if !mana {
        return non_mana_additional(cost);
    }
    let mut pips = Vec::new();
    for p in parts {
        if let Some((_, syms)) = only(p) {
            pips.extend(symbols(syms)?);
        }
    }
    Ok(Casting::AdditionalMana(pips))
}

/// The one part of the additional cost `a` that may be paid once or not: evidence (CR 701.59c) or a card
/// shown (CR 701.20a). Whether it was paid is asked of the bits every optional cost has
/// (`super::mech::kw3::bargain`).
pub(super) fn optional_part(a: &Value) -> Option<&Value> {
    let part = match a.get("cost")?.get("parts")?.arr()? {
        [p] => p,
        _ => return None,
    };
    let once = a.get("optional") == Some(&Value::Bool(true))
        && a.get("repetition").and_then(Value::str) == Some("Once");
    let evidence = |k: &Value| k.get("action").and_then(Value::str) == Some("CollectEvidence");
    let known = part.get("Keyword").is_some_and(evidence) || part.get("Reveal").is_some();
    (once && known).then_some(part)
}

/// Whether a `Move` cost part is a required additional spell cost leg the
/// engine can pay (CR 118.3, 118.8, 601.2b, 601.2h): at least one permanent
/// you control returned to hand or exiled, card(s) exiled from your hand, or
/// card(s) exiled or returned to hand from your graveyard.
fn move_additional(set: &ObjSet, count: u8, to: Destination) -> bool {
    if count == 0 {
        return false;
    }
    let you = Some(PlayerSet::One(PlayerRef::You));
    match (set, to) {
        (
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players,
                ..
            },
            Destination::Hand | Destination::Exile,
        ) => players.is_none() || *players == you,
        (
            ObjSet::Zone {
                zone: Zone::Hand,
                players,
                ..
            },
            Destination::Exile,
        ) => *players == you,
        (
            ObjSet::Zone {
                zone: Zone::Graveyard,
                players,
                ..
            },
            Destination::Exile | Destination::Hand,
        ) => *players == you,
        // CR 701.4a: a permanent or a card of the hand, beheld and exiled.
        (ObjSet::Union(v), Destination::Exile) => v.iter().all(|s| {
            matches!(s, ObjSet::Zone { zone: Zone::Battlefield | Zone::Hand, players, .. } if *players == you)
        }),
        _ => false,
    }
}

/// An additional cost with a part past mana (CR 601.2b, 601.2h, 118.3, 118.8):
/// at most one `Mana` part and exactly one discard, chosen or at random (CR 701.9b), sacrifice,
/// fixed positive life payment, tap of untapped permanents, counters put on a permanent
/// (CR 122.6), or supported zone move. Any other part, a second one or a zero count keeps
/// `shape:additional cost parts`.
fn non_mana_additional(cost: &Value) -> Result<Casting, Refusal> {
    let bad = || shape("additional cost parts");
    let c = xcost::cost(cost).map_err(|_| bad())?;
    // CR 601.2b: paid one way of several, each a cost of its own.
    if let [CostPart::OneOf(_)] = &c.parts[..] {
        return Ok(Casting::AdditionalCost(Box::new(c)));
    }
    let (mut mana, mut other) = (0, 0);
    let (mut life_or_move, mut tap) = (false, false);
    for p in &c.parts {
        match p {
            CostPart::Mana(_) => mana += 1,
            CostPart::Discard { .. }
            | CostPart::Sacrifice { .. }
            | CostPart::PutCountersOn { .. } => other += 1,
            CostPart::PayLife(gx_ir::value::Value::Fixed(n))
                if *n > 0 && u16::try_from(*n).is_ok() =>
            {
                other += 1;
                life_or_move = true;
            }
            // CR 107.3a: "pay X life", the X announced with the spell.
            CostPart::PayLife(gx_ir::value::Value::X) | CostPart::Announced { .. } => other += 1,
            CostPart::TapUntapped {
                count,
                set:
                    ObjSet::Zone {
                        zone: Zone::Battlefield,
                        players,
                        ..
                    },
            } if *count > 0
                && (players.is_none() || *players == Some(PlayerSet::One(PlayerRef::You))) =>
            {
                other += 1;
                tap = true;
            }
            CostPart::Move { set, count, to } if move_additional(set, *count, *to) => {
                other += 1;
                life_or_move = true;
            }
            CostPart::RevealHand | CostPart::RevealCards { .. } | CostPart::Helped { .. } => {
                other += 1;
            }
            _ => return Err(bad()),
        }
    }
    if mana > 1 || other != 1 {
        return Err(bad());
    }
    // Wrong-lowering toggles for CR 118.8 / 601.2b compile mutants.
    if (life_or_move && crate::toggle::on("required-additional-life-move-dropped"))
        || (tap && crate::toggle::on("required-additional-tap-dropped"))
    {
        return Ok(Casting::AdditionalMana(Vec::new()));
    }
    Ok(Casting::AdditionalCost(Box::new(c)))
}

/// The tap part of an alternative cost (CR 602.2b, 601.2h): one selection,
/// `Exactly n` of a set the caster controls.
fn tap_part(a: &Value) -> Result<CostPart, Refusal> {
    let bad = || shape("alternative cost taps");
    if !matches!(a.get("tapped"), Some(Value::Bool(true)))
        || matches!(a.get("symbol"), Some(Value::Bool(true)))
    {
        return Err(bad());
    }
    let Some([sel]) = a.get("selections").and_then(Value::arr) else {
        return Err(bad());
    };
    let n = sel
        .get("choose")
        .and_then(|c| c.get("Exactly"))
        .filter(|e| kind(e) == Some("Constant"))
        .and_then(|e| e.get("args").and_then(Value::int))
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(bad)?;
    let set = super::filter::set(sel.get("objects").unwrap_or(&Value::Null))
        .map_err(|_| shape("alternative cost parts"))?;
    Ok(CostPart::TapUntapped { count: n, set })
}

/// Whether a lowered non-mana cost part is supported on a `flag::ALTERNATIVE`
/// casting record (`gx-compile::casting::alternative`; CR 118.3, 118.9, 601.2h).
fn supported_alt_part(part: &CostPart) -> bool {
    match part {
        CostPart::Sacrifice {
            set: ObjSet::Zone { .. },
            count,
        }
        | CostPart::Move {
            set: ObjSet::Zone { .. },
            count,
            ..
        } => *count > 0,
        CostPart::Discard {
            count,
            random: false,
            ..
        } => *count > 0,
        CostPart::PayLife(gx_ir::value::Value::Fixed(n)) => u16::try_from(*n).is_ok(),
        CostPart::RevealHand | CostPart::CollectEvidence(_) | CostPart::PayEnergy(_) => true,
        CostPart::RemoveCounters {
            from: ObjSet::Zone { .. },
            count: gx_ir::value::Value::Fixed(n),
            ..
        } => *n > 0,
        _ => false,
    }
}

/// Whether `(k, a)` is a non-tap, non-mana alternative-cost part handled by
/// `ability::cost_part` and [`supported_alt_part`].
fn alt_part_kind(k: &str, a: &Value) -> bool {
    matches!(
        k,
        "Sacrifice" | "Discard" | "Life" | "Move" | "Energy" | "Keyword"
    ) || (k == "PlayerAction" && super::ability::is_reveal_hand_action(a))
}

/// An alternative cost (CR 118.3, 118.9, 601.2b, 601.2h): empty (`{0}`),
/// mana, or mana with at most one non-mana leg (tap of untapped permanents,
/// zone sacrifice, non-random discard, fixed life payment, zone move,
/// revealing your hand, energy or evidence).
pub(crate) fn alternative(cost: &Value) -> Result<Casting, Refusal> {
    parts_of(cost, false)
}

/// A cost paid beside a card's own (CR 118.8): as [`alternative`], and with `Life` beside its one part that is no mana,
/// and counters taken from among permanents (CR 122.1) as such a part.
pub(super) fn beside_own(cost: &Value) -> Result<Casting, Refusal> {
    parts_of(cost, true)
}

/// The part `p`, named `k` with the arguments `a`, that is no mana, of such a cost ([`parts_of`]).
fn no_mana(p: &Value, (k, a): (&str, &Value)) -> Result<Option<CostPart>, Refusal> {
    if k == "ChangeTapState" {
        return tap_part(a).map(Some);
    }
    let part = super::ability::cost_part(p)?;
    if !supported_alt_part(&part) {
        return Err(shape("alternative cost parts"));
    }
    // CR 118.9, 601.2h: wrong compile drops non-mana alternative-cost legs.
    let dropped = crate::toggle::on("alternative-cost-non-mana-dropped");
    Ok((!dropped).then_some(part))
}

/// [`alternative`], and with `beside` [`beside_own`].
fn parts_of(cost: &Value, beside: bool) -> Result<Casting, Refusal> {
    let parts = cost
        .get("parts")
        .and_then(Value::arr)
        .ok_or_else(|| shape("alternative cost parts"))?;
    let mut out = Vec::with_capacity(parts.len());
    let mut non_mana = 0u8;
    let life = |p: &&Value| matches!(only(p), Some(("Life", _)));
    let mut spare = parts.iter().filter(life).count() == 1 && beside;
    for p in parts {
        match only(p) {
            Some(("Mana", syms)) => out.push(CostPart::Mana(super::ability::mana_cost(syms)?)),
            // CR 113.10: the mana cost of the card that is given the ability.
            Some(("ManaCostOf", of)) if kind(of) == Some("Source") => {
                out.push(CostPart::ManaCostOf(gx_ir::filter::ObjRef::Source));
            }
            Some((k, a))
                if k == "ChangeTapState"
                    || alt_part_kind(k, a)
                    || beside && k == "RemoveCounters" =>
            {
                if !(k == "Life" && core::mem::take(&mut spare)) {
                    non_mana = non_mana.saturating_add(1);
                }
                if non_mana > 1 {
                    return Err(shape("alternative cost parts"));
                }
                out.extend(no_mana(p, (k, a))?);
            }
            _ => return Err(shape("alternative cost parts")),
        }
    }
    // CR 113.6d: the cost the object's own ability sets for the cast.
    if crate::toggle::on("alternative-cost-parts-dropped") {
        out.clear();
    }
    Ok(Casting::AlternativeCost(Box::new(Cost { parts: out })))
}

/// `Flash { additional_cost }` (CR 601.3c, 702.8a): cast as though it had
/// flash for a mana surcharge, or for what is beheld (CR 701.4a).
fn flash_for(v: &Value) -> Result<Casting, Refusal> {
    let cost = v
        .get("additional_cost")
        .ok_or_else(|| shape("flash cost"))?;
    if let Some([p]) = cost.get("parts").and_then(Value::arr)
        && matches!(only(p), Some(("Behold", _)))
    {
        return super::ability::cost_part(p).map(|p| Casting::FlashWith(Box::new(p)));
    }
    match mana_cost(cost, "flash cost")? {
        Some(p) if !p.is_empty() => Ok(Casting::FlashFor(p)),
        _ => Err(shape("flash cost")),
    }
}

/// What `a`, one node that is an optional cost and what the spell costs less for it, holds (CR 118.8b, 601.2f):
/// the cost, the reduction, and whether it is paid once or not, as evidence is (CR 701.59c), rather than any number
/// of times.
fn paid_less(a: &Value) -> Option<(&Value, &Value, bool)> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Casting") {
        return None;
    }
    let x = args(a).get("ReduceForEachPaid")?;
    let cost = x.get("cost")?;
    let [part] = cost.get("parts")?.arr()? else {
        return None;
    };
    let action = |k: &Value| k.get("action").and_then(Value::str) == Some("CollectEvidence");
    let once = part.get("Keyword").is_some_and(action);
    Some((cost, x.get("reductions")?, once))
}

/// The cost of [`paid_less`] that is paid at most once: its bit is that of a bargain.
pub(super) fn paid_less_once(a: &Value) -> Option<&Value> {
    paid_less(a).filter(|p| p.2).map(|p| p.0)
}

/// The rules that [`paid_less`] is: a cost paid once and its reduction in the kicker family's shape, as a bargain and
/// its reduction are, or one rule for both.
pub(super) fn paid_less_rules(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let (cost, less, once) = paid_less(a)?;
    Some(xcost::cost(cost).and_then(|cost| {
        let (cost, less) = (Box::new(cost), amount::own(less)?);
        let rules = match less {
            _ if once => vec![
                Casting::KickerCost(cost),
                Casting::If(Box::new(Cond::Kicked), Box::new(less)),
            ],
            Casting::ReduceSelf(pips) => vec![Casting::OptionalEach(cost, pips)],
            _ => return Err(shape("cost amount")),
        };
        let rule = |c| Ability::Casting(Box::new(c));
        Ok(rules.into_iter().map(rule).collect())
    }))
}

/// The ability a `Casting` or `CostBranch` ability's arguments `x` lower to, or `None` for today's `Ability::<kind>` refusal (`super::ability::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    let Some((k, v)) = only(x) else {
        // A bare rule (`SpendAsThoughAnyType`) or a `CostBranch`'s own shape.
        return x
            .obj()
            .is_some()
            .then(|| Err(shape("conditional cast cost")));
    };
    let c = match k {
        "Permission" => permission(v),
        "ReduceCost" => amount::own(v),
        "AdditionalCost" => additional(v),
        "AlternativeCost" => alternative(v),
        "Flash" => flash_for(v),
        "FlashWithRider" => when::flash_until_cleanup(v),
        "If" => when::conditional(v),
        "Require" => when::require(v),
        _ => return None,
    };
    Some(c.map(|c| Ability::Casting(Box::new(c))))
}
