//! `gx-front::lower::library::look`: pattern-matching look-take, reveal-until
//! and post-search reveal instruction chains (CR 701.20a, 701.20e, 401.4).
//!
//! Each of the 16 parser kinds in [`CHAIN_KINDS`] lowers only inside a matched
//! chain and stays out of `super::KINDS`, so any other arrangement keeps its
//! refusal kinds in `lower::judge`.
//!
//! | Chain | Lowers to | CR |
//! |---|---|---|
//! | `LookAt(Take(n, Top, your library))` + optional (`ChooseObjects(UpTo k, [Matching] Observed)` + optional `Reveal(Selected)` + `Move(Selected -> Hand\|Battlefield)`) + `ReorderLibrary(Random, Bottom, Difference\|Observed)` | `Library::LookTake` | 701.20e, 701.20a, 401.4 |
//! | `RevealUntil(count 1, at_most null, filter, you)` + `Move(Matching(filter, Observed) -> Hand\|Battlefield)` + `ReorderLibrary(Random, Bottom, Difference)` | `Library::RevealUntil` | 701.20a, 401.4 |
//! | `Reveal(Selected(i))` after the most recent `Search` with result `i` | `Library::RevealFound(0)` | 701.20a |
//! | `ChooseObjects(k, Selected(i))` by you into `r` + `Move(Selected(r))` + `Move(Selected(i)\|Unselected(r))`, `i` the most recent `Search` | `Library::SplitFound` | 701.23a, 608.2d, 400.6 |
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::filter;
use super::super::lanes::m1_thisway::with;
use super::super::lanes::token_attacking::defender_or_walker;
use super::super::{Refusal, args, empty, kind, null, shape};
use super::{bf_tapped, field, plain};
use crate::json::Value;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value as Amount;
use std::collections::BTreeSet;

/// Parser kinds lowered only inside a matched chain (never added to `KINDS`).
pub(crate) const CHAIN_KINDS: &[&str] = &[
    "Operation::LookAt",
    "ObjectSet::Take",
    "Operation::ChooseObjects",
    "SelectionConstraint::CanMoveTo",
    "Operation::RevealUntil",
    "ObjectSet::Observed",
    "ObjectSet::Difference",
    "ObjectSet::Matching",
    "ObjectSet::Transition",
    "ObjectPhase::Before",
    "ObjectSet::InZone",
    "Operation::ReorderLibrary",
    "CardOrder::Random",
    "SequenceEnd::Bottom",
    "SequenceEnd::Top",
    "Operation::Reveal",
];

/// Whether an ability's collected kinds touch any chain-only kind.
pub(crate) fn has_chain_kind(kinds: &BTreeSet<String>) -> bool {
    CHAIN_KINDS.iter().any(|k| kinds.contains(*k))
}

/// Structural match of a chain at an instruction slice offset.
enum Match<'a> {
    LookTake {
        consumed: usize,
        n: i32,
        pick: Option<&'a Value>,
        upto: u8,
        reveal: bool,
        to: Dest,
        tapped: bool,
        can_move_battlefield: bool,
    },
    RevealUntil {
        consumed: usize,
        filter: &'a Value,
        /// The move's filter, matched equal to `filter`.
        kept: &'a Value,
        to: Dest,
        tapped: bool,
    },
    RevealFound {
        into: u8,
    },
    RevealFoundStale,
    SplitFound {
        take: u8,
        /// The move of the chosen cards, and that of the others.
        moves: [&'a Value; 2],
        /// The search's result.
        found: u8,
    },
}

pub(super) fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let res = a.get("result").and_then(Value::int);
    let op = field(a, "operation");
    Some((res, kind(op)?, args(op)))
}

pub(super) fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

pub(super) fn const_i64(v: &Value) -> Option<i64> {
    (kind(v) == Some("Constant"))
        .then(|| args(v).int())
        .flatten()
}

fn unwrap_in_library(v: &Value) -> &Value {
    if kind(v) == Some("InZone") && field(args(v), "zone").str() == Some("Library") {
        field(args(v), "objects")
    } else {
        v
    }
}

fn is_observed(v: &Value, id: i64) -> bool {
    let inner = unwrap_in_library(v);
    kind(inner) == Some("Observed") && args(inner).int() == Some(id)
}

pub(super) fn selected_id(v: &Value) -> Option<i64> {
    (kind(v) == Some("Selected"))
        .then(|| args(v).int())
        .flatten()
}

fn is_your_library(v: &Value) -> bool {
    if kind(v) != Some("Zone") {
        return false;
    }
    let a = args(v);
    if !matches!(field(a, "kind").str(), Some("Card" | "Any"))
        || kind(field(a, "filter")) != Some("Any")
    {
        return false;
    }
    let Some(p) = field(a, "scope").get("Players") else {
        return false;
    };
    let ps = field(p, "players");
    field(p, "zone").str() == Some("Library") && kind(ps) == Some("One") && is_you(args(ps))
}

/// Destination a look-take or reveal-until chain may move a card to: hand or
/// battlefield (plain arrival, under your control or its owner's).
pub(super) fn move_dest(d: &Value) -> Option<(Dest, bool)> {
    if let Some(h) = d.get("OwnersHand") {
        return plain(h).then_some((Dest::Zone(Destination::Hand), false));
    }
    let b = d.get("Battlefield")?;
    if attacks_event_player(b) {
        return Some((Dest::BattlefieldAttacking, true));
    }
    let tapped = bf_tapped(b).ok()?;
    let c = field(b, "controller");
    let ctl_ok = c.str() == Some("Owner") || c.get("Player").is_some_and(is_you);
    ctl_ok.then_some((Dest::Battlefield, tapped))
}

/// Whether the battlefield arrival `b` is "tapped and attacking" the player the
/// event names, under your control, with no counters (CR 508.4, 508.3a).
fn attacks_event_player(b: &Value) -> bool {
    let arr = field(b, "arrival");
    let one = matches!(arr.get("states").and_then(Value::arr), Some([s])
    if s.get("Attacking").is_some_and(|a| {
        matches!(defender_or_walker(a), Ok((Some(PlayerRef::EventSubject), false)))
    }));
    one && null(arr.get("controller"))
        && empty(arr.get("counters"))
        && matches!(arr.get("tapped"), Some(Value::Bool(true)))
        && field(b, "controller").get("Player").is_some_and(is_you)
}

pub(super) fn is_random_bottom(a: &Value) -> bool {
    is_you(field(a, "chooser"))
        && is_you(field(a, "library_owner"))
        && field(a, "order").str() == Some("Random")
        && field(a, "end").str() == Some("Bottom")
}

pub(super) fn is_moved_ref(v: &Value, move_res: i64, pick_res: Option<i64>) -> bool {
    let is_trans = |x: &Value| {
        kind(x) == Some("Transition")
            && field(args(x), "phase").str() == Some("Before")
            && field(args(x), "result").int() == Some(move_res)
    };
    if is_trans(v) {
        return true;
    }
    if kind(v) == Some("Union")
        && let Some([one]) = args(v).arr()
        && (is_trans(one) || pick_res.is_some_and(|p| selected_id(one) == Some(p)))
    {
        return true;
    }
    pick_res.is_some_and(|p| selected_id(v) == Some(p))
}

pub(super) fn is_random_bottom_diff(
    a: &Value,
    look_res: i64,
    move_res: i64,
    pick_res: Option<i64>,
) -> bool {
    if !is_random_bottom(a) {
        return false;
    }
    let obj = unwrap_in_library(field(a, "objects"));
    if kind(obj) != Some("Difference") {
        return false;
    }
    let da = args(obj);
    is_observed(field(da, "objects"), look_res)
        && is_moved_ref(field(da, "excluding"), move_res, pick_res)
}

/// Parses `LookAt` of a constant `Take` from the top of your library.
fn match_look_head(inst: &Value) -> Option<(i64, i32)> {
    let (Some(look_res), "LookAt", la) = effect_op(inst)? else {
        return None;
    };
    if !is_you(field(la, "player")) {
        return None;
    }
    let take = field(la, "objects");
    if kind(take) != Some("Take") {
        return None;
    }
    let ta = args(take);
    if field(ta, "from").str() != Some("Top") || !is_your_library(field(ta, "objects")) {
        return None;
    }
    let n = i32::try_from(const_i64(field(ta, "count"))?).ok()?;
    Some((look_res, n))
}

/// Parses `ChooseObjects` of `UpTo` a constant from `Observed(look_res)`.
fn match_choose(inst: &Value, look_res: i64) -> Option<(i64, u8, Option<&Value>, &Value)> {
    let (Some(pick_res), "ChooseObjects", ca) = effect_op(inst)? else {
        return None;
    };
    if !is_you(field(ca, "player")) {
        return None;
    }
    let upto = u8::try_from(const_i64(field(ca, "count").get("UpTo")?)?)
        .ok()
        .filter(|&k| k > 0)?;
    let objs = field(ca, "objects");
    let pick = if kind(objs) == Some("Matching") {
        let ma = args(objs);
        if !is_observed(field(ma, "objects"), look_res) {
            return None;
        }
        Some(field(ma, "filter"))
    } else if is_observed(objs, look_res) {
        None
    } else {
        return None;
    };
    Some((pick_res, upto, pick, field(ca, "constraints")))
}

/// Whether a look-take chain of this module starts at `at`: the reader of
/// `look_read` leaves it to this module's lowering, op for op. A chain a
/// later instruction reads the take of (a test that no card went to the hand,
/// CR 608.2c) is `look_read`'s: its effect answers for the take.
pub(super) fn is_look_take(ins: &[Value], at: usize) -> bool {
    match match_look_take(ins, at) {
        Some(Match::LookTake { consumed, .. }) => {
            let r = at.checked_add(consumed).and_then(|end| {
                let (Some(r), "Move", _) = effect_op(ins.get(end.checked_sub(2)?)?)? else {
                    return None;
                };
                Some((r, end))
            });
            !r.is_some_and(|(r, end)| ins[end..].iter().any(|i| reads_take(i, r)))
        }
        other => other.is_some(),
    }
}

/// Whether `v` holds `Transition { Before, result: r }` anywhere.
fn reads_take(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Transition")
                && field(args(v), "phase").str() == Some("Before")
                && field(args(v), "result").int() == Some(r))
                || m.iter().any(|(_, x)| reads_take(x, r))
        }
        Value::Arr(xs) => xs.iter().any(|x| reads_take(x, r)),
        _ => false,
    }
}

fn match_look_take<'a>(ins: &'a [Value], at: usize) -> Option<Match<'a>> {
    let (look_res, n) = match_look_head(ins.get(at)?)?;
    let next = ins.get(at + 1)?;
    if let Some((_, "ReorderLibrary", ra)) = effect_op(next)
        && is_random_bottom(ra)
        && is_observed(field(ra, "objects"), look_res)
    {
        return Some(Match::LookTake {
            consumed: 2,
            n,
            pick: None,
            upto: 0,
            reveal: false,
            to: Dest::Zone(Destination::Hand),
            tapped: false,
            can_move_battlefield: false,
        });
    }
    let (pick_res, upto, pick, constraints) = match_choose(next, look_res)?;
    let (reveal, mv_idx) = match effect_op(ins.get(at + 2)?) {
        Some((_, "Reveal", ra)) if selected_id(field(ra, "objects")) == Some(pick_res) => {
            (true, at + 3)
        }
        _ => (false, at + 2),
    };
    let (Some(move_res), "Move", ma) = effect_op(ins.get(mv_idx)?)? else {
        return None;
    };
    if !empty(ma.get("qualifiers")) || selected_id(field(ma, "objects")) != Some(pick_res) {
        return None;
    }
    let since = crate::fields::mark();
    let dest = field(ma, "destination");
    let (to, tapped) = move_dest(dest)?;
    // CR 608.2d: the constraint names the take's own place, or the chain refuses. It then takes
    // no card off the offer when that place is a hand, a graveyard or exile: any card of a
    // library can go there. Only the battlefield turns some away (CR 304.4, 307.4).
    if !super::look_read::allows(constraints, dest, since) {
        return None;
    }
    let can_move_battlefield = constraints.arr().is_some_and(|c| !c.is_empty())
        && matches!(to, Dest::Battlefield | Dest::BattlefieldAttacking);
    let (_, "ReorderLibrary", ra) = effect_op(ins.get(mv_idx + 1)?)? else {
        return None;
    };
    if !is_random_bottom_diff(ra, look_res, move_res, Some(pick_res)) {
        return None;
    }
    Some(Match::LookTake {
        consumed: mv_idx + 2 - at,
        n,
        pick,
        upto,
        reveal,
        to,
        tapped,
        can_move_battlefield,
    })
}

/// Whether a reveal until one card, its move and the rest under the library in a random order
/// start at `ins[at]`: a chain read here whole, when nothing after it names the cards.
pub(crate) fn is_reveal_until(ins: &[Value], at: usize) -> bool {
    match_reveal_until(ins, at).is_some()
}

fn match_reveal_until<'a>(ins: &'a [Value], at: usize) -> Option<Match<'a>> {
    let (Some(rev_res), "RevealUntil", rua) = effect_op(ins.get(at)?)? else {
        return None;
    };
    if !is_you(field(rua, "library"))
        || const_i64(field(rua, "count")) != Some(1)
        || !null(rua.get("at_most"))
    {
        return None;
    }
    let flt = field(rua, "filter");
    let (Some(move_res), "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    if !empty(ma.get("qualifiers")) {
        return None;
    }
    let mo = field(ma, "objects");
    let kept = field(args(mo), "filter");
    if kind(mo) != Some("Matching")
        || !is_observed(field(args(mo), "objects"), rev_res)
        || kept != flt
    {
        return None;
    }
    let (to, tapped) = move_dest(field(ma, "destination"))?;
    let (_, "ReorderLibrary", ra) = effect_op(ins.get(at + 2)?)? else {
        return None;
    };
    if !is_random_bottom_diff(ra, rev_res, move_res, None) {
        return None;
    }
    Some(Match::RevealUntil {
        consumed: 3,
        filter: flt,
        kept,
        to,
        tapped,
    })
}

fn match_reveal_found<'a>(ins: &'a [Value], at: usize, searched: &[u8]) -> Option<Match<'a>> {
    let (_, "Reveal", ra) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let id = u8::try_from(selected_id(field(ra, "objects"))?).ok()?;
    if searched.last() == Some(&id) {
        Some(Match::RevealFound { into: 0 })
    } else if searched.contains(&id) {
        Some(Match::RevealFoundStale)
    } else {
        None
    }
}

fn is_permanent_type(t: CardType) -> bool {
    matches!(
        t,
        CardType::Artifact
            | CardType::Battle
            | CardType::Creature
            | CardType::Enchantment
            | CardType::Land
            | CardType::Planeswalker
    )
}

fn implies_permanent_type(f: &Filter) -> bool {
    match f {
        Filter::Type(t) => is_permanent_type(*t),
        Filter::AllOf(xs) => xs.iter().any(implies_permanent_type),
        Filter::AnyOf(xs) => !xs.is_empty() && xs.iter().all(implies_permanent_type),
        _ => false,
    }
}

fn permanent_card_filter() -> Filter {
    Filter::AnyOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Battle),
        Filter::Type(CardType::Creature),
        Filter::Type(CardType::Enchantment),
        Filter::Type(CardType::Land),
        Filter::Type(CardType::Planeswalker),
    ])
}

pub(crate) fn restrict_to_permanent(pick: Filter) -> Filter {
    if implies_permanent_type(&pick) {
        pick
    } else if pick == Filter::Any {
        permanent_card_filter()
    } else {
        Filter::AllOf(vec![pick, permanent_card_filter()])
    }
}

/// `set` with its cards restricted to permanent cards (CR 608.2d, 304.4, 307.4).
pub(crate) fn permanent_cards(set: ObjSet) -> ObjSet {
    match set {
        ObjSet::Zone {
            zone,
            players,
            filter,
        } => ObjSet::Zone {
            zone,
            players,
            filter: restrict_to_permanent(filter),
        },
        ObjSet::Union(arms) => ObjSet::Union(arms.into_iter().map(permanent_cards).collect()),
        ObjSet::Moved(i) => ObjSet::MovedWhere(i, Box::new(restrict_to_permanent(Filter::Any))),
        ObjSet::MovedWhere(i, f) => ObjSet::MovedWhere(i, Box::new(restrict_to_permanent(*f))),
        other => other,
    }
}

fn match_at<'a>(
    ins: &'a [Value],
    at: usize,
    searched: &[u8],
    live: &dyn Fn(u8) -> bool,
) -> Option<Match<'a>> {
    match_look_take(ins, at)
        .or_else(|| match_reveal_until(ins, at))
        .or_else(|| match_reveal_found(ins, at, searched))
        .or_else(|| match_split_found(ins, at, live))
}

/// The controller's choice of a set number of the cards a `live` search found, the move of the
/// chosen and the move of the others (CR 608.2d, 701.23a).
fn match_split_found<'a>(
    ins: &'a [Value],
    at: usize,
    live: &dyn Fn(u8) -> bool,
) -> Option<Match<'a>> {
    let (Some(chosen), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let found = selected_id(field(ca, "objects"))?;
    let into = u8::try_from(found).ok().filter(|f| live(*f))?;
    let count = field(ca, "count");
    let count = count.get("AsManyAsCan").or_else(|| count.get("Exactly"))?;
    let mv = |i: usize| match effect_op(ins.get(i)?)? {
        (_, "Move", a) if empty(a.get("qualifiers")) => Some(a),
        _ => None,
    };
    let (first, second) = (mv(at + 1)?, mv(at + 2)?);
    let rest = field(second, "objects");
    let others = selected_id(rest) == Some(found)
        || (kind(rest) == Some("Unselected") && args(rest).int() == Some(chosen));
    (chosen != found
        && is_you(field(ca, "player"))
        && empty(ca.get("constraints"))
        && selected_id(field(first, "objects")) == Some(chosen)
        && others)
        .then_some(Match::SplitFound {
            take: u8::try_from(const_i64(count)?).ok()?,
            moves: [first, second],
            found: into,
        })
}

/// [`Match::SplitFound`]'s instruction: each move is lowered as the family lowers a move of the
/// found cards, so a destination that one does not put into is refused.
fn split_found(take: u8, moves: [&Value; 2], found: u8) -> Result<Library, Refusal> {
    let cards = Value::Obj(vec![
        ("kind".to_owned(), Value::Str("Selected".to_owned())),
        ("args".to_owned(), Value::Int(i64::from(found))),
    ]);
    let put = |a: &Value| {
        let since = crate::fields::mark();
        let of = with(a, "objects", cards.clone());
        let lowered = super::effect("Move", &of);
        crate::fields::read_rewritten(since, a, &of);
        match lowered {
            Some(Ok(Effect::Library(l))) => match *l {
                Library::Put {
                    from: Chosen::Selected(0),
                    to,
                    tapped,
                    controller,
                } => Ok((to, tapped, controller)),
                _ => Err(shape("split found destination")),
            },
            Some(Err(e)) => Err(e),
            _ => Err(shape("split found destination")),
        }
    };
    let (to, tapped, controller) = put(moves[0])?;
    let (rest, false, _) = put(moves[1])? else {
        return Err(shape("split found rest"));
    };
    Ok(Library::SplitFound {
        take,
        to,
        tapped,
        controller,
        rest,
    })
}

/// Records a `Search` instruction's result id for later `RevealFound` matching.
pub(crate) fn note_search(inst: &Value, searched: &mut Vec<u8>) {
    if let Some((Some(res), "Search", _)) = effect_op(inst)
        && let Ok(id) = u8::try_from(res)
    {
        searched.push(id);
    }
}

/// Lowers a look-take, reveal-until or post-search reveal chain starting at
/// `ins[at]`, returning `(consumed, effect)`.
pub(crate) fn lower_at(
    ins: &[Value],
    at: usize,
    searched: &[u8],
) -> Option<(usize, Result<Effect, Refusal>)> {
    let m = match_at(ins, at, searched, &super::live_search)?;
    let (consumed, lib) = match m {
        Match::LookTake {
            consumed,
            n,
            pick,
            upto,
            reveal,
            to,
            tapped,
            can_move_battlefield,
        } => {
            let pick = pick.map_or(Ok(Filter::Any), filter).map(|p| {
                if can_move_battlefield {
                    restrict_to_permanent(p)
                } else {
                    p
                }
            });
            (
                consumed,
                pick.map(|pick| Library::LookTake {
                    player: PlayerRef::You,
                    n: Amount::Fixed(n),
                    pick,
                    upto,
                    reveal,
                    to,
                    tapped,
                }),
            )
        }
        Match::RevealUntil {
            consumed,
            filter: flt,
            kept,
            to,
            tapped,
        } => {
            let since = crate::fields::mark();
            let f = filter(flt);
            // CR 701.20a: the card put away is the one revealed, its filter
            // matched equal to the reveal's, so what the reveal's read is read.
            crate::fields::read_rewritten(since, kept, flt);
            let lib = f.map(|filter| Library::RevealUntil {
                player: PlayerRef::You,
                filter,
                to,
                tapped,
            });
            (consumed, lib)
        }
        Match::RevealFound { into } => (1, Ok(Library::RevealFound(into))),
        Match::RevealFoundStale => (1, Err(shape("reveal earlier search"))),
        Match::SplitFound { take, moves, found } => (3, split_found(take, moves, found)),
    };
    Some((consumed, lib.map(|l| Effect::Library(Box::new(l)))))
}

/// Replaces matched chain instructions inside an `instructions` array with
/// nothing and collects their inner `ObjectFilter` nodes so `judge` still
/// checks those filters for unlowered kinds.
///
/// `outer` holds the results of the searches walked before this list, in the lists around it.
fn scrub_instructions<'a>(
    ins: &'a [Value],
    outer: &[u8],
    filters: &mut Vec<&'a Value>,
) -> Option<Vec<Value>> {
    let mut out = Vec::with_capacity(ins.len());
    let mut searched = Vec::new();
    let mut changed = false;
    let mut i = 0;
    while i < ins.len() {
        let live = |r| searched.last().or(outer.last()) == Some(&r);
        if let Some(m) = match_at(ins, i, &searched, &live) {
            changed = true;
            match m {
                Match::LookTake { consumed, pick, .. } => {
                    if let Some(f) = pick {
                        filters.push(f);
                    }
                    i += consumed;
                }
                Match::RevealUntil {
                    consumed, filter, ..
                } => {
                    filters.push(filter);
                    i += consumed;
                }
                Match::RevealFound { .. } | Match::RevealFoundStale => i += 1,
                Match::SplitFound { .. } => i += 3,
            }
            continue;
        }
        note_search(&ins[i], &mut searched);
        let around = [outer, &searched].concat();
        if let Some(v) = scrub_value(&ins[i], &around, filters) {
            changed = true;
            out.push(v);
        } else {
            out.push(ins[i].clone());
        }
        i += 1;
    }
    changed.then_some(out)
}

fn scrub_value<'a>(v: &'a Value, outer: &[u8], filters: &mut Vec<&'a Value>) -> Option<Value> {
    match v {
        Value::Obj(entries) => {
            let mut out = Vec::with_capacity(entries.len());
            let mut changed = false;
            for (k, val) in entries {
                let next = if k == "instructions"
                    && let Some(ins) = val.arr()
                {
                    scrub_instructions(ins, outer, filters).map(Value::Arr)
                } else {
                    scrub_value(val, outer, filters)
                };
                if let Some(nv) = next {
                    changed = true;
                    out.push((k.clone(), nv));
                } else {
                    out.push((k.clone(), val.clone()));
                }
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(items) => {
            let mut out = Vec::with_capacity(items.len());
            let mut changed = false;
            for item in items {
                if let Some(nv) = scrub_value(item, outer, filters) {
                    changed = true;
                    out.push(nv);
                } else {
                    out.push(item.clone());
                }
            }
            changed.then_some(Value::Arr(out))
        }
        _ => None,
    }
}

/// Returns a copy of ability `a` with every matched look-take, reveal-until
/// and post-search reveal chain removed, alongside each matched chain's
/// `ObjectFilter` nodes so `judge` still validates those filters' kinds.
pub(crate) fn scrub_ability(a: &Value) -> Option<(Value, Vec<&Value>)> {
    let mut filters = Vec::new();
    let scrubbed = scrub_value(a, &[], &mut filters)?;
    Some((scrubbed, filters))
}
