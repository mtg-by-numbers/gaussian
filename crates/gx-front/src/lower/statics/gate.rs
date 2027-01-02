//! `lower::statics::gate`: "as long as you control a [filter]" (CR 611.3a,
//! 109.4) past one card type or a commander: a `Controls` condition whose
//! filter is a subtype, a colour, "another", a token or any mix of them
//! becomes `StaticCond::ControlsWhere` over the permanents its controller
//! controls. A filter part the shared filter lowering does not read keeps
//! that part's refusal; what the layer walk cannot count is decided by
//! `gx-compile::statics::gate`.

use super::super::act_cond::cards;
use super::super::filter::{and, filter};
use super::super::players::who::measure_of;
use super::super::{Refusal, args, kind, shape};
use super::{SELF_TYPES, negate};
use crate::json::Value;
use gx_ir::arith::{DistinctProp, Expr, History, WatchEdge};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::statics::StaticCond;
use gx_ir::value::{Cmp, Value as Num};

/// The number `left` compared with the constant `v` (CR 107.1, 611.3a). A gate asks for "at least",
/// so "at most `v`" is not `v + 1` or more, and "exactly `v`" is `v` or more and not `v + 1` or
/// more. The count byte of a negated gate holds at most 127.
pub(super) fn number(left: &Num, cmp: Cmp, v: i32) -> Result<StaticCond, Refusal> {
    // A bound on the source's own power is a test of the source itself (CR 208.4a).
    if let Num::Expr(e) = left
        && let Expr::Of(p, ObjRef::Source) = &**e
    {
        let test = Filter::Compare(*p, cmp, Num::Fixed(v));
        return Ok(StaticCond::SourceMatches(Box::new(test)));
    }
    let refuse = || "Condition::Compare".to_owned();
    let least = |n: i32| at_least(left, u8::try_from(n).map_err(|_| refuse())?);
    let less = |n: i32| match n {
        1..=127 => least(n).map(negate),
        _ => Err(refuse()),
    };
    match cmp {
        Cmp::Ge => least(v),
        Cmp::Gt => least(v.saturating_add(1)),
        Cmp::Le => less(v.saturating_add(1)),
        Cmp::Lt => less(v),
        Cmp::Eq if v == 0 => less(1),
        Cmp::Eq if v > 0 => Ok(StaticCond::All(vec![least(v)?, less(v.saturating_add(1))?])),
        _ => Err(refuse()),
    }
}

/// The gate "`left` is at least `n`" (CR 611.3a).
fn at_least(left: &Num, n: u8) -> Result<StaticCond, Refusal> {
    let you = PlayerSet::One(PlayerRef::You);
    let e = match left {
        Num::Count(set) => return counted(set, n),
        Num::Expr(e) => &**e,
        _ => return Err("Condition::Compare".to_owned()),
    };
    Ok(match e {
        // CR 119.1: "you have at least `n` life".
        Expr::Life(PlayerRef::You) => StaticCond::LifeAtLeast(n),
        // CR 106.4: "you have `n` or more unspent mana".
        Expr::Unspent(PlayerRef::You) => StaticCond::UnspentAtLeast(n),
        // CR 309.7: "you've completed a dungeon".
        Expr::DungeonsCompleted(PlayerRef::You) => StaticCond::DungeonsCompleted(n),
        // CR 700.5: the controller's devotion to the colours of the mask.
        Expr::Devotion(mask) => StaticCond::DevotionAtLeast(*mask, n),
        // CR 205.2a, 709.4: the card types among every card of your graveyard.
        Expr::Distinct(set, DistinctProp::CardTypes) => match own_cards(set) {
            Some((Zone::Graveyard, Filter::Any)) => StaticCond::YardTypesAtLeast(n),
            // CR 607.2a: among the cards exiled with the source.
            None if n > 0 => {
                let link = linked(set).ok_or_else(|| shape("static card types"))?;
                StaticCond::LinkedTypes { link, n }
            }
            _ => return Err(shape("static card types")),
        },
        // CR 208.1: "three or more creatures with different powers", of permanents of a kind.
        Expr::Distinct(
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
            DistinctProp::Powers,
        ) => StaticCond::PowersAtLeast {
            filter: Box::new(filter.clone()),
            n,
        },
        // CR 202.3, 601.2g: no judge of a payment says yet what could change such a condition
        // (`gx-core::control::question::steady`), and beside one it takes unknown, it refuses
        // plays that are right.
        Expr::Distinct(_, DistinctProp::ManaValues) => return Err(shape("static mana values")),
        // CR 122.1: "two or more counters among creatures you control", of every kind.
        Expr::CountersIn(None, set) => return counters_among(set, n),
        // CR 122.1: "three or more different kinds of counters among creatures you control".
        Expr::Distinct(
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
            DistinctProp::CounterKinds,
        ) => return counter_kinds_among(filter, n),
        // CR 500.4: the seat's own tally of this turn.
        Expr::TurnHistory(who, h)
            if *who == you || crate::toggle::on("sacrifice-history-every-seat") =>
        {
            tally(*h, n)
        }
        // CR 500.4: this turn's count of an event over objects of a kind.
        Expr::Watched { edge, filter } => StaticCond::Watched(*edge, filter.clone(), n),
        // CR 120.2b: "an opponent was dealt damage": one of them was, whatever they were dealt together.
        Expr::WatchedBy {
            who: who @ PlayerSet::Opponents(PlayerRef::You),
            edge: edge @ (WatchEdge::CombatDamage | WatchEdge::NoncombatDamage),
            filter,
        } if n == 1 => {
            let one = StaticCond::Watched(*edge, filter.clone(), n);
            StaticCond::SomePlayer(*who, Box::new(one))
        }
        // "You did this or that this turn": one of the counts is not none.
        Expr::Add(this, that) if n == 1 && watched(this) && watched(that) => {
            StaticCond::Any(vec![at_least(this, 1)?, at_least(that, 1)?])
        }
        Expr::TurnHistory(..) => return Err(shape("static turn history players")),
        _ => return Err("Condition::Compare".to_owned()),
    })
}

/// Whether `v` is the controller's count of an event this turn (CR 500.4).
fn watched(v: &Num) -> bool {
    matches!(v, Num::Expr(e) if matches!(**e, Expr::Watched { .. }))
}

/// The controller's tally `h` of this turn, at least `n` (CR 500.4, 611.3a).
fn tally(h: History, n: u8) -> StaticCond {
    // Wrong, for the scenarios: the tally of a descent, or no minimum.
    match h {
        History::Crimes if crate::toggle::on("tally-static-reads-descended") => {
            StaticCond::TurnHistory(History::Descended, n)
        }
        History::Crimes if crate::toggle::on("tally-static-no-minimum") => {
            StaticCond::TurnHistory(h, 0)
        }
        h => StaticCond::TurnHistory(h, n),
    }
}

/// The zone and filter of a set of cards in the controller's own graveyard, hand or library (CR 404.1,
/// 402.1, 401.1).
fn own_cards(set: &ObjSet) -> Option<(Zone, Filter)> {
    match set {
        ObjSet::Zone {
            zone: zone @ (Zone::Graveyard | Zone::Hand | Zone::Library),
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter,
        } => Some((*zone, cards(filter.clone()))),
        _ => None,
    }
}

/// The cards in exile, of every player, that `set` names (CR 406.1).
fn in_exile(set: &ObjSet) -> Option<Filter> {
    match set {
        ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter,
        } => Some(cards(filter.clone())),
        _ => None,
    }
}

/// The link of the cards exiled with the source, when `set` is all of them (CR 607.2a).
fn linked(set: &ObjSet) -> Option<u8> {
    match in_exile(set)? {
        Filter::ExiledWith { link } => Some(link),
        _ => None,
    }
}

/// "More cards in hand than each opponent" (CR 402.3), when that is what "`left` over `most`" says.
pub(super) fn most_in_hand(left: &Num, most: &Expr) -> Option<StaticCond> {
    let Expr::AmongPlayers(true, theirs, PlayerSet::Opponents(PlayerRef::You)) = most else {
        return None;
    };
    let Num::Count(set) = left else {
        return None;
    };
    let same = || measure_of(left.clone()).is_ok_and(|own| own == *theirs);
    (own_cards(set) == Some((Zone::Hand, Filter::Any)) && same())
        .then_some(StaticCond::MostCardsInHand)
}

/// At least `n` objects in `set`: cards of the controller's own graveyard, hand or library, cards in exile
/// or permanents.
pub(super) fn counted(set: &ObjSet, n: u8) -> Result<StaticCond, Refusal> {
    match own_cards(set) {
        Some((Zone::Graveyard, filter)) => {
            let filter = Box::new(filter);
            return Ok(StaticCond::YardAtLeast { filter, n });
        }
        Some((Zone::Library, Filter::Any)) => return Ok(StaticCond::LibraryAtLeast(n)),
        Some((Zone::Hand, Filter::Any)) => return Ok(StaticCond::HandAtLeast(n)),
        _ => {}
    }
    // CR 607.2a: "three or more cards exiled with this creature".
    if let Some(link) = linked(set) {
        return Ok(StaticCond::LinkedAtLeast { link, n });
    }
    // CR 406.1: a number of cards in exile, of any kind or of one that a filter names.
    if let Some(filter) = in_exile(set) {
        let filter = Box::new(filter);
        return Ok(StaticCond::ExileAtLeast { filter, n });
    }
    match set {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => permanents(filter, n),
        _ => Err(shape("static count")),
    }
}

/// "Two or more unlocked doors among Rooms you control" (CR 709.5, 611.3a), read as
/// [`doors_of`](super::super::filter::doors_of) reads the number.
pub(super) fn doors(c: &Value) -> Option<Result<StaticCond, Refusal>> {
    let (left, t) = (args(c).get("left")?, args(c).get("test")?);
    let rooms = super::super::filter::doors_of(args(left))?;
    let is = kind(c) == Some("Compare") && kind(left) == Some("CountObjects");
    is.then(|| {
        let least = (kind(t) == Some("Compare"))
            .then(|| args(t))
            .ok_or_else(|| shape("static doors"))?;
        let val = least.get("value").unwrap_or(&Value::Null);
        let n = (kind(val) == Some("Constant"))
            .then(|| args(val).int())
            .flatten();
        let n = n.and_then(|n| u8::try_from(n).ok()).filter(|n| *n < 128);
        let set = super::super::filter::set(rooms)?;
        match (set, least.get("comparison").and_then(Value::str), n) {
            (
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter,
                },
                Some("GreaterOrEqual"),
                Some(n),
            ) => Ok(StaticCond::DoorsAmong {
                filter: Box::new(filter),
                n,
            }),
            _ => Err(shape("static doors")),
        }
    })
}

/// At least `n` counters of any kind on permanents of a kind, all together (CR 122.1). The filter asks
/// for a counter, so what the condition reads of a permanent is said by it.
fn counters_among(set: &ObjSet, n: u8) -> Result<StaticCond, Refusal> {
    let one = Filter::Counters {
        kind: gx_ir::effect::Counter::EachKind,
        cmp: Cmp::Ge,
        value: Num::Fixed(1),
    };
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err(shape("static counters"));
    };
    match permanents(&and(filter.clone(), one), n)? {
        StaticCond::ControlsWhere { filter, n } => Ok(StaticCond::CountersAmong { filter, n }),
        _ => Err(shape("static counters")),
    }
}

/// At least `n` different kinds of counters among permanents of a kind (CR 122.1, 611.3a). The
/// filter asks for a counter, as [`counters_among`] does, so the walk reads counters and the gate
/// filter says what is counted.
fn counter_kinds_among(filter: &Filter, n: u8) -> Result<StaticCond, Refusal> {
    let one = Filter::Counters {
        kind: gx_ir::effect::Counter::EachKind,
        cmp: Cmp::Ge,
        value: Num::Fixed(1),
    };
    match permanents(&and(filter.clone(), one), n)? {
        StaticCond::ControlsWhere { filter, n } => Ok(StaticCond::CounterKindsAmong { filter, n }),
        _ => Err(shape("static counter kinds")),
    }
}

/// At least `n` permanents that pass `f`: the ones the controller controls when `f` names them
/// (CR 109.4), else whoever controls them (CR 109.2).
fn permanents(f: &Filter, n: u8) -> Result<StaticCond, Refusal> {
    let you = Filter::Controller(Relation::You);
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let all = leaves.len();
    leaves.retain(|x| *x != you);
    let yours = leaves.len() < all;
    leaves.retain(|x| !matches!(x, Filter::Permanent | Filter::Any));
    if !yours {
        if leaves.contains(&Filter::Controller(Relation::ChosenPlayer)) {
            return Ok(StaticCond::ControlsWhere {
                filter: Box::new(and(Filter::Permanent, f.clone())),
                n,
            });
        }
        return anyones(f.clone(), n).ok_or_else(|| shape("static count"));
    }
    if let Some(t) = one_type(&leaves) {
        return Ok(StaticCond::ControlsAtLeast(t, n));
    }
    // CR 903.3: a commander you own.
    let commander = [Filter::Commander, Filter::Owner(Relation::You)];
    if n == 1 && leaves.len() == 2 && commander.iter().all(|x| leaves.contains(x)) {
        return Ok(StaticCond::ControlsCommander);
    }
    let f = match leaves.len() {
        0 => return Err(shape("static count")),
        1 => leaves.remove(0),
        _ => Filter::AllOf(leaves),
    };
    Ok(StaticCond::ControlsWhere {
        filter: Box::new(and(and(Filter::Permanent, f), you)),
        n,
    })
}

/// The parts of `f` that must all hold, an `AllOf` inside another opened too, into `out`.
fn flatten(f: &Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::AllOf(v) => v.iter().for_each(|x| flatten(x, out)),
        f => out.push(f.clone()),
    }
}

/// The one card type `leaves` name, "other" beside it only when the source is not of that type,
/// so that it leaves nothing out (CR 611.3a).
fn one_type(leaves: &[Filter]) -> Option<CardType> {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    match leaves {
        [Filter::Type(t)] => Some(*t),
        [Filter::Type(t), x] | [x, Filter::Type(t)] if *x == other => {
            (!SELF_TYPES.with(|types| types.borrow().contains(t))).then_some(*t)
        }
        _ => None,
    }
}

/// A condition that an opponent (or any player) controls a matching object (CR 611.3a,
/// 109.4, 102.1): an `ExistsPlayer` over all players or the controller's
/// opponents whose bound player controls at least one permanent of a filter
/// becomes one `StaticCond::ControlsWhere` over the battlefield, with an
/// opponent controller part for opponents and either controller for all
/// players. `None` when `c` is no such reading (the caller keeps its own
/// refusal). At least two must share one controller, which one count cannot
/// say, so only one is read; a filter that names a controller of its own is
/// refused too.
pub(super) fn exists_controls(c: &Value) -> Option<StaticCond> {
    let a = args(c);
    let players = a.get("players")?;
    let opponents = match kind(players) {
        Some("All") => false,
        Some("OpponentsOf") if kind(args(players)) == Some("AbilityController") => true,
        _ => return None,
    };
    let b = a.get("binding")?.int()?;
    let v = crate::lower::flow::controls(a.get("condition")?)?;
    if kind(v.player) != Some("Bound") || args(v.player).int() != Some(b) || v.minimum != 1 {
        return None;
    }
    if !opponents {
        return anyones(filter(v.filter).ok()?, 1);
    }
    let f = filter(v.filter).ok().filter(|f| !names_controller(f))?;
    let theirs = Filter::Controller(Relation::Opponent);
    Some(StaticCond::ControlsWhere {
        filter: Box::new(and(and(Filter::Permanent, f), theirs)),
        n: 1,
    })
}

/// The gate over the permanents that pass `f`, whoever controls them, at least `n` of them (CR
/// 611.3a, 109.2). `None` for a filter that names a controller.
fn anyones(f: Filter, n: u8) -> Option<StaticCond> {
    if names_controller(&f) {
        return None;
    }
    let who = Filter::AnyOf(vec![
        Filter::Controller(Relation::You),
        Filter::Controller(Relation::Opponent),
    ]);
    Some(StaticCond::ControlsWhere {
        filter: Box::new(and(and(Filter::Permanent, f), who)),
        n,
    })
}

/// "During turns other than yours" (CR 102.1, 500.1, 611.3a): an `ExistsPlayer`
/// over the other players, or the opponents, whose bound player is the active
/// player. Some other player is active exactly when the static's controller is
/// not, so it is the negation of the "during your turn" gate and no gate of its
/// own. `None` when `c` is no such reading.
pub(super) fn other_turn(c: &Value) -> Option<StaticCond> {
    let a = args(c);
    let players = a.get("players")?;
    if !matches!(kind(players), Some("OthersThan" | "OpponentsOf"))
        || kind(args(players)) != Some("AbilityController")
    {
        return None;
    }
    let b = a.get("binding")?.int()?;
    let active = a.get("condition")?;
    let bound = kind(active) == Some("PlayerIsActive")
        && kind(args(active)) == Some("Bound")
        && args(args(active)).int() == Some(b);
    bound.then(|| StaticCond::Not(Box::new(StaticCond::DuringYourTurn)))
}

/// `f` without the "you control" beside it, which the reader of the filter supplies.
pub(super) fn unowned(f: &Filter) -> Filter {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    leaves.retain(|x| *x != Filter::Controller(Relation::You));
    Filter::AllOf(leaves)
}

/// Whether `f` names a controller or an owner anywhere.
fn names_controller(f: &Filter) -> bool {
    match f {
        Filter::Controller(_) | Filter::Owner(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(names_controller),
        Filter::Not(x) => names_controller(x),
        _ => false,
    }
}
