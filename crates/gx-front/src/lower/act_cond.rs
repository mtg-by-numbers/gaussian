//! `gx-front::lower::act_cond`: "activate only if ..." (CR 602.5b) as an [`ActCond`]. The
//! condition is read by `flow::condition`, as one of an effect or a trigger is; this module says
//! which of those the activation's requirement leg can hold, and refuses the others
//! `shape:activation limits`. Of the card itself it reads only the two
//! wordings of "not your turn".
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::{ActCond, Step};
use gx_ir::arith::{DistinctProp, Expr, History, WatchEdge};
use gx_ir::casting::{CombatWindow, Period};
use gx_ir::filter::{
    CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, SeatDesignation, Zone,
};
use gx_ir::flow::{Cond, Measure};
use gx_ir::players::{Seats, Who};
use gx_ir::value::{Cmp, Value as Num};

fn refuse() -> Refusal {
    shape("activation limits")
}

/// The condition `c` of an activation.
pub(super) fn cond(c: &Value) -> Result<ActCond, Refusal> {
    // CR 500.1, 506.8: a part of the turn is a cast's and an activation's alike. Whose turn it is,
    // and nothing else, is a condition (below).
    let whole = |w: &CombatWindow| matches!(w, CombatWindow::During(Period::Turn, _));
    if let Some(w) = super::period::window(c).filter(|w| !whole(w)) {
        return Ok(ActCond::CombatWindow(w));
    }
    if let Some(n) = super::statics::over_start(c).filter(|n| *n >= 1) {
        return Ok(ActCond::LifeAtLeastAboveStart(n));
    }
    if not_your_turn(c) {
        return Ok(ActCond::Not(Box::new(ActCond::YourTurn)));
    }
    // Joined with another condition it would lower to "an opponent is the active player".
    if matches!(kind(c), Some("AllOf" | "AnyOf"))
        && args(c).arr().is_some_and(|v| v.iter().any(not_your_turn))
    {
        return Err(refuse());
    }
    of(super::flow::condition(c)?)
}

/// Whether `c` asks that the turn be not the activator's (CR 102.1): the plain negation, or that
/// some player but them be the active one, how the card data writes it. That holds too while the
/// active player has left the game (CR 800.4j), so it is not the [`Cond`] a turn of an opponent
/// lowers to.
fn not_your_turn(c: &Value) -> bool {
    let you = |v: &Value| kind(v) == Some("AbilityController");
    let of = |k: &str| args(c).get(k).unwrap_or(&Value::Null);
    match kind(c) {
        Some("Not") => kind(args(c)) == Some("PlayerIsActive") && you(args(args(c))),
        Some("ExistsPlayer") => {
            let (who, active) = (of("players"), of("condition"));
            kind(who) == Some("OthersThan")
                && you(args(who))
                && kind(active) == Some("PlayerIsActive")
                && kind(args(active)) == Some("Bound")
                && args(args(active)).int() == of("binding").int()
        }
        _ => false,
    }
}

/// Whether the leg of `c` reads the source's controller, whom another player's activation (CR
/// 602.2) is not.
pub(super) fn activators_own(c: &ActCond) -> bool {
    names_source(c)
        || matches!(
            c,
            ActCond::SourceMatches(_)
                | ActCond::TurnHistory { .. }
                | ActCond::Watched { .. }
                | ActCond::TotalPower { .. }
                | ActCond::DifferentPowers { .. }
                | ActCond::CountersAmong { .. }
                | ActCond::YardWhere { .. }
                | ActCond::YardTypes { .. }
                | ActCond::Opponent(_)
                | ActCond::DifferentAmong { .. }
                | ActCond::YardAndBoard { .. }
                | ActCond::AllOf(_)
                | ActCond::Not(_)
                | ActCond::ExileOwned(_)
                | ActCond::MaxPerTurnCount(_)
                | ActCond::LifeAtLeastAboveStart(_)
                | ActCond::Either(..)
                | ActCond::OpponentLeads { .. }
                | ActCond::DungeonCompleted
        )
}

/// The lowered condition `c` as the leg's.
fn of(c: Cond) -> Result<ActCond, Refusal> {
    let you = Cond::ActivePlayerIs(PlayerRef::You);
    Ok(match c {
        Cond::ActivePlayerIs(PlayerRef::You) => ActCond::YourTurn,
        // CR 503.1: your upkeep is the upkeep step of your turn.
        Cond::All(v) if v[..] == [you.clone(), Cond::DuringStep(Step::Upkeep)] => {
            ActCond::YourUpkeep
        }
        Cond::All(v) if v.len() >= 2 => {
            let all = v.into_iter().map(of).collect::<Result<Vec<_>, _>>()?;
            if all.iter().any(|c| {
                matches!(
                    c,
                    ActCond::AllOf(_) | ActCond::CouldProduce(_) | ActCond::ColourAmong { .. }
                )
            }) {
                return Err(refuse());
            }
            ActCond::AllOf(all)
        }
        Cond::Any(v) if v.len() >= 2 => any_of(v)?,
        // CR 102.1, 102.3: an opponent is the active player.
        Cond::Not(x) if *x == you => ActCond::Opponent(Cond::Not(x)),
        Cond::Not(x) => match of(*x)? {
            inner @ (ActCond::Controls { n: 1.., .. }
            | ActCond::CardsIn {
                n: 1..,
                exact: false,
                ..
            }) => ActCond::Not(Box::new(inner)),
            _ => return Err(refuse()),
        },
        Cond::Is(ObjRef::Source, f) => ActCond::SourceMatches(counted_with(f, source_leaf)?),
        Cond::Is(ObjRef::AttachedToSource, f) => host(f)?,
        Cond::Compare(left, cmp, Num::Fixed(v)) => compare(left, cmp, v)?,
        Cond::SomePlayer(w) => leads(*w)?,
        c => opponent(c)?,
    })
}

/// An opponent controls at least N more of something than the activator (CR 102.2, 109.5).
fn leads(w: Who) -> Result<ActCond, Refusal> {
    let Who {
        seats: Seats::Opponents,
        binding,
        cond: Cond::Compare(Num::Count(theirs), Cmp::Ge, Num::Expr(more)),
    } = w
    else {
        return Err(refuse());
    };
    let Expr::Add(Num::Count(mine), Num::Fixed(n)) = *more else {
        return Err(refuse());
    };
    let by = u8::try_from(n).ok().and_then(|n| n.checked_sub(1));
    let filter = controlled(*mine, Relation::You)?;
    if controlled(*theirs, Relation::Bound(binding))? != filter {
        return Err(refuse());
    }
    let by = by.ok_or_else(refuse)?;
    Ok(ActCond::OpponentLeads { by, filter })
}

/// A bound on a count of any one player, such as the size of a hand (CR 102.1): `mine` of the activator and the same count of
/// their opponents, `theirs`; `None` where the two are not one.
fn some_player(mine: &Cond, (theirs, cmp, n): (&Filter, Cmp, &Num)) -> Option<ActCond> {
    let mut leaves = Vec::new();
    flatten(theirs.clone(), &mut leaves);
    leaves.retain(|x| !matches!(x, Filter::Owner(Relation::You) | Filter::Any | Filter::Card));
    let ([Filter::Zone(zone)], Num::Fixed(n)) = (&leaves[..], n) else {
        return None;
    };
    let set = ObjSet::Zone {
        zone: *zone,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let one = of(mine.clone()).ok()?;
    (counts(set, cmp, *n).ok()? == one).then(|| ActCond::SomePlayer(Box::new(one)))
}

/// Whether `c` is a count of this turn's events of the activator or of every player.
fn of_the_turn(c: &ActCond) -> bool {
    let (ActCond::TurnHistory { who, .. } | ActCond::Watched { who, .. }) = c else {
        return false;
    };
    matches!(who, PlayerSet::All | PlayerSet::One(PlayerRef::You))
}

/// The turn's events that `a` and `b` count together, compared with a constant (CR 500.4): they are at least one
/// when one of the two counts is.
fn either(a: Num, b: Num, (cmp, v): (Cmp, i32)) -> Result<ActCond, Refusal> {
    let some = matches!((cmp, v), (Cmp::Ge, 1) | (Cmp::Gt, 0));
    let (a, b) = (compare(a, Cmp::Ge, 1)?, compare(b, Cmp::Ge, 1)?);
    let both = some && of_the_turn(&a) && of_the_turn(&b);
    both.then(|| ActCond::Either(Box::new(a), Box::new(b)))
        .ok_or_else(refuse)
}

/// A number compared with the constant `v`.
fn compare(left: Num, cmp: Cmp, v: i32) -> Result<ActCond, Refusal> {
    let e = match left {
        Num::Count(set) => return counts(*set, cmp, v),
        Num::Expr(e) => *e,
        _ => return Err(refuse()),
    };
    // CR 508.1a, 508.4: every attacker is a creature, so the creatures the activator attacked
    // with are the attackers they declared.
    let e = match e {
        Expr::Watched {
            edge: WatchEdge::Attacked,
            filter,
        } if *filter == Filter::Type(CardType::Creature) => {
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::Attacked)
        }
        e => e,
    };
    if let Expr::TurnHistory(who, history) = e {
        let n = u8::try_from(v).map_err(|_| refuse())?;
        return Ok(ActCond::TurnHistory {
            who,
            history,
            cmp,
            n,
        });
    }
    let watched = match &e {
        Expr::Watched { edge, filter } => Some((PlayerSet::One(PlayerRef::You), edge, filter)),
        Expr::WatchedBy { who, edge, filter } => Some((*who, edge, filter)),
        _ => None,
    };
    if let Some((who, edge, filter)) = watched {
        let n = u8::try_from(v).map_err(|_| refuse())?;
        return Ok(ActCond::Watched {
            who,
            edge: *edge,
            filter: filter.clone(),
            cmp,
            n,
        });
    }
    if let Expr::Add(a @ Num::Expr(_), b @ Num::Expr(_)) = e {
        return either(a, b, (cmp, v));
    }
    let n = || u8::try_from(v).ok().filter(|n| *n >= 1).ok_or_else(refuse);
    if let Expr::Distinct(set, prop @ (DistinctProp::Names | DistinctProp::Colours)) = e {
        // CR 105.2: there are five colours.
        if cmp != Cmp::Ge && !(prop == DistinctProp::Colours && cmp == Cmp::Eq && v == 5) {
            return Err(refuse());
        }
        let filter = yours(set)?;
        return Ok(ActCond::DifferentAmong {
            prop,
            n: n()?,
            filter,
        });
    }
    if cmp != Cmp::Ge {
        return Err(refuse());
    }
    Ok(match e {
        Expr::DungeonsCompleted(PlayerRef::You) if v == 1 => ActCond::DungeonCompleted,
        Expr::Life(PlayerRef::You) if v >= 1 => {
            ActCond::LifeAtLeast(u16::try_from(v).map_err(|_| refuse())?)
        }
        Expr::Sum(Prop::Power, set) if v >= 1 => ActCond::TotalPower {
            n: u16::try_from(v).map_err(|_| refuse())?,
            filter: yours(set)?,
        },
        Expr::Distinct(set, DistinctProp::Powers) => ActCond::DifferentPowers {
            n: n()?,
            filter: yours(set)?,
        },
        Expr::Distinct(set, prop @ (DistinctProp::CardTypes | DistinctProp::PermanentTypes)) => {
            yard_types(set, prop, n()?)?
        }
        // CR 201.2: the largest group of one name.
        Expr::LargestGroup(set, DistinctProp::Names) => ActCond::SharedName {
            n: n()?,
            filter: yours(set)?,
        },
        Expr::Add(Num::Count(a), Num::Count(b)) => both_zones(*a, *b, n()?)?,
        e => counters(e, n()?)?,
    })
}

/// At least `n` counters of a kind among permanents of the activator (CR 122.1).
fn counters(e: Expr, n: u8) -> Result<ActCond, Refusal> {
    let Expr::CountersIn(Some(kind), set) = e else {
        return Err(refuse());
    };
    let filter = yours(set)?;
    Ok(ActCond::CountersAmong { kind, n, filter })
}

/// The cards of the activator's own hand or graveyard `set` counts: its zone and filter.
pub(super) fn own_cards(set: ObjSet) -> Result<(Zone, Filter), Refusal> {
    let mine = Some(PlayerSet::One(PlayerRef::You));
    match set {
        ObjSet::Zone {
            zone: zone @ (Zone::Hand | Zone::Graveyard),
            players,
            filter,
        } if players == mine => Ok((zone, cards(filter))),
        _ => Err(refuse()),
    }
}

/// `f` of a set of cards without its "card" leaf, which the set says already.
pub(super) fn cards(f: Filter) -> Filter {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    leaves.retain(|x| !matches!(x, Filter::Card | Filter::Any));
    match leaves.len() {
        0 => Filter::Any,
        1 => leaves.remove(0),
        _ => Filter::AllOf(leaves),
    }
}

/// The number of objects in `set` compared with `v`.
fn counts(set: ObjSet, cmp: Cmp, v: i32) -> Result<ActCond, Refusal> {
    // "At most `v`" is not `v + 1` or more (CR 402.1).
    let (k, less) = match cmp {
        Cmp::Le => (v.checked_add(1).ok_or_else(refuse)?, true),
        Cmp::Lt => (v, true),
        _ => (v, false),
    };
    let n = u8::try_from(k).map_err(|_| refuse())?;
    let positive = |n: u8| (n >= 1).then_some(n).ok_or_else(refuse);
    let battlefield = matches!(
        &set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            ..
        }
    );
    let c = match set {
        _ if battlefield && matches!(cmp, Cmp::Ge | Cmp::Le | Cmp::Lt) => ActCond::Controls {
            n: positive(n)?,
            filter: yours(set)?,
        },
        ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter,
        } if cmp == Cmp::Ge && cards(filter.clone()) == Filter::Owner(Relation::You) => {
            ActCond::ExileOwned(positive(n)?)
        }
        set => match (own_cards(set)?, cmp) {
            ((zone, Filter::Any), Cmp::Eq) => ActCond::CardsIn {
                zone,
                n,
                exact: true,
            },
            ((zone, Filter::Any), Cmp::Ge | Cmp::Le | Cmp::Lt) => ActCond::CardsIn {
                zone,
                n: positive(n)?,
                exact: false,
            },
            ((Zone::Graveyard, f), Cmp::Ge) => ActCond::YardWhere {
                n: positive(n)?,
                filter: counted(f)?,
            },
            _ => return Err(refuse()),
        },
    };
    Ok(if less { ActCond::Not(Box::new(c)) } else { c })
}

/// One of two conditions (CR 602.5b) as one count: a card of the activator's graveyard or a
/// permanent of theirs that passes one filter ([`ActCond::YardAndBoard`]), or arms that each ask for one of the activator's permanents or
/// test the source, which is one of them, two counts of the turn's events ([`ActCond::Either`]), or one
/// count of cards asked of every player ([`some_player`]).
fn any_of(v: Vec<Cond>) -> Result<ActCond, Refusal> {
    if let [mine, Cond::OpponentCount(f, cmp, n)] = &v[..]
        && let Some(c) = some_player(mine, (f, *cmp, n))
    {
        return Ok(c);
    }
    let mut arms = v.into_iter().map(of).collect::<Result<Vec<_>, _>>()?;
    if let [a, b] = &arms[..]
        && of_the_turn(a)
        && of_the_turn(b)
    {
        return Ok(ActCond::Either(Box::new(a.clone()), Box::new(b.clone())));
    }
    if let [
        ActCond::YardWhere { n: 1, filter: a },
        ActCond::Controls { n: 1, filter: b },
    ]
    | [
        ActCond::Controls { n: 1, filter: b },
        ActCond::YardWhere { n: 1, filter: a },
    ] = &arms[..]
    {
        let one = (a == b).then(|| ActCond::YardAndBoard {
            n: 1,
            filter: b.clone(),
        });
        return one.ok_or_else(refuse);
    }
    let union = arms.drain(..).map(|arm| match arm {
        ActCond::Controls { n: 1, filter } => Ok(filter),
        ActCond::SourceMatches(f) => {
            only_testable(&f, |_| false)?;
            Ok(Filter::AllOf(vec![Filter::SameObject(ObjRef::Source), f]))
        }
        _ => Err(refuse()),
    });
    Ok(ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(union.collect::<Result<_, _>>()?),
    })
}

/// The filter of the activator's own permanents in `set`, which must name them; `Any` when
/// it names nothing else.
pub(super) fn yours(set: ObjSet) -> Result<Filter, Refusal> {
    controlled(set, Relation::You)
}

/// [`yours`] of the permanents that `whose` controls.
fn controlled(set: ObjSet, whose: Relation) -> Result<Filter, Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err(refuse());
    };
    let mut leaves = Vec::new();
    flatten(filter, &mut leaves);
    let theirs = Filter::Controller(whose);
    if !leaves.contains(&theirs) {
        return Err(refuse());
    }
    leaves.retain(|x| *x != theirs && !matches!(x, Filter::Permanent | Filter::Any));
    if leaves.is_empty() {
        return Ok(Filter::Any);
    }
    counted(Filter::AllOf(leaves))
}

/// The activator's permanents passing a filter plus their graveyard's cards passing it, at
/// least `n` (CR 404.1). "Other" names the source, which is on the battlefield: the graveyard's
/// cards pass it whatever they are.
fn both_zones(a: ObjSet, b: ObjSet, n: u8) -> Result<ActCond, Refusal> {
    let on = |s: &ObjSet| {
        matches!(
            s,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                ..
            }
        )
    };
    let (board, yard) = if on(&a) { (a, b) } else { (b, a) };
    let (Zone::Graveyard, yard) = own_cards(yard)? else {
        return Err(refuse());
    };
    let (filter, yard) = (yours(board)?, counted(yard)?);
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let mut leaves = Vec::new();
    flatten(filter.clone(), &mut leaves);
    leaves.retain(|x| *x != other);
    let same = filter == yard || counted(Filter::AllOf(leaves))? == yard;
    same.then_some(ActCond::YardAndBoard { n, filter })
        .ok_or_else(refuse)
}

/// A condition of the activator's opponents (CR 602.5b, 102.2), in the forms the opponent leg
/// reads for each of them: N or more poison counters (CR 122.1f), a this-turn tally against a
/// constant (CR 500.4), more permanents than the activator, and N or more cards in their
/// graveyard (CR 404.1) or permanents they control passing a filter the count leg tests.
fn opponent(c: Cond) -> Result<ActCond, Refusal> {
    let n = |v: &Num| matches!(v, Num::Fixed(1..=255));
    Ok(ActCond::Opponent(match c {
        Cond::OpponentCounters(gx_ir::effect::Counter::Poison, Cmp::Ge, ref v) if n(v) => c,
        Cond::OpponentHistory(_, _, Num::Fixed(0..=255)) => c,
        Cond::OpponentHasMore(Measure::Count(f)) => {
            Cond::OpponentHasMore(Measure::Count(opponent_more(f).ok_or_else(refuse)?))
        }
        Cond::OpponentCount(f, Cmp::Ge, v) if n(&v) => {
            Cond::OpponentCount(opponent_set(f).ok_or_else(refuse)?, Cmp::Ge, v)
        }
        Cond::MaxSpeed(PlayerRef::You) => return Ok(ActCond::MaxSpeed),
        Cond::Holds(SeatDesignation::CitysBlessing, PlayerRef::You) => {
            return Ok(ActCond::CitysBlessing);
        }
        _ => return Err(refuse()),
    }))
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
    let (owner, ctl) = (
        Filter::Owner(Relation::You),
        Filter::Controller(Relation::You),
    );
    let (yard, field) = (
        Filter::Zone(Zone::Graveyard),
        Filter::Zone(Zone::Battlefield),
    );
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

/// The filter of "an opponent controls more X than you" (`Measure::Count`,
/// CR 109.5): the permanents a count leg tests, `AllOf[Zone(Battlefield),
/// Controller(You), f]` with "you" read for each side in turn. `None` for any
/// other set.
fn opponent_more(f: Filter) -> Option<Filter> {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let (field, ctl) = (
        Filter::Zone(Zone::Battlefield),
        Filter::Controller(Relation::You),
    );
    if !leaves.contains(&field) || !leaves.contains(&ctl) {
        return None;
    }
    leaves.retain(|x| ![&field, &ctl, &Filter::Permanent, &Filter::Any].contains(&x));
    let other = |x: &Filter| {
        matches!(
            x,
            Filter::Controller(_) | Filter::Owner(_) | Filter::Zone(_)
        )
    };
    if leaves.is_empty() || leaves.iter().any(other) {
        return None;
    }
    counted(Filter::AllOf(leaves)).ok()
}

/// The test of the permanent the source is attached to, `f` (CR 301.5,
/// 303.4): "untapped" alone is [`ActCond::HostUntapped`]; other leaves a count
/// tests ([`counted`]) are [`ActCond::HostMatches`], with "untapped" kept as
/// `HostUntapped` beside it ([`ActCond::AllOf`]). A controller or owner leaf
/// refuses: the host is tested whoever controls it.
fn host(f: Filter) -> Result<ActCond, Refusal> {
    let untapped = Filter::Not(Box::new(Filter::Tapped));
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let all = leaves.len();
    leaves.retain(|x| *x != untapped);
    let tested = leaves.len() < all;
    if leaves
        .iter()
        .any(|x| matches!(x, Filter::Controller(_) | Filter::Owner(_)))
    {
        return Err(refuse());
    }
    let m = match leaves.len() {
        0 if tested => return Ok(ActCond::HostUntapped),
        0 => return Err(refuse()),
        _ => ActCond::HostMatches(counted(Filter::AllOf(leaves))?),
    };
    Ok(if tested {
        ActCond::AllOf(vec![ActCond::HostUntapped, m])
    } else {
        m
    })
}

/// Whether `c` is an [`any_of`] union with a source arm.
fn names_source(c: &ActCond) -> bool {
    let source = |f: &Filter| matches!(f, Filter::AllOf(v) if v.first() == Some(&Filter::SameObject(ObjRef::Source)));
    matches!(c, ActCond::Controls { filter: Filter::AnyOf(v), .. } if v.iter().any(source))
}

/// The leaves the source's own test reads beyond a count's (CR 602.5b): a
/// constant number of its counters of one kind (CR 122.1), whether it is
/// attacking or blocking (CR 506.4), or a keyword it lacks (CR 702.1).
fn source_leaf(x: &Filter) -> bool {
    match x {
        Filter::Counters {
            value: Num::Fixed(_),
            ..
        }
        | Filter::Attacking
        | Filter::Blocking => true,
        Filter::Not(inner) => matches!(**inner, Filter::Keyword(_)),
        _ => false,
    }
}

/// The leaves of the conjunction `f`, nested `AllOf`s opened.
pub(super) fn flatten(f: Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::AllOf(v) => v.into_iter().for_each(|x| flatten(x, out)),
        x => out.push(x),
    }
}

/// The filter the leg counts with: the controller and "permanent" leaves are
/// the leg's own (it counts the activator's phased-in permanents), and the
/// rest is only a card type, a subtype, a colour, a supertype (or its
/// negation, "nonbasic") or a fixed power test, joined
/// by `AllOf` or `AnyOf` (anything else the leg could not test).
pub(super) fn counted(f: Filter) -> Result<Filter, Refusal> {
    counted_with(f, |_| false)
}

/// [`counted`], also taking the leaves `extra` accepts.
fn counted_with(f: Filter, extra: fn(&Filter) -> bool) -> Result<Filter, Refusal> {
    let f = match f {
        Filter::AllOf(v) => {
            let mut kept: Vec<Filter> = v
                .into_iter()
                .filter(|x| !matches!(x, Filter::Controller(Relation::You) | Filter::Permanent))
                .collect();
            match kept.len() {
                1 => kept.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(kept),
            }
        }
        other => other,
    };
    only_testable(&f, extra)?;
    Ok(f)
}

/// Whether `f` holds only the leaves the `REQUIRES_CONTROL` legs test, or those
/// `extra` accepts.
fn only_testable(f: &Filter, extra: fn(&Filter) -> bool) -> Result<(), Refusal> {
    /// The leaves the leg tests; "another" is the source-exclusion atom
    /// (CR 109.2), which the leg's filter carries.
    fn leaf(x: &Filter) -> bool {
        match x {
            Filter::Type(_)
            | Filter::Subtype(_)
            | Filter::Colour(_)
            | Filter::Supertype(_)
            | Filter::Keyword(_)
            | Filter::EnteredThisTurn
            | Filter::WasDealtDamageThisTurn
            | Filter::AttackedThisTurn
            | Filter::DealtDamageThisTurn
            | Filter::ThisTurn(gx_ir::filter::TurnFact::ControlledSinceItBegan)
            | Filter::Compare(Prop::Power | Prop::Toughness, Cmp::Ge, Num::Fixed(_)) => true,
            // CR 105.2c, 700.9, 506.4, 903.3, 108.3: the walk fills each fact.
            Filter::Colourless | Filter::Modified | Filter::Attacking | Filter::Commander => true,
            Filter::Owner(Relation::You) => true,
            // "Nonbasic" is a negated supertype (CR 205.4, 109.2).
            Filter::Not(inner) => {
                matches!(
                    **inner,
                    Filter::SameObject(ObjRef::Source)
                        | Filter::Supertype(_)
                        | Filter::EnteredThisTurn
                        | Filter::WasDealtDamageThisTurn
                        | Filter::AttackedThisTurn
                        | Filter::DealtDamageThisTurn
                )
            }
            _ => false,
        }
    }
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) if !v.is_empty() => {
            for x in v {
                if !leaf(x) && !extra(x) {
                    only_testable(x, extra)?;
                }
            }
            Ok(())
        }
        x if leaf(x) || extra(x) => Ok(()),
        _ => Err(shape("activation limits")),
    }
}

/// The activated condition on the card or permanent types among every card of the activator's
/// graveyard (CR 205.2a, 110.4, 404.1).
fn yard_types(set: ObjSet, prop: DistinctProp, n: u8) -> Result<ActCond, Refusal> {
    match own_cards(set)? {
        (Zone::Graveyard, Filter::Any) => Ok(ActCond::YardTypes { prop, n }),
        _ => Err(refuse()),
    }
}
