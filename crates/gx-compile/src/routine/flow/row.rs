//! `gx-compile::routine::flow::row`: the trigger row's intervening-"if" test (CR 603.4, 603.2):
//! the folded condition ([`Fold`]) and [`cond`], the row `Cond` of a triggered ability's body.

use super::super::set_filter;
use super::cmps::{code, early, negate, refuse, swap};
use super::count::{count_set, versus, versus_counters};
use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine::Text;
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::{CausedBy, Cond as C};
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{Cond, On, cond, seat};

pub(in crate::routine) mod alt;
pub(in crate::routine) mod cast;
pub(crate) mod compound;
pub(in crate::routine) mod echo;
pub(in crate::routine) mod renowned;
pub(crate) mod standing;
mod tribute;

/// A condition the trigger row tests when the event occurs, folded to one
/// count or one source test.
pub(super) enum Fold {
    /// Battlefield objects of the set, compared with a number.
    Count(ObjSet, Cmp, i32),
    /// The source passes the filter.
    Source(Filter),
    /// The object the source is attached to now passes the filter.
    Attached(Filter),
    /// The source's spell was kicked at least once (CR 702.33d), or, when
    /// the mask is not 0, with a kicker cost whose kick bit is in it (CR
    /// 702.33f).
    Kicked(i16),
    /// The same test negated: "if it wasn't kicked" (CR 603.4).
    NotKicked(i16),
    /// The source's spell (or the permanent it became) had its gift promised
    /// (CR 702.174k).
    Gift,
    /// A life total compared with a number, by row kind: the controller's
    /// ([`cond::LIFE`]), the event's seat's ([`cond::EVENT_LIFE`]) or the
    /// lowest among the players in the game ([`cond::LOWEST_LIFE`]; CR 119.1,
    /// 800.4a).
    Life(u8, Cmp, i32),
    /// The count of one set compared with the count of another (CR 603.4):
    /// the event player's against the controller's of the same kind.
    CountVs(ObjSet, Cmp, ObjSet),
    /// The count of a set compared with the counters of one kind on the
    /// source (CR 603.4, 122.1).
    CountVsCounters(ObjSet, Cmp, Counter),
    /// The number of the controller's opponents still in the game, compared
    /// with a number (CR 102.2, 102.3).
    Opponents(Cmp, i32),
    /// The time [`cond::STEP`]'s value names: a step's id, or a timing window
    /// (CR 500.1, 102.1, 603.4).
    Step(i16),
    /// Some opponent has more of the measure than the controller (CR 603.4),
    /// or the controller controls the object with the greatest property
    /// among the filter's objects, ties included (CR 202.3).
    Versus(C),
    /// The event's subject had a counter as it last existed (CR 603.10a).
    HadCounters,
    /// The source's renowned designation is set (`true`) or not (CR 702.112b).
    Renowned(bool),
    /// The tapped permanent is being declared as an attacker (`true`) or isn't (CR 508.1f).
    Declared(bool),
    /// Mana spent to cast the source (`false`) or the event's subject (`true`),
    /// query byte `arg`, compared with a number (CR 601.2h, 207.2c, 603.4).
    ManaSpent(bool, u8, Cmp, i32),
    /// The same of the mana whose source passes the filter (CR 106.3).
    ManaFrom(bool, Filter, Cmp, i32),
    /// Mana spent to cast the event's subject compared with the number that a flag of
    /// `gx_prog::filter::mana_spent` names: the source's power or toughness (increment, CR
    /// 702.191a), or the spell's own mana value (CR 202.3e, 603.4).
    ManaVs(u16, Cmp),
    /// Seat `0` (controller), `1` (event seat) or `2` (active) has max speed
    /// (`speed >= 4`, CR 702.179e, 603.4); negated when the bool is set.
    MaxSpeed(u8, bool),
    /// The X the source's spell was cast with, compared with a number
    /// (CR 107.3m, 603.4).
    CastX(Cmp, i32),
    /// What a `cond` kind asks of a set, compared with a number (CR 603.4): its total power or
    /// toughness, the different values of a property, the largest group with one in common.
    Over(u8, ObjSet, Cmp, i32),
}

/// Whether `k` folds straight to `Fold::Versus(k.clone())`.
fn is_versus_cond(k: &C) -> bool {
    matches!(
        k,
        C::ActivePlayerIs(_)
            | C::OpponentHistory(..)
            | C::OpponentCount(..)
            | C::DefenderCount(..)
            | C::EchoDue
            | C::AltCostPaid(_)
            | C::SourceCast(_)
            | C::SourceCastByYou(_)
            | C::TributeNotPaid
    )
}

/// The resolution re-test of a source-state condition: echo due (CR 702.30a),
/// the alternative cost paid (702.74a) or renowned (702.112b); 1 when it holds.
pub(in crate::routine) fn source_test(k: &C, t: &mut Text<'_>) -> Result<String, Refusal> {
    match k {
        C::EchoDue => echo::test(t),
        C::AltCostPaid(k) => alt::test(*k, t),
        C::SourceCast(z) => cast::test(*z, false, t),
        C::SourceCastByYou(z) => cast::test(*z, true, t),
        _ => renowned::test(t),
    }
}

/// The trigger row's test of a source-state condition: echo due (CR 702.30a),
/// the cast-from zone (601.2a), the alternative cost paid (702.74a) or the tribute not paid (702.104b);
/// `None` for any other condition.
fn source_row(k: &C) -> Option<Cond> {
    Some(match k {
        C::EchoDue => echo::row(),
        C::SourceCast(z) => cast::row(*z, false, false),
        C::SourceCastByYou(z) => cast::row(*z, true, false),
        C::Not(x) if let C::SourceCast(z) = &**x => cast::row(*z, false, true),
        C::Not(x) if let C::SourceCastByYou(z) = &**x => cast::row(*z, true, true),
        C::AltCostPaid(k) => alt::row(*k),
        C::TributeNotPaid => tribute::row(),
        _ => return None,
    })
}

/// Whether an event of `on` has an amount that its row can test (`cond::EVENT_DAMAGE`; CR 603.2): damage, the card an
/// explore showed, the result of a die (CR 706.2), or the loyalty counters an activation removed (CR 606.4).
fn tells(on: On) -> bool {
    use gx_prog::enter::acts::ROLLED_TO_VISIT;
    matches!(
        on,
        On::Damage
            | On::Explores
            | On::RollsDie
            | On::Acts(ROLLED_TO_VISIT)
            | On::Activated(gx_prog::spell::ability_sort::LOYALTY)
    )
}

/// A number the trigger row can read when its event occurs, compared with a
/// fixed number `n` by `op` (CR 603.4): a life total or a total power.
pub(super) fn measure(v: &Value, op: Cmp, n: i32) -> Option<Fold> {
    if matches!(v, Value::X) {
        return Some(Fold::CastX(op, n));
    }
    let Value::Expr(e) = v else {
        return None;
    };
    Some(match &**e {
        Expr::Life(PlayerRef::You) => Fold::Life(cond::LIFE, op, n),
        Expr::Life(PlayerRef::EventSubject) => Fold::Life(cond::EVENT_LIFE, op, n),
        Expr::LowestLife => Fold::Life(cond::LOWEST_LIFE, op, n),
        // CR 603.2, 120.3: the event's damage, only in the condition of a damage event, or what an explore showed.
        Expr::EventAmount => Fold::Life(cond::EVENT_DAMAGE, op, n),
        // CR 603.4, 601.2i: the most one player cast last turn, read when the event occurs.
        Expr::SpellsLastTurnMax => Fold::Life(cond::SPELLS_LAST_TURN_MAX, op, n),
        Expr::Sum(Prop::Power, s) => Fold::Over(cond::SUM_POWER_AT_LEAST, s.clone(), op, n),
        Expr::Sum(Prop::Toughness, s) => Fold::Over(cond::SUM_TOUGHNESS, s.clone(), op, n),
        Expr::Distinct(s, p) => Fold::Over(distinct_kind(*p)?, s.clone(), op, n),
        // CR 603.4, 201.2, 205.3m: the largest group with one value in common.
        Expr::LargestGroup(s, DistinctProp::Names) => Fold::Over(cond::ONE_NAME, s.clone(), op, n),
        Expr::LargestGroup(s, DistinctProp::CreatureTypes) => {
            Fold::Over(cond::ONE_CREATURE_TYPE, s.clone(), op, n)
        }
        // CR 603.4, 608.2h: the source's own power (or toughness or mana
        // value), as it is or as it last existed: the source passes a test of
        // that property.
        Expr::Of(p, ObjRef::Source) => Fold::Source(Filter::Compare(*p, op, Value::Fixed(n))),
        Expr::Players(PlayerSet::Opponents(PlayerRef::You)) => Fold::Opponents(op, n),
        // CR 603.4, 500.4: a this-turn tally, the history lane's row.
        Expr::TurnHistory(..)
        | Expr::Watched { .. }
        | Expr::WatchedBy { .. }
        | Expr::DealtBy { .. }
        | Expr::DealtTo {
            to: ObjRef::Source,
            by: None,
            ..
        }
        | Expr::Earlier(..)
        | Expr::AtTurnStart(_, PlayerRef::You) => {
            Fold::Versus(C::Compare(v.clone(), op, Value::Fixed(n)))
        }
        // CR 601.2h, 207.2c, 603.4: mana spent to cast the source or the event's subject.
        Expr::ManaSpent(o @ (ObjRef::Source | ObjRef::EventSubject), mask) => {
            Fold::ManaSpent(*o == ObjRef::EventSubject, *mask, op, n)
        }
        Expr::ManaSpentFrom(o @ (ObjRef::Source | ObjRef::EventSubject), f) => {
            Fold::ManaFrom(*o == ObjRef::EventSubject, (**f).clone(), op, n)
        }
        Expr::ManaSpentColours(o @ (ObjRef::Source | ObjRef::EventSubject)) => Fold::ManaSpent(
            *o == ObjRef::EventSubject,
            gx_prog::filter::mana_spent::COLOURS,
            op,
            n,
        ),
        Expr::ManaSpentMaxColour(o @ (ObjRef::Source | ObjRef::EventSubject)) => Fold::ManaSpent(
            *o == ObjRef::EventSubject,
            gx_prog::filter::mana_spent::MAX_COLOUR,
            op,
            n,
        ),
        _ => return None,
    })
}

/// Two computed numbers compared (CR 603.4): the controller's life with the life they started
/// with (CR 103.4, 119.1), else [`mana_vs`].
fn two_numbers(a: &Expr, op: Cmp, b: &Expr, k: &C) -> Result<Fold, Refusal> {
    match over_start(b) {
        Some(n) if *a == Expr::Life(PlayerRef::You) => Ok(Fold::Life(cond::LIFE_OVER_START, op, n)),
        None if (a, b)
            == (
                &Expr::EventAmount,
                &Expr::Sum(Prop::Toughness, ObjSet::EventGroup),
            ) =>
        {
            Ok(Fold::Life(cond::DAMAGE_VS_TOUGHNESS, op, 0))
        }
        _ => mana_vs(a, op, b, k),
    }
}

/// The `k` of the controller's starting life total and `k` more.
fn over_start(e: &Expr) -> Option<i32> {
    match e {
        Expr::StartingLife(PlayerRef::You) => Some(0),
        Expr::Add(Value::Expr(a), Value::Fixed(k)) => over_start(a).map(|n| n + k),
        _ => None,
    }
}

/// The row kind that counts the different values of `p` (CR 208.1, 205.2a, 201.2).
fn distinct_kind(p: DistinctProp) -> Option<u8> {
    Some(match p {
        DistinctProp::Powers => cond::DISTINCT_POWERS,
        DistinctProp::CardTypes => cond::DISTINCT_TYPES,
        DistinctProp::Names => cond::DISTINCT_NAMES,
        DistinctProp::ManaValues => cond::DISTINCT_MANA_VALUES,
        DistinctProp::Colours => cond::DISTINCT_COLOURS,
        DistinctProp::BasicLandTypes
        | DistinctProp::CreatureTypes
        | DistinctProp::ColourPairs
        | DistinctProp::CounterKinds
        | DistinctProp::PlaneswalkerTypes
        | DistinctProp::DoorNames
        | DistinctProp::PermanentTypes
        | DistinctProp::CardTypeSets => {
            return None;
        }
    })
}

/// The count of `s` against the source's counters of one kind, `e` the
/// counters' expression: [`Fold::CountVsCounters`] (CR 603.4, 122.1), else `k`
/// refuses.
fn counters_vs(s: &ObjSet, op: Cmp, e: &Expr, k: &C) -> Result<Fold, Refusal> {
    match e {
        Expr::CountersOn(Some(c), ObjRef::Source) => Ok(Fold::CountVsCounters(s.clone(), op, *c)),
        _ => refuse(k),
    }
}

/// Encodes `Cond::MaxSpeed(p)`'s seat selector for `cond::MAX_SPEED` (CR 702.179e).
fn max_speed_seat(p: &PlayerRef) -> Result<u8, Refusal> {
    match p {
        PlayerRef::You => Ok(0),
        PlayerRef::EventSubject => Ok(1),
        PlayerRef::ActivePlayer => Ok(2),
        _ => Err("engine:intervening if MaxSpeed other".into()),
    }
}

/// Negates a folded condition for `C::Not(x)`.
fn fold_not(x: &C, k: &C) -> Result<Fold, Refusal> {
    // CR 601.2a: "if you didn't cast it from your hand" holds of what was never cast, too.
    if matches!(
        x,
        C::ActivePlayerIs(_) | C::SourceCast(_) | C::SourceCastByYou(_)
    ) {
        return Ok(Fold::Versus(k.clone()));
    }
    Ok(match fold(x).or_else(|_| refuse(k))? {
        Fold::Renowned(on) => Fold::Renowned(!on),
        Fold::Declared(on) => Fold::Declared(!on),
        Fold::MaxSpeed(s, neg) => Fold::MaxSpeed(s, !neg),
        Fold::ManaSpent(ev, arg, op, n) => Fold::ManaSpent(ev, arg, negate(op), n),
        Fold::ManaFrom(ev, f, op, n) => Fold::ManaFrom(ev, f, negate(op), n),
        Fold::CastX(op, n) => Fold::CastX(negate(op), n),
        Fold::ManaVs(with, op) => Fold::ManaVs(with, negate(op)),
        Fold::Count(s, op, n) => Fold::Count(s, negate(op), n),
        Fold::CountVs(a, op, b) => Fold::CountVs(a, negate(op), b),
        Fold::CountVsCounters(s, op, c) => Fold::CountVsCounters(s, negate(op), c),
        Fold::Opponents(op, n) => Fold::Opponents(negate(op), n),
        Fold::Source(f) => Fold::Source(Filter::Not(Box::new(f))),
        Fold::Attached(f) => Fold::Attached(Filter::Not(Box::new(f))),
        // "No opponent has" is no negated number: some opponent may still pass it.
        Fold::Life(cond::OPP_POISON, ..) => return refuse(k),
        Fold::Life(e, op, n) => Fold::Life(e, negate(op), n),
        Fold::Over(k, s, op, n) => Fold::Over(k, s, negate(op), n),
        // CR 603.4: "if you haven't cast a spell this turn", a this-turn tally's test negated.
        Fold::Versus(C::Compare(v, op, n)) => Fold::Versus(C::Compare(v, negate(op), n)),
        Fold::Kicked(m) => Fold::NotKicked(m),
        Fold::NotKicked(_) | Fold::Step(_) | Fold::Gift | Fold::Versus(_) | Fold::HadCounters => {
            return refuse(k);
        }
    })
}

/// `k` folded into one row test: a count of objects or of the controller's
/// opponents compared with a fixed number (either side), a source test, and
/// `Not`, `All`, `Any` of source tests or `Not` of a count; anything else
/// refuses by its kind.
pub(super) fn fold(k: &C) -> Result<Fold, Refusal> {
    Ok(match k {
        C::Compare(Value::Count(s), op, Value::Fixed(n)) => Fold::Count((**s).clone(), *op, *n),
        C::Compare(Value::Fixed(n), op, Value::Count(s)) => {
            Fold::Count((**s).clone(), swap(*op), *n)
        }
        C::Compare(Value::Count(a), op, Value::Count(b)) => {
            Fold::CountVs((**a).clone(), *op, (**b).clone())
        }
        C::Compare(Value::Expr(a), op, Value::Expr(b)) => two_numbers(a, *op, b, k)?,
        C::Compare(Value::Count(s), op, Value::Expr(e)) => counters_vs(s, *op, e, k)?,
        C::Compare(Value::Expr(e), op, Value::Count(s)) => counters_vs(s, swap(*op), e, k)?,
        C::Compare(v, op, Value::Fixed(n)) if !matches!(v, Value::Fixed(_)) => {
            return measure(v, *op, *n).map_or_else(|| refuse(k), Ok);
        }
        C::Compare(Value::Fixed(n), op, v) => {
            return measure(v, swap(*op), *n).map_or_else(|| refuse(k), Ok);
        }
        C::Is(ObjRef::Source, f) => Fold::Source(f.clone()),
        C::Is(ObjRef::AttachedToSource, f) => Fold::Attached(f.clone()),
        // CR 603.4, 303.4: the row is tested when the event occurs, with the
        // source on the battlefield, where its host now is the one it has.
        C::Is(ObjRef::AttachedToSourceLki, f) => Fold::Attached(f.clone()),
        C::Kicked => Fold::Kicked(0),
        // CR 702.33f: the trigger tests the one kicker's kick bit.
        C::KickedWith(n @ 0..=1) => {
            Fold::Kicked(gx_prog::casting::kick::bit(usize::from(*n)) as i16)
        }
        C::GiftPromised => Fold::Gift,
        C::OpponentHasMore(_) | C::HighestAmong(..) | C::DefenderHasMostLife => {
            Fold::Versus(k.clone())
        }
        // CR 122.1f, 603.4: an opponent's poison counters, tested with [`cond::OPP_POISON`].
        C::OpponentCounters(Counter::Poison, op, Value::Fixed(n)) => {
            Fold::Life(cond::OPP_POISON, *op, *n)
        }
        C::SubjectHadCounters => Fold::HadCounters,
        k if is_versus_cond(k) => Fold::Versus(k.clone()),
        // CR 702.112a, 702.112b: the source's renowned designation.
        C::Renowned => Fold::Renowned(true),
        C::DeclaredAttacker => Fold::Declared(true),
        // CR 702.178a, 702.179e: seat has max speed (`speed >= 4`).
        C::MaxSpeed(p) => Fold::MaxSpeed(max_speed_seat(p)?, false),
        C::Not(x) => return fold_not(x, k),
        C::All(v) | C::Any(v) => {
            if let [one] = v.as_slice() {
                return match fold(one) {
                    Ok(
                        Fold::Kicked(_)
                        | Fold::NotKicked(_)
                        | Fold::Gift
                        | Fold::Life(..)
                        | Fold::Over(..)
                        | Fold::CountVs(..)
                        | Fold::CountVsCounters(..)
                        | Fold::Opponents(..)
                        | Fold::Step(_)
                        | Fold::Versus(_)
                        | Fold::HadCounters
                        | Fold::Renowned(_)
                        | Fold::Declared(_)
                        | Fold::ManaSpent(..)
                        | Fold::ManaFrom(..)
                        | Fold::ManaVs(..)
                        | Fold::CastX(..)
                        | Fold::MaxSpeed(..),
                    )
                    | Err(_) => refuse(k),
                    ok => ok,
                };
            }
            let mut fs = Vec::with_capacity(v.len());
            let mut attached = None;
            for x in v {
                match fold(x) {
                    Ok(Fold::Source(f)) if attached != Some(true) => {
                        attached = Some(false);
                        fs.push(f);
                    }
                    Ok(Fold::Attached(f)) if attached != Some(false) => {
                        attached = Some(true);
                        fs.push(f);
                    }
                    _ => return refuse(k),
                }
            }
            let combined = if matches!(k, C::All(_)) {
                Filter::AllOf(fs)
            } else {
                Filter::AnyOf(fs)
            };
            if attached == Some(true) {
                Fold::Attached(combined)
            } else {
                Fold::Source(combined)
            }
        }
        C::During(p, who) => Fold::Step(crate::casting::during_row(*p, *who)),
        C::OnEvent(x) => return fold_event(x),
        _ => return refuse(k),
    })
}

/// [`fold`] of a condition read when the event occurs alone. CR 603.4: "enters
/// during the declare attackers step" is a fact of the event; only this wrapper
/// folds a step, never a bare test.
fn fold_event(x: &C) -> Result<Fold, Refusal> {
    match x {
        C::DuringStep(s) => Ok(Fold::Step(crate::layout::parts::step_id(*s).into())),
        x => fold(x),
    }
}

/// The trigger-time test of a triggered ability's body `b` (its leading
/// `Effect::Intervening`, CR 603.4, or a trigger event's condition,
/// 603.2), for `routine::trigger_cond`: [`Cond::NONE`] for a body with
/// none.
pub(in crate::routine) fn cond(b: &Body, on: Option<On>, st: &Subtypes) -> Result<Cond, Refusal> {
    let Some(Effect::Intervening(k)) = b.effects.first() else {
        return Ok(Cond::NONE);
    };
    if crate::toggle::on("intervening-on-resolve-only") || source_in_its_zones(k) {
        return Ok(Cond::NONE);
    }
    if let Some(row) = early(k, on, st)? {
        return Ok(row);
    }
    match fold(k) {
        Ok(f) => fold_row(f, on, st),
        Err(r) => compound::pair(k, on, st, r).map(|(c, _)| c),
    }
}

/// Compiles one IR condition `k` to a row [`Cond`] with no event (`on: None`),
/// for a static replacement gate (`crate::replace::turn::when_cond`; CR 614.1, 615.1, 611.3a).
pub(crate) fn cond_of_ir(k: &C, st: &Subtypes) -> Result<Cond, Refusal> {
    if let Some(row) = early(k, None, st)? {
        return Ok(row);
    }
    match fold(k)? {
        // `gx-core::trigger::cond::view::holds_view_for` evaluates `cond::SOURCE`
        // with `counters = true` and `mark` filled (`fills::STATE`; CR 614.1, 615.1).
        Fold::Source(f) => Ok(Cond {
            kind: cond::SOURCE,
            filter: filter::compile_with(&f, Site::Other, st, filter::fills::STATE)?,
            ..Cond::default()
        }),
        other => fold_row(other, None, st),
    }
}

/// The rows that ask about the defending player of the source, or of what it is attached to (CR 506.2, 508.5): that
/// the damage of the event was dealt to that player, and how many counters of a kind the player has (CR 122.1).
pub(super) fn defended(k: &C, on: Option<On>) -> Result<Option<Cond>, Refusal> {
    let (kind, cmp, value) = match (k, on) {
        (C::OnEvent(x), Some(On::Damage)) => match &**x {
            C::Is(o, Filter::AttackingPlayerOrWalker(Relation::EventSubject)) => {
                let host = match o {
                    ObjRef::Source => 0,
                    ObjRef::AttachedToSource => 1,
                    _ => return refuse(k),
                };
                (cond::DAMAGED_DEFENDER, 0, host)
            }
            _ => return Ok(None),
        },
        (C::Compare(Value::Expr(e), op, Value::Fixed(n)), Some(_)) => match &**e {
            Expr::PlayerCounters(
                counter,
                PlayerSet::One(PlayerRef::DefendingPlayerOf(ObjRef::Source)),
            ) => {
                let n = u8::try_from(*n).map_err(|_| "compile:intervening if count")?;
                let counter = super::super::counter::seat_of(*counter)?;
                (
                    cond::DEFENDER_COUNTERS,
                    code(*op),
                    i16::from_le_bytes([n, counter]),
                )
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some(Cond {
        kind,
        cmp,
        value,
        ..Cond::NONE
    }))
}

/// Whether `k` is exactly the source in the battlefield or the command zone:
/// the "if" of a trigger that works in both (CR 113.6b, 903.6). The trigger
/// index lists the source only from those zones, so the row has nothing to
/// test when the event occurs; the routine tests it again on resolution (CR
/// 603.4), when the source has left (a new object, CR 400.7) it fails.
fn source_in_its_zones(k: &C) -> bool {
    match k {
        // The command zone alone (CR 113.6b, 903.6).
        C::Is(ObjRef::Source, Filter::Zone(Zone::Command)) => true,
        C::Is(ObjRef::Source, Filter::AnyOf(zones)) => matches!(
            zones.as_slice(),
            [Filter::Zone(Zone::Battlefield), Filter::Zone(Zone::Command)]
                | [Filter::Zone(Zone::Command), Filter::Zone(Zone::Battlefield)]
        ),
        _ => false,
    }
}

/// The row of an event that a spell or ability causes (CR 603.2, 608.2), one that `f` describes, tested as it
/// occurs and not again: the cause is no longer what resolves by then.
pub(crate) fn caused(
    by: CausedBy,
    f: Option<&Filter>,
    on: Option<On>,
    st: &Subtypes,
) -> Result<Cond, Refusal> {
    // CR 603.2: "its controller" is the player the event names, when it names one.
    if by == CausedBy::EventPlayer && on != Some(On::Shuffles) {
        return Err("engine:its controller of an event of no player".into());
    }
    let mut value = match by {
        CausedBy::Anyone => i16::from(seat::ANY),
        CausedBy::You => i16::from(seat::YOU),
        CausedBy::Opponent => i16::from(seat::OPPONENT),
        CausedBy::EventPlayer => cond::CAUSED_BY,
        CausedBy::AnythingButPlay => cond::CAUSED_UNPLAYED,
    };
    // Test-only wrong compile: whatever the cause is.
    let f = f.filter(|_| !crate::toggle::on("caused-by-any-spell"));
    if f.is_some() {
        value |= cond::CAUSED_IS;
    }
    Ok(Cond {
        kind: cond::CAUSED,
        filter: f.map_or(Ok(gx_prog::filter::Filter::ANY), |f| {
            filter::compile(f, Site::Other, st)
        })?,
        value,
        ..Cond::NONE
    })
}

/// Whether the condition `k` reads a count that a watch of its own keeps.
pub(super) fn watches(k: &C) -> bool {
    compound::watched(k).is_some()
}

/// The two members of the compound intervening "if" of body `b` (CR 603.4)
/// for its trigger row, [`Cond::NONE`] twice for any other body.
pub(in crate::routine) fn members(
    b: &Body,
    on: Option<On>,
    st: &Subtypes,
) -> Result<[Cond; 2], Refusal> {
    let Some(Effect::Intervening(k)) = b.effects.first() else {
        return Ok([Cond::NONE; 2]);
    };
    if standing::row(k, st)?.is_some() {
        return Ok([Cond::NONE; 2]);
    }
    match fold(k) {
        Ok(_) => Ok([Cond::NONE; 2]),
        Err(r) => compound::pair(k, on, st, r).map(|(_, m)| m),
    }
}

/// What a count's evaluator fills: a trigger's (`on` is some) fills
/// [`filter::fills::COND`], an entry condition's [`filter::fills::ENTRY_COND`] (CR 603.4, 614.12).
fn cond_fills(on: Option<On>) -> u16 {
    if on.is_none() {
        return filter::fills::ENTRY_COND;
    }
    // CR 603.2: the player the event names, when it names one.
    if super::count::names_player(on) {
        filter::fills::COND | gx_prog::filter::needs::EVENT_PLAYER
    } else {
        filter::fills::COND
    }
}

/// Replaces every `Filter::Named` with `Filter::Any` (wrong compile for the
/// scenario mutant: an intervening-if count drops the meld partner's name).
fn drop_named(f: &Filter) -> Filter {
    match f {
        Filter::Named(_) => Filter::Any,
        Filter::AllOf(v) => Filter::AllOf(v.iter().map(drop_named).collect()),
        Filter::AnyOf(v) => Filter::AnyOf(v.iter().map(drop_named).collect()),
        Filter::Not(x) => Filter::Not(Box::new(drop_named(x))),
        other => other.clone(),
    }
}

/// The compiled filter of a count row. CR 603.4: the trigger path reads the
/// source's own characteristic and no other computed value (`trigger::operand`).
fn count_filter(
    f: &Filter,
    on: Option<On>,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    let g = if super::super::linked::partner::is_meld_partner_filter(f) {
        if crate::toggle::on("meld-cond-ignores-partner") {
            filter::compile_with(&drop_named(f), Site::Other, st, cond_fills(on))?
        } else {
            filter::compile_partner_with(f, Site::Other, st, cond_fills(on))?
        }
    } else {
        filter::compile_with(f, Site::Other, st, cond_fills(on))?
    };
    let own = |o: &gx_prog::filter::Operand| o.kind == gx_prog::filter::operand::kind::PROP_OF;
    if g.ops.iter().take(usize::from(g.ops_n)).all(own) {
        Ok(g)
    } else {
        Err("engine:filter number".into())
    }
}

/// The row `Cond` of the folded condition `f`.
/// The filter of an "attached to" row: the host's test, filled for an intervening
/// "if" when `trigger`. Wrong, on purpose, for the scenario mutant: no test.
fn attached_filter(
    f: &gx_ir::filter::Filter,
    st: &Subtypes,
    trigger: bool,
) -> Result<gx_prog::filter::Filter, Refusal> {
    if crate::toggle::on("host-condition-dropped") {
        Ok(gx_prog::filter::Filter::ANY)
    } else if trigger {
        filter::compile_with(f, Site::Other, st, filter::fills::INTERVENING)
    } else {
        filter::compile(f, Site::Other, st)
    }
}

/// The row that counts the objects of the event group that `f` accepts (CR 603.2c, 603.4). The filter
/// asks what the event and the cast say, which no later change touches, so the ability does not ask
/// again as it resolves (`cmps::retest`).
fn group_row(f: &Filter, op: Cmp, n: i32, on: Option<On>, st: &Subtypes) -> Result<Cond, Refusal> {
    if on != Some(On::Enter) {
        return Err("engine:event group test of this trigger".into());
    }
    // Wrong compile, for the scenarios (CR 603.4): one that passes is enough, whatever is asked.
    let (op, n) = match crate::toggle::on("event-group-if-asks-for-one") {
        true => (Cmp::Ge, 1),
        false => (op, n),
    };
    let mut filter = filter::compile_with(f, Site::EventGroup, st, filter::fills::COND)?;
    filter.needs |= gx_prog::filter::needs::EVENT_GROUP;
    Ok(Cond {
        kind: cond::COUNT,
        filter,
        cmp: code(op),
        value: i16::try_from(n).map_err(|_| "compile:intervening if count")?,
    })
}

/// Whether `k` asks only how the event group entered ([`group_row`]).
pub(super) fn of_the_group(k: &C) -> bool {
    match k {
        C::Compare(Value::Count(s), _, Value::Fixed(_)) => {
            matches!(**s, ObjSet::EventGroupWhere(_))
        }
        C::Not(x) => of_the_group(x),
        C::All(v) | C::Any(v) => v.iter().all(of_the_group),
        _ => false,
    }
}

/// The row of kind `kind` over the objects of `s` (CR 603.4).
fn over_row(kind: u8, s: &ObjSet, op: Cmp, n: i32, st: &Subtypes) -> Result<Cond, Refusal> {
    let (f, excluded) = set_filter(s)?;
    if !excluded.is_empty() {
        return Err("engine:intervening if Compare".into());
    }
    Ok(Cond {
        kind,
        filter: filter::compile(&f, Site::Other, st)?,
        cmp: code(op),
        value: i16::try_from(n).map_err(|_| "compile:intervening if count")?,
    })
}

fn fold_row(f: Fold, on: Option<On>, st: &Subtypes) -> Result<Cond, Refusal> {
    Ok(match f {
        Fold::Count(ObjSet::EventGroupWhere(f), op, n) => group_row(&f, op, n, on, st)?,
        Fold::Count(s, op, n) => {
            let (f, excluded, kind) = count_set(&s, on)?;
            // Re-attach peeled identity exclusions (`Source` compiles to
            // `atom::SOURCE != 1`, CR 109.2; targets refuse).
            let f = if excluded.is_empty() {
                f
            } else {
                let mut all = vec![f];
                for ex in excluded {
                    all.push(Filter::Not(Box::new(Filter::SameObject(ex))));
                }
                Filter::AllOf(all)
            };
            Cond {
                kind,
                filter: count_filter(&f, on, st)?,
                cmp: code(op),
                value: i16::try_from(n).map_err(|_| "compile:intervening if count")?,
            }
        }
        Fold::CountVs(a, op, b) => versus(&a, op, &b, on, st)?,
        Fold::CountVsCounters(s, op, c) => versus_counters(&s, op, c, st)?,
        Fold::Source(f) => Cond {
            kind: cond::SOURCE,
            // `gx-core::trigger::cond` fills counters for `cond::SOURCE` on a
            // trigger row (`on.is_some()`); entry conditions (`on.is_none()`)
            // test an entering permanent before it has counters (CR 614.12).
            filter: if on.is_some() {
                filter::compile_with(&f, Site::Other, st, filter::fills::INTERVENING)?
            } else {
                filter::compile(&f, Site::Other, st)?
            },
            ..Cond::default()
        },
        Fold::Attached(f) => Cond {
            kind: cond::ATTACHED,
            filter: attached_filter(&f, st, on.is_some())?,
            cmp: 0,
            value: 0,
        },
        Fold::Kicked(mask) => kicked_row(mask, false, on)?,
        Fold::NotKicked(mask) => kicked_row(mask, true, on)?,
        Fold::Life(cond::EVENT_DAMAGE | cond::DAMAGE_VS_TOUGHNESS, ..)
            if !on.is_some_and(tells) =>
        {
            return Err("engine:intervening if Compare".into());
        }
        Fold::Life(kind, op, n) => Cond {
            kind,
            filter: gx_prog::filter::Filter::ANY,
            cmp: code(op),
            value: i16::try_from(n).map_err(|_| "compile:intervening if count")?,
        },
        Fold::Opponents(op, n) => Cond {
            kind: cond::OPPONENTS,
            cmp: code(op),
            value: i16::try_from(n).map_err(|_| "compile:intervening if count")?,
            ..Cond::NONE
        },
        Fold::Over(kind, s, op, n) => over_row(kind, &s, op, n, st)?,
        Fold::Renowned(on) => renowned::row(on),
        // CR 603.4: only a tap can be asked; any other event would answer at random.
        Fold::Declared(_) if on != Some(On::Tapped) => {
            return Err("engine:intervening if DeclaredAttacker".into());
        }
        Fold::Declared(is) => Cond {
            kind: cond::DECLARED_ATTACKER,
            value: i16::from(is),
            ..Cond::NONE
        },
        Fold::Versus(k) => match source_row(&k) {
            Some(row) => row,
            None => super::super::players::row(&k, st)?,
        },
        // CR 603.10a: the subject as it left, tested when the event occurs.
        Fold::HadCounters if on.is_some_and(On::moves_subject) => Cond {
            kind: cond::SUBJECT_HAD_COUNTERS,
            ..Cond::NONE
        },
        Fold::HadCounters => return Err("engine:intervening if SubjectHadCounters".into()),
        // CR 702.174k: the word is kept for a departed object (ARCH1-a2),
        // so a leaves trigger may carry it.
        Fold::Gift => Cond {
            kind: cond::GIFT_PROMISED,
            ..Cond::NONE
        },
        Fold::Step(value) => Cond {
            kind: cond::STEP,
            value,
            ..Cond::NONE
        },
        Fold::ManaSpent(ev, arg, op, n) => mana_spent_row(ev, arg, op, n)?,
        Fold::ManaFrom(ev, f, op, n) => mana_from_row(ev, &f, (op, n), st)?,
        Fold::ManaVs(with, op) => mana_vs_row(with, op),
        Fold::CastX(op, n) => Cond {
            kind: cond::CAST_X,
            cmp: code(op),
            value: i16::try_from(n).map_err(|_| "compile:intervening if count")?,
            ..Cond::NONE
        },
        Fold::MaxSpeed(seat, neg) => Cond {
            kind: cond::MAX_SPEED,
            cmp: u8::from(neg),
            value: i16::from(seat),
            ..Cond::NONE
        },
    })
}

/// [`mana_spent_row`] of the mana whose source passes `f` (CR 106.3), of the ability's own source where `f` says so.
fn mana_from_row(
    ev: bool,
    f: &Filter,
    (op, n): (Cmp, i32),
    st: &Subtypes,
) -> Result<Cond, Refusal> {
    let (k, itself) = st.mana_source_of(f)?;
    let row = mana_spent_row(ev, k, op, n)?;
    Ok(match row.tally_id() {
        Some(id) if itself => {
            let id = id | gx_prog::filter::mana_spent::BY_ITSELF;
            gx_prog::spell::mana_spent(id, row.cmp, row.value)
        }
        _ => row,
    })
}

/// The row of mana spent to cast the source or the event's subject (`ev`),
/// query byte `arg`, compared by `op` with `n` (CR 601.2h, 603.4).
fn mana_spent_row(ev: bool, arg: u8, op: Cmp, n: i32) -> Result<Cond, Refusal> {
    let id = u16::from(arg)
        | if ev {
            gx_prog::filter::mana_spent::EVENT_SUBJECT
        } else {
            0
        };
    Ok(gx_prog::spell::mana_spent(
        id,
        code(op),
        i16::try_from(n).map_err(|_| "compile:intervening if count")?,
    ))
}

/// The kick test of kick mask `mask` (0 for any kick), negated when `not`;
/// a leaves trigger reads no live source (CR 603.4).
fn kicked_row(mask: i16, not: bool, on: Option<On>) -> Result<Cond, Refusal> {
    if on.is_some_and(On::looks_back) {
        return Err("engine:intervening if Kicked on leave".into());
    }
    Ok(Cond {
        kind: cond::KICKED,
        cmp: u8::from(not),
        value: mask,
        ..Cond::NONE
    })
}

/// CR 702.191a, 603.4: mana spent to cast the event's subject against the source's power or
/// toughness, or against that spell's mana value, else `k` refuses.
fn mana_vs(a: &Expr, op: Cmp, b: &Expr, k: &C) -> Result<Fold, Refusal> {
    use gx_prog::filter::mana_spent as q;
    let (Expr::ManaSpent(ObjRef::EventSubject, 0x3F), Expr::Of(p, o)) = (a, b) else {
        return refuse(k);
    };
    let with = match (p, o) {
        (Prop::Power, ObjRef::Source) => q::VS_POWER,
        (Prop::Toughness, ObjRef::Source) => q::VS_TOUGHNESS,
        (Prop::ManaValue, ObjRef::EventSubject) => q::VS_MANA_VALUE,
        _ => return refuse(k),
    };
    Ok(Fold::ManaVs(with, op))
}

/// The row of [`Fold::ManaVs`]: the number it compares with is read when the event occurs.
fn mana_vs_row(with: u16, op: Cmp) -> Cond {
    use gx_prog::filter::mana_spent as q;
    gx_prog::spell::mana_spent(u16::from(q::ANY) | q::EVENT_SUBJECT | with, code(op), 0)
}
