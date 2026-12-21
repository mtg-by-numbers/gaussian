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
//! - a `ReduceCost` of the spell itself by constant amounts, generic or one
//!   colour (CR 601.2f, 118.7);
//! - an `AdditionalCost` that is mana only, once and not optional, or that has
//!   one non-random discard, sacrifice, fixed life payment, tap of untapped
//!   permanents, or supported zone move (and at most one mana part), or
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
//! `shape:additional cost parts` (any other part, a second non-mana part, a
//! random discard), `shape:alternative cost
//! parts` (a part of an alternative cost outside mana plus at most one
//! supported non-mana leg, or a second non-mana leg),
//! `shape:alternative cost taps` (a tap selection that is not one `Exactly n`),
//! `shape:conditional cast cost` (`CastingRule::If`, `Ability::CostBranch`),
//! `shape:cast permission` (another origin, another zone, another player, a
//! rider that is not the flashback exile), `shape:flashback cost` (a cost with
//! a part that is not mana), `shape:cost amount` (an amount that counts) and
//! `shape:cost symbol`.
//! Any other `CastingRule` (spend as any type, ...) returns `None`:
//! today's refusal by its kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod xcost;
use super::filter::{card_type, colour};
use super::{Refusal, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost, Pips};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Destination, Mana};
use gx_ir::filter::{CardType, Colour, ObjSet, PlayerRef, PlayerSet, Zone};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Ability::Casting",
    "Ability::CostBranch",
    "CastingOrigin::Flashback",
    "CastingRule::Permission",
    "CastingRule::AlternativeCost",
    "CastingRule::ReduceCost",
    "CastingRule::AdditionalCost",
    "CastingRule::If",
    "CastingRule::Flash",
    "CostRepetition::Once",
    "CostRepetition::TargetsBeyond",
    // The permission's `leave_stack`, checked to be exile (CR 702.34a).
    "Destination::Exile",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "casting/14";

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

fn mana_of(c: Colour) -> Mana {
    match c {
        Colour::W => Mana::W,
        Colour::U => Mana::U,
        Colour::B => Mana::B,
        Colour::R => Mana::R,
        Colour::G => Mana::G,
    }
}

fn amount(v: &Value) -> Result<u8, Refusal> {
    let n = if kind(v) == Some("Constant") {
        v.get("args").and_then(Value::int)
    } else {
        None
    };
    n.and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("cost amount"))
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
            match mana_cost(cost, "flashback cost")? {
                Some(pips) => FlashCost::Mana(pips),
                None => FlashCost::Printed,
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
        _ => false,
    }
}

/// A flashback cost with one supported non-mana leg and at most one mana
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
                mana = Some(mana_part(syms).map_err(|_| bad())?)
            }
            Some(("Life" | "Sacrifice" | "Discard" | "ChangeTapState" | "Move", _))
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
    let l = leg.ok_or_else(bad)?;
    let parts = match mana {
        Some(m) => vec![CostPart::Mana(m), l],
        None => vec![l],
    };
    Ok(FlashCost::Cost(Box::new(Cost { parts })))
}

/// True when `v` is `ControlledBy(One(AbilityController))`.
fn controlled_by_you(v: &Value) -> bool {
    kind(v) == Some("ControlledBy")
        && v.get("args").is_some_and(|one| {
            kind(one) == Some("One")
                && one
                    .get("args")
                    .is_some_and(|p| kind(p) == Some("AbilityController"))
        })
}

/// The card type when `v` is `CardType(<name>)`.
fn card_type_clause(v: &Value) -> Option<CardType> {
    (kind(v) == Some("CardType"))
        .then(|| v.get("args").and_then(Value::str))
        .flatten()
        .and_then(|s| card_type(s).ok())
}

/// A generic `ReduceCost` entry whose amount is the sum of power of permanents
/// of one card type its caster controls on the battlefield (CR 601.2f, 118.7a).
fn reduce_by_power(r: &Value) -> Option<CardType> {
    if !matches!(r.get("color"), None | Some(Value::Null)) {
        return None;
    }
    let amt = r.get("amount")?;
    if kind(amt) != Some("Aggregate") {
        return None;
    }
    let a = amt.get("args")?;
    if a.get("aggregation").and_then(Value::str) != Some("Sum")
        || a.get("property").and_then(Value::str) != Some("Power")
    {
        return None;
    }
    let objs = a.get("objects")?;
    if kind(objs) != Some("Zone") {
        return None;
    }
    let z = objs.get("args")?;
    if kind(z) != Some("Permanent") {
        return None;
    }
    match z.get("scope").and_then(only) {
        Some(("Shared", v)) if v.str() == Some("Battlefield") => {}
        _ => return None,
    }
    let f = z.get("filter")?;
    if kind(f) != Some("AllOf") {
        return None;
    }
    let [c0, c1] = f.get("args").and_then(Value::arr)? else {
        return None;
    };
    if controlled_by_you(c0) {
        card_type_clause(c1)
    } else if controlled_by_you(c1) {
        card_type_clause(c0)
    } else {
        None
    }
}

/// "This spell costs {N} less": constants (generic or one colour that spills
/// into generic, CR 118.7c), or a single generic reduction counted by the
/// total power of the caster's permanents of one card type (CR 601.2f, 118.7a).
fn reduce(rs: &Value) -> Result<Casting, Refusal> {
    let entries = rs.arr().ok_or_else(|| shape("cost amount"))?;
    if let [r] = entries
        && let Some(t) = reduce_by_power(r)
    {
        return Ok(Casting::ReduceByPower(t));
    }
    if let [r] = entries
        && let Some(set) = reduce_by_count(r)
    {
        return Ok(Casting::ReduceByCount(Box::new(set)));
    }
    if let [r] = entries
        && let Some(v) = reduce_by_party(r)
    {
        return Ok(Casting::ReduceByValue(v));
    }
    if let [r] = entries
        && let Some(v) = reduce_by_devotion(r)
    {
        return Ok(Casting::ReduceByValue(v?));
    }
    let mut out = Vec::new();
    for r in entries {
        let n = amount(r.get("amount").unwrap_or(&Value::Null))?;
        let c = match r.get("color").and_then(Value::str) {
            None => None,
            Some(c) => Some(mana_of(colour(c).ok_or_else(|| shape("cost symbol"))?)),
        };
        out.push((c, n));
    }
    Ok(Casting::ReduceSelf(out))
}

/// One uncoloured reduction counted by its caster's devotion to one colour
/// (CR 601.2f, 118.7a, 700.5): "costs {X} less, where X is your devotion to
/// black". `None` when the amount counts no mana symbols; the refusal of
/// `lanes::m1_thisway::devotion` when the symbols are not those of the
/// permanents the caster controls. Devotion to two colours refuses: the count
/// of a hybrid symbol of both is wrong until #6681.
fn reduce_by_devotion(r: &Value) -> Option<Result<gx_ir::value::Value, Refusal>> {
    use gx_ir::{arith::Expr, value::Value as V};
    if !matches!(r.get("color"), None | Some(Value::Null)) {
        return None;
    }
    let a = r.get("amount")?;
    (kind(a) == Some("CountManaSymbols")).then(|| match super::lanes::m1_thisway::devotion(a)? {
        V::Expr(e) if matches!(*e, Expr::Devotion(m) if m.count_ones() != 1) => {
            Err(shape("cost amount devotion colours"))
        }
        v => Ok(v),
    })
}

/// One uncoloured reduction counted by the size of a player's party (CR 601.2f,
/// 118.7a, 700.8): "for each creature in your party". `None` when the amount
/// is anything else.
fn reduce_by_party(r: &Value) -> Option<gx_ir::value::Value> {
    if !matches!(r.get("color"), None | Some(Value::Null)) {
        return None;
    }
    let a = r.get("amount")?;
    if kind(a) != Some("PartySize") {
        return None;
    }
    let p = super::filter::player_ref(a.get("args")?).ok()?;
    Some(gx_ir::value::Value::Expr(Box::new(
        gx_ir::arith::Expr::PartySize(p),
    )))
}

/// One uncoloured reduction counted by `CountObjects` of a zone set (CR
/// 601.2f, 118.7a): "for each creature on the battlefield". `None` when the
/// amount is not that; the compiler decides which sets it can read.
pub(super) fn reduce_by_count(r: &Value) -> Option<ObjSet> {
    if !matches!(r.get("color"), None | Some(Value::Null)) {
        return None;
    }
    let a = r.get("amount")?;
    if kind(a) != Some("CountObjects") {
        return None;
    }
    let set = super::filter::set(a.get("args")?).ok()?;
    matches!(set, ObjSet::Zone { .. }).then_some(set)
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
            Some(("Mana", syms)) => out.push(CostPart::Mana(mana_part(syms)?)),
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
    if req
        && !parts.is_empty()
        && let Some(beyond) = a.get("repetition").and_then(targets_beyond)
    {
        return per_target_additional(parts, beyond);
    }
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
        _ => false,
    }
}

/// An additional cost with a part past mana (CR 601.2b, 601.2h, 118.3, 118.8):
/// at most one `Mana` part and exactly one non-random discard, sacrifice,
/// fixed positive life payment, tap of untapped permanents, or supported zone
/// move. Any other part, a second one, a zero count, or a random discard keeps
/// `shape:additional cost parts`.
fn non_mana_additional(cost: &Value) -> Result<Casting, Refusal> {
    let bad = || shape("additional cost parts");
    let c = xcost::cost(cost).map_err(|_| bad())?;
    let (mut mana, mut other) = (0, 0);
    let (mut life_or_move, mut tap) = (false, false);
    for p in &c.parts {
        match p {
            CostPart::Mana(_) => mana += 1,
            CostPart::Discard { random: false, .. } | CostPart::Sacrifice { .. } => other += 1,
            CostPart::PayLife(gx_ir::value::Value::Fixed(n))
                if *n > 0 && u16::try_from(*n).is_ok() =>
            {
                other += 1;
                life_or_move = true;
            }
            // CR 107.3a: "pay X life", the X announced with the spell.
            CostPart::PayLife(gx_ir::value::Value::X)
            | CostPart::DiscardX { .. }
            | CostPart::ExileX { .. }
            | CostPart::SacrificeX { .. } => other += 1,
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
            CostPart::RevealHand => other += 1,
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

/// The mana part of an alternative cost as a [`ManaCost`]: the same symbols
/// [`symbols`] accepts, so a hybrid or Phyrexian pip keeps its refusal.
fn mana_part(syms: &Value) -> Result<ManaCost, Refusal> {
    let mut m = ManaCost::default();
    for (c, n) in symbols(syms)? {
        match c {
            None => m.generic = m.generic.saturating_add(n),
            Some(Mana::W) => m.pips[0] = m.pips[0].saturating_add(n),
            Some(Mana::U) => m.pips[1] = m.pips[1].saturating_add(n),
            Some(Mana::B) => m.pips[2] = m.pips[2].saturating_add(n),
            Some(Mana::R) => m.pips[3] = m.pips[3].saturating_add(n),
            Some(Mana::G) => m.pips[4] = m.pips[4].saturating_add(n),
            Some(Mana::C) => m.pips[5] = m.pips[5].saturating_add(n),
            Some(Mana::Chosen | Mana::Any) => return Err(shape("alternative cost parts")),
        }
    }
    Ok(m)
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
        CostPart::RevealHand => true,
        _ => false,
    }
}

/// Whether `(k, a)` is a non-tap, non-mana alternative-cost part handled by
/// `ability::cost_part` and [`supported_alt_part`].
fn alt_part_kind(k: &str, a: &Value) -> bool {
    matches!(k, "Sacrifice" | "Discard" | "Life" | "Move")
        || (k == "PlayerAction" && super::ability::is_reveal_hand_action(a))
}

/// An alternative cost (CR 118.3, 118.9, 601.2b, 601.2h): empty (`{0}`),
/// mana, or mana with at most one non-mana leg (tap of untapped permanents,
/// zone sacrifice, non-random discard, fixed life payment, zone move, or
/// revealing your hand).
pub(crate) fn alternative(cost: &Value) -> Result<Casting, Refusal> {
    let parts = cost
        .get("parts")
        .and_then(Value::arr)
        .ok_or_else(|| shape("alternative cost parts"))?;
    let mut out = Vec::with_capacity(parts.len());
    let mut non_mana = 0u8;
    for p in parts {
        match only(p) {
            Some(("Mana", syms)) => out.push(CostPart::Mana(mana_part(syms)?)),
            Some(("ChangeTapState", a)) => {
                non_mana = non_mana.saturating_add(1);
                if non_mana > 1 {
                    return Err(shape("alternative cost parts"));
                }
                out.push(tap_part(a)?);
            }
            Some((k, a)) if alt_part_kind(k, a) => {
                non_mana = non_mana.saturating_add(1);
                if non_mana > 1 {
                    return Err(shape("alternative cost parts"));
                }
                let part = super::ability::cost_part(p)?;
                if !supported_alt_part(&part) {
                    return Err(shape("alternative cost parts"));
                }
                // CR 118.9, 601.2h: wrong compile drops non-mana alternative-cost legs.
                if !crate::toggle::on("alternative-cost-non-mana-dropped") {
                    out.push(part);
                }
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
/// flash for a mana surcharge.
fn flash_for(v: &Value) -> Result<Casting, Refusal> {
    let cost = v
        .get("additional_cost")
        .ok_or_else(|| shape("flash cost"))?;
    match mana_cost(cost, "flash cost")? {
        Some(p) if !p.is_empty() => Ok(Casting::FlashFor(p)),
        _ => Err(shape("flash cost")),
    }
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
        "ReduceCost" => reduce(v),
        "AdditionalCost" => additional(v),
        "AlternativeCost" => alternative(v),
        "Flash" => flash_for(v),
        "If" => Err(shape("conditional cast cost")),
        _ => return None,
    };
    Some(c.map(|c| Ability::Casting(Box::new(c))))
}
