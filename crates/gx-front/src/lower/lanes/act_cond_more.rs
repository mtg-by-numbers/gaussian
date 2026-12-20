//! `gx-front::lower::lanes::act_cond_more`: more activation conditions
//! (CR 602.5b) for [`super::m1_t2`], which asks this lane first.
//!
//! - "Only if you have N or more life": a `Compare` of the controller's
//!   `PlayerNumber` `Life` at least a constant, [`ActCond::LifeAtLeast`]
//!   (CR 119.1).
//! - "Only if N or more differently named lands", "only if there are five
//!   colours among permanents you control": a `CountDistinct` of `Names` or
//!   `Colors` over the activator's permanents, at least a constant (five
//!   colours may be written as exactly five, the most there are, CR 105.2),
//!   [`ActCond::DifferentAmong`] (CR 201.2).
//! - "Only if the number of X you control plus the number of X cards in your
//!   graveyard is N or greater": an `Add` of the two counts, one filter
//!   ("other" read on the battlefield alone: no graveyard card is the
//!   source), [`ActCond::YardAndBoard`] (CR 404.1). "Only if an X card is in
//!   your graveyard or you control an X" (an `AnyOf` of the two counts of at
//!   least one, one filter) is the same count of at least one.
//! - "One or fewer cards in hand": a count of every card in the activator's
//!   hand or graveyard at most (or below) a constant is the [`ActCond::Not`]
//!   of the [`ActCond::CardsIn`] one more (CR 402.1); `Not` of "you control N
//!   or more X" ("you control no creatures") is the `Not` of that count.
//! - "Only during your turn and only if ...": an `AllOf` of conditions that
//!   each lower alone is [`ActCond::AllOf`] of them.
//!
//! Any other shape is `None` here and keeps `m1_t2`'s lowering or refusal.
//!
//! `m1_t2`'s "an opponent ..." forms ([`opponent`]) and its "no more than N
//! times each turn" modifier ([`max_per_turn`]) live here too.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::{filter, number, scope};
use super::m1_t2::{cond, counted, field, flatten};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::ActCond;
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::effect::Counter;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers: none of its own (`m1_t2` calls it).
pub const KINDS: &[&str] = &[];

/// This lane has no hooks.
pub const HOOKS: Hooks = Hooks::NONE;

fn refuse() -> Refusal {
    shape("activation limits")
}

/// A `Not` or an `AllOf` condition `c` (CR 602.5b); `None` for another kind.
pub(super) fn not_all(c: &Value) -> Answer<ActCond> {
    let a = args(c);
    match kind(c)? {
        "Not" => Some(cond(a).and_then(|inner| match inner {
            ActCond::Controls { n: 1.., .. } | ActCond::CardsIn { n: 1.., exact: false, .. } => {
                Ok(ActCond::Not(Box::new(inner)))
            }
            _ => Err(refuse()),
        })),
        "AllOf" => Some((|| {
            let arms = a.arr().filter(|v| v.len() >= 2).ok_or_else(refuse)?;
            let all = arms.iter().map(cond).collect::<Result<Vec<_>, _>>()?;
            if all.iter().any(|c| matches!(c, ActCond::AllOf(_) | ActCond::CouldProduce(_))) {
                return Err(refuse());
            }
            Ok(ActCond::AllOf(all))
        })()),
        _ => None,
    }
}

/// An `AnyOf` of "an X card in your graveyard" and "you control an X", in
/// either order, one filter: [`ActCond::YardAndBoard`] of at least one. `None`
/// for any other `AnyOf` (`m1_t2`'s own reading).
pub(super) fn any_of(a: &Value) -> Answer<ActCond> {
    let [x, y] = a.arr()? else { return None };
    let (x, y) = (cond(x).ok()?, cond(y).ok()?);
    let ((ActCond::YardWhere { n: 1, filter: yard }, ActCond::Controls { n: 1, filter: board })
    | (ActCond::Controls { n: 1, filter: board }, ActCond::YardWhere { n: 1, filter: yard })) = (x, y)
    else {
        return None;
    };
    Some((yard == board).then_some(ActCond::YardAndBoard { n: 1, filter: board }).ok_or_else(refuse))
}

/// The `Compare` shapes above (`left` compared with `v` by `cmp`); `None`
/// for any other left side.
pub(super) fn compare(left: &Value, cmp: Cmp, v: i32) -> Answer<ActCond> {
    match kind(left)? {
        "PlayerNumber" => {
            let a = args(left);
            let mine = field(a, "number").str() == Some("Life")
                && kind(field(a, "player")) == Some("AbilityController");
            Some(match u16::try_from(v) {
                Ok(n @ 1..) if mine && cmp == Cmp::Ge => Ok(ActCond::LifeAtLeast(n)),
                _ => Err(refuse()),
            })
        }
        "CountDistinct" => different(left, cmp, v),
        "Add" => Some(both_zones(args(left), cmp, v)),
        "CountObjects" => fewer_cards(left, cmp, v).or_else(|| exile_owned(left, cmp, v)),
        _ => None,
    }
}

/// Different names or colours among the activator's permanents (CR 201.2,
/// 105.2); `None` for another property (`m1_t2::totals`).
fn different(left: &Value, cmp: Cmp, v: i32) -> Answer<ActCond> {
    let Ok(Num::Expr(e)) = number(left) else { return None };
    let Expr::Distinct(set, prop @ (DistinctProp::Names | DistinctProp::Colours)) = *e else {
        return None;
    };
    let colours = prop == DistinctProp::Colours;
    let ok = cmp == Cmp::Ge || (colours && cmp == Cmp::Eq && v == 5);
    let (ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: f }, true, Ok(n @ 1..)) =
        (set, ok, u8::try_from(v))
    else {
        return Some(Err(refuse()));
    };
    Some(yours(f).map(|filter| ActCond::DifferentAmong { prop, n, filter }))
}

/// The activator's own permanents' filter `f`: it must name them; the rest
/// is what [`counted`] takes, or `Any` when nothing is left.
fn yours(f: Filter) -> Result<Filter, Refusal> {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    if !leaves.contains(&Filter::Controller(Relation::You)) {
        return Err(refuse());
    }
    leaves.retain(|x| !matches!(x, Filter::Controller(Relation::You) | Filter::Permanent | Filter::Any));
    if leaves.is_empty() {
        return Ok(Filter::Any);
    }
    counted(Filter::AllOf(leaves))
}

/// The activator's permanents passing a filter plus their graveyard's cards
/// passing it, at least `v` (CR 404.1).
fn both_zones(a: &Value, cmp: Cmp, v: i32) -> Result<ActCond, Refusal> {
    let [x, y] = a.arr().ok_or_else(refuse)? else { return Err(refuse()) };
    let (board, yard) = match (side(x)?, side(y)?) {
        ((true, b), (false, g)) | ((false, g), (true, b)) => (b, g),
        _ => return Err(refuse()),
    };
    // "Other" names the source, which is on the battlefield: the graveyard's
    // cards pass it whatever they are.
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let stripped = match &board {
        Filter::AllOf(l) if l.contains(&other) => {
            let mut rest: Vec<Filter> = l.iter().filter(|x| **x != other).cloned().collect();
            if rest.len() == 1 { rest.pop() } else { Some(Filter::AllOf(rest)) }
        }
        _ => None,
    };
    let same = board == yard || stripped.as_ref() == Some(&yard);
    match u8::try_from(v) {
        Ok(n @ 1..) if same && cmp == Cmp::Ge => Ok(ActCond::YardAndBoard { n, filter: board }),
        _ => Err(refuse()),
    }
}

/// One side of [`both_zones`]: `(true, f)` for the activator's permanents
/// passing `f`, `(false, f)` for the cards of their graveyard passing it.
fn side(c: &Value) -> Result<(bool, Filter), Refusal> {
    let set = args(c);
    let za = args(set);
    if kind(c) != Some("CountObjects") || kind(set) != Some("Zone") {
        return Err(refuse());
    }
    let you = Some(PlayerSet::One(PlayerRef::You));
    let f = filter(field(za, "filter"))?;
    match (kind(za), scope(field(za, "scope"))?) {
        (Some("Permanent"), (Zone::Battlefield, None)) => Ok((true, yours(f)?)),
        (Some("Card"), (Zone::Graveyard, p)) if p == you => Ok((false, counted(f)?)),
        _ => Err(refuse()),
    }
}

/// "N or fewer (fewer than N) cards in your hand or graveyard" (CR 402.1,
/// 404.1): every card of the activator's own zone; `None` for any other
/// count or comparison (`m1_t2::cards_in`).
fn fewer_cards(left: &Value, cmp: Cmp, v: i32) -> Answer<ActCond> {
    let n = match cmp {
        Cmp::Le => v.checked_add(1)?,
        Cmp::Lt => v,
        _ => return None,
    };
    let za = args(args(left));
    if kind(args(left)) != Some("Zone") || kind(za) != Some("Card") || kind(field(za, "filter")) != Some("Any") {
        return None;
    }
    let you = Some(PlayerSet::One(PlayerRef::You));
    Some(match (scope(field(za, "scope")), u8::try_from(n)) {
        (Ok((zone @ (Zone::Hand | Zone::Graveyard), p)), Ok(n @ 1..)) if p == you => Ok(ActCond::Not(
            Box::new(ActCond::CardsIn { zone, n, exact: false }),
        )),
        _ => Err(refuse()),
    })
}

/// "Activate only if an opponent ..." (CR 602.5b, 102.2): an `ExistsPlayer`
/// over the activator's opponents (or every other player, all opponents in
/// free-for-all, CR 102.3), lowered as a trigger's condition is
/// ([`super::m1_l17::condition`]), in the forms the opponent leg reads for
/// each opponent: N or more poison counters (CR 122.1f), a this-turn tally
/// against a constant (CR 500.4), their turn (CR 102.1), and N or more cards
/// in their graveyard (CR 404.1) or permanents they control passing a filter
/// the count leg tests (CR 109.5). Any other form refuses.
pub(super) fn opponent(c: &Value) -> Result<ActCond, Refusal> {
    let refuse = || shape("activation limits");
    let n = |v: &Num| matches!(v, Num::Fixed(1..=255));
    match super::m1_l17::condition(c).ok_or_else(refuse)?? {
        c @ Cond::OpponentCounters(Counter::Poison, Cmp::Ge, _) if counter_n(&c) => {
            Ok(ActCond::Opponent(c))
        }
        c @ Cond::OpponentHistory(_, _, Num::Fixed(0..=255)) => Ok(ActCond::Opponent(c)),
        Cond::Not(x) if *x == Cond::ActivePlayerIs(PlayerRef::You) => {
            Ok(ActCond::Opponent(Cond::Not(x)))
        }
        Cond::OpponentHasMore(Measure::Count(f)) => opponent_more(f)
            .map(|f| ActCond::Opponent(Cond::OpponentHasMore(Measure::Count(f))))
            .ok_or_else(refuse),
        Cond::OpponentCount(f, Cmp::Ge, v) if n(&v) => opponent_set(f)
            .map(|f| ActCond::Opponent(Cond::OpponentCount(f, Cmp::Ge, v)))
            .ok_or_else(refuse),
        _ => Err(refuse()),
    }
}

/// The count of an opponent's poison counters is 1 to 255.
fn counter_n(c: &Cond) -> bool {
    matches!(c, Cond::OpponentCounters(_, _, Num::Fixed(1..=255)))
}

/// An opponent count's filter (`Cond::OpponentCount`, read for the opponent
/// as "you") in the one form the opponent leg compiles: every card of their
/// graveyard, `AllOf[Zone(Graveyard), Owner(You)]`, or their permanents
/// passing a filter [`counted`] accepts, `AllOf[Zone(Battlefield),
/// Controller(You), f]`. `None` for any other set.
fn opponent_set(f: Filter) -> Option<Filter> {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let has = |want: &Filter, l: &[Filter]| l.iter().any(|x| x == want);
    let (owner, ctl) = (Filter::Owner(Relation::You), Filter::Controller(Relation::You));
    let (yard, field) = (Filter::Zone(Zone::Graveyard), Filter::Zone(Zone::Battlefield));
    if has(&yard, &leaves) && has(&owner, &leaves) && !has(&ctl, &leaves) {
        leaves.retain(|x| ![&yard, &owner, &Filter::Any, &Filter::Card].contains(&x));
        return leaves.is_empty().then(|| Filter::AllOf(vec![yard, owner]));
    }
    if !has(&field, &leaves) || !has(&ctl, &leaves) || has(&owner, &leaves) {
        return None;
    }
    leaves.retain(|x| ![&field, &ctl, &Filter::Any].contains(&x));
    let rest = counted(Filter::AllOf(leaves)).ok()?;
    Some(Filter::AllOf(vec![field, ctl, rest]))
}

/// The limit of a modifiers list that is exactly one `ActivationRule` of
/// `MaxPerTurn`, "activate no more than N times each turn" (CR 602.5b): over
/// a constant 1 to 8 (the engine's `MAX_PER_TURN_N`), [`ActCond::MaxPerTurn`];
/// over a count of the activator's permanents ("no more times than the number
/// of X you control"), [`ActCond::MaxPerTurnCount`]; else a refusal. `None`
/// when the list holds no such rule.
pub(super) fn max_per_turn(mods: &Value) -> Result<Option<ActCond>, Refusal> {
    let Some([m]) = mods.arr() else {
        return Ok(None);
    };
    let Some(e) = args(m).get("MaxPerTurn").filter(|_| kind(m) == Some("ActivationRule")) else {
        return Ok(None);
    };
    let n = (kind(e) == Some("Constant"))
        .then(|| args(e).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| (1..=8).contains(&n));
    if kind(e) == Some("CountObjects") {
        let f = super::m1_t2::counted_amount(e).map_err(|_| refuse())?;
        return Ok(Some(ActCond::MaxPerTurnCount(f)));
    }
    n.map(|n| Some(ActCond::MaxPerTurn(n))).ok_or_else(refuse)
}

/// "Only if you own a card in exile" (CR 406.1, 108.3): a count of the cards
/// in exile matching only "the activator owns it", at least a constant;
/// `None` for any other count.
fn exile_owned(left: &Value, cmp: Cmp, v: i32) -> Answer<ActCond> {
    let m = args(left);
    let objects = field(args(m), "objects");
    let za = args(objects);
    if kind(m) != Some("Matching") || kind(objects) != Some("Zone") || kind(za) != Some("Card") {
        return None;
    }
    if !matches!(scope(field(za, "scope")), Ok((Zone::Exile, None))) {
        return None;
    }
    let any = matches!(filter(field(za, "filter")), Ok(Filter::Any));
    let mine = matches!(filter(field(args(m), "filter")), Ok(Filter::Owner(Relation::You)));
    Some(match u8::try_from(v) {
        Ok(n @ 1..) if any && mine && cmp == Cmp::Ge => Ok(ActCond::ExileOwned(n)),
        _ => Err(refuse()),
    })
}

/// The test of the permanent the source is attached to, `f` (CR 301.5,
/// 303.4): "untapped" alone is [`ActCond::HostUntapped`]; other leaves a count
/// tests ([`counted`]) are [`ActCond::HostMatches`], with "untapped" kept as
/// `HostUntapped` beside it ([`ActCond::AllOf`]). A controller or owner leaf
/// refuses: the host is tested whoever controls it.
pub(super) fn host(f: Filter) -> Result<ActCond, Refusal> {
    let untapped = Filter::Not(Box::new(Filter::Tapped));
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let all = leaves.len();
    leaves.retain(|x| *x != untapped);
    let tested = leaves.len() < all;
    if leaves.iter().any(|x| matches!(x, Filter::Controller(_) | Filter::Owner(_))) {
        return Err(refuse());
    }
    let m = match leaves.len() {
        0 if tested => return Ok(ActCond::HostUntapped),
        0 => return Err(refuse()),
        _ => ActCond::HostMatches(counted(Filter::AllOf(leaves))?),
    };
    Ok(if tested { ActCond::AllOf(vec![ActCond::HostUntapped, m]) } else { m })
}

/// The filter of "an opponent controls more X than you" (`Measure::Count`,
/// CR 109.5): the permanents a count leg tests, `AllOf[Zone(Battlefield),
/// Controller(You), f]` with "you" read for each side in turn. `None` for any
/// other set.
fn opponent_more(f: Filter) -> Option<Filter> {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let (field, ctl) = (Filter::Zone(Zone::Battlefield), Filter::Controller(Relation::You));
    if !leaves.contains(&field) || !leaves.contains(&ctl) {
        return None;
    }
    leaves.retain(|x| ![&field, &ctl, &Filter::Permanent, &Filter::Any].contains(&x));
    let other = |x: &Filter| matches!(x, Filter::Controller(_) | Filter::Owner(_) | Filter::Zone(_));
    if leaves.is_empty() || leaves.iter().any(other) {
        return None;
    }
    counted(Filter::AllOf(leaves)).ok()
}
