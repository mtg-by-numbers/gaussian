//! `gx-front::lower::results`: what an earlier instruction of the same body did, read by a later one
//! (CR 608.2c): the effect index of the instruction, and the objects it moved, named by its result or
//! by a word for its action.
//!
//! | Parser kind | Earlier instruction | IR | CR |
//! |---|---|---|---|
//! | `Recorded(r)`, bare or in a `Matching { filter, .. }` | a mill or a discard | `ObjSet::Moved(i)`, `ObjSet::MovedWhere(i, filter)` | 608.2c, 701.17a, 701.9a |
//! | `Recorded(r)`, counted | a move to exile | `ObjSet::Moved(i)` | 608.2c, 406.1 |
//! | `MovedBy { player: AbilityController, result: r }`, counted | a discard | `ObjSet::MovedWhere(i, owned by you)` | 701.9a, 109.5 |
//! | `MovedBy { player: Bound(b), result: r }`, counted | a discard, or a move of hands' or graveyards' cards, also as the one step of a loop over the players | `ObjSet::MovedWhere(i, owned by b)` | 608.2c, 108.3 |
//! | the same, or of the controller, also in a `Matching { filter, .. }` | a sacrifice | `ObjSet::MovedBefore(i, controlled by b, and the filter)` | 608.2c, 608.2h |
//! | `Difference { S, One(Recorded { by: null, result: r }) }` | a sacrifice by each player | `ObjSet::Without(S, MovedBefore(i, controlled by you))` | 608.2c, 608.2h |
//! | the same | a loop in which each player discards any number of cards | as of a discard | 608.2c, 608.2d |
//! | `DamagedBy(r)`, a test of a zone or of what a replacement of this turn hears | an instruction that deals damage | `ObjSet::MovedWhere(i, in the zone, and the tests)`: those it did deal damage to, which stay where they are | 120.3, 608.2c |
//! | `DamagedBy(r)` as players, or `CountPlayers` of them | the same | `Expr::Hurt(i, ..)`: a loop asks each player | 120.3, 608.2c |
//! | `Earlier { what: Milled }`, bare or in a `Matching` | the body's only mill | as `Recorded` | 608.2c |
//! | `Zone { z, InSet(any read above) and other tests }` | an instruction that moved objects to `z` | `ObjSet::MovedWhere(i, in z, whose, and the tests)` | 608.2c, 400.7j |
//! | the same with `Not(InSet(..))` | the same | `ObjSet::Without(the zone, the moved set)` | 608.2c |
//! | `ObjectMatches` of a destroy's, a sacrifice's or a return's `Result { phase: Before }` | that instruction | `Count(MovedWhere(i, filter)) >= 1`; for "dies", `filter` is "in a graveyard" | 608.2c, 608.2h, 700.4 |
//! | `Performed(r)` | a destroy, also the one step of a "may" | `Count(Moved(i))`: what was not destroyed did not move | 608.2c, 701.8b, 702.12b |
//! | `Expr::Earlier { what: Returned, measure: Count, by }` | a move to its owner's hand | the count of `ObjSet::Moved(i)`; by you, of `MovedWhere(i, owned by you)` | 608.2c, 108.3 |
//! | `Matching { f, InZone { MovedBy { player: Bound(b), result: r }, Exile } }` | an exile from the top of each player's library | `ObjSet::MovedWhere(i, owned by that player, and f)` | 608.2c, 108.3 |
//! | `PlayerTook { player: Bound(b), result: r }` | a discard, a sacrifice, or a card of their hand or graveyard put somewhere, one by each player of a loop | `Count(MovedBy { player: Bound(b) }) > 0`, read as above | 608.2c, 608.2d |
//! | `CountPlayers(Matching(PlayerTook { .. }))` | the same | `Count(Moved(i))`: one object a player | 608.2c |
//! | `Expr::Earlier { what: Milled, measure: Total(p) }` | the body's only mill, also one before it in the same arm of an "if" | `Expr::Sum(p, Moved(i))` | 608.2h |
//! | `Expr::Earlier { what: Exiled, measure: Of(p) }`, and `ObjectProperty` of that instruction's `Result` | an exile of one top card | `Expr::Sum(p, Moved(i))` | 608.2h, 400.7j |
//!
//! `m1_thisway` finds the reads and shifts their marks; it asks [`resolve`] first. The
//! instruction is found by its `result`, else by the word when exactly one instruction
//! before the read does that action; with two, or one inside a nested body, the read
//! refuses `shape:earlier ambiguous`. Any other reader of such an instruction refuses
//! `shape:earlier read`, a read for each looped player `shape:earlier per player`; a node
//! no instruction resolves keeps its kind's refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::lanes::Answer;
use crate::lower::lanes::m1_thisway::{self, EFFECT, Swap, with};
use crate::lower::players::word;
use crate::lower::total_word::raw;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet, Prop, Relation, Zone};
use gx_ir::value::Value as Num;

/// Effect index of the instruction ending `upto` after `before` when it lowers to one effect.
pub(in crate::lower) fn index(before: &[Value], upto: &[Value]) -> Result<Option<i64>, Refusal> {
    let n = start(before)?;
    (start(upto)? == n + 1)
        .then(|| i64::try_from(n).map_err(|_| shape("this way source")))
        .transpose()
}

/// Number of effects `before` lowers to. When one of them reads an earlier one itself, it is counted with that
/// read marked, as the whole body is (CR 608.2c).
pub(in crate::lower) fn start(before: &[Value]) -> Result<usize, Refusal> {
    let why = match instructions(before) {
        Ok(v) => return Ok(v.len()),
        Err(why) => why,
    };
    match m1_thisway::rewrite(before)? {
        Some(marked) => Ok(instructions(&marked)?.len()),
        None => Err(why),
    }
}

/// The instruction that an earlier result names.
pub(in crate::lower) struct Made<'a> {
    /// Its place in the list, or that of the instruction it is a part of.
    pub(in crate::lower) at: usize,
    pub(in crate::lower) op: &'a Value,
    pub(in crate::lower) place: Place,
}

/// Where a [`Made`] instruction stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::lower) enum Place {
    /// In the list itself.
    Alone,
    /// All that a "for each player" loop does: the loop is one effect.
    Loop,
    /// Among other instructions of an arm.
    Arm,
}

/// The instruction with result `r` in `ins`, at any depth but in no trigger's body: the one place
/// where an earlier step is looked for (CR 608.2c).
pub(in crate::lower) fn made(ins: &[Value], r: i64) -> Option<Made<'_>> {
    let (at, op) = ins
        .iter()
        .enumerate()
        .find_map(|(i, x)| Some((i, find(x, r)?)))?;
    let x = ins.get(at)?;
    let place = if kind(x) == Some("Effect") {
        Place::Alone
    } else if args(step(x)).get("result").and_then(Value::int) == Some(r) {
        Place::Loop
    } else {
        Place::Arm
    };
    Some(Made { at, op, place })
}

/// [`made`], when the instruction is one of the list itself.
pub(in crate::lower) fn alone(ins: &[Value], r: i64) -> Option<Made<'_>> {
    made(ins, r).filter(|m| m.place == Place::Alone)
}

/// The effect index of the instruction that `m` names in `ins`, when it is one effect: with the
/// choice before it when the two are one (CR 608.2d). `inside` is what a read in that same
/// instruction needs: how many instructions before it are a part of its effect.
pub(in crate::lower) fn effect_of(
    ins: &[Value],
    m: &Made<'_>,
    inside: Option<usize>,
) -> Result<Option<i64>, Refusal> {
    // A look-arrange chain collapses to one effect in `m1p_look`, so taking `&ins[..=m.at]`
    // would split the chain and assign a stale effect index; leave it for `m1p_look` + `kept`.
    if (0..m.at).any(|k| {
        matches!(
            super::library::look_read::read(ins, k),
            Some((used, Ok(_))) if k + used > m.at
        )
    }) {
        return Ok(None);
    }
    let upto = &ins[..=m.at];
    // A choice among cards just shown lowers from the copy `shown_set` marks. Where that makes none,
    // the cards are marked already, and the reader that marked them names what was moved.
    // A RevealUntil prefix not taken by `library::look` also lowers through `shown_set` when it marks it.
    let copy = if upto.iter().any(shown_choice) {
        match super::lanes::shown_set::marked_copy(upto) {
            None => return Ok(None),
            copy => copy,
        }
    } else if upto.iter().any(shown_reveal_until) {
        super::lanes::shown_set::marked_copy(upto)
    } else {
        None
    };
    let upto = copy.as_deref().unwrap_or(upto);
    if let Some(lead) = inside {
        let n = start(&upto[..m.at.saturating_sub(lead)])?;
        return i64::try_from(n)
            .map(Some)
            .map_err(|_| shape("this way source"));
    }
    // Where the choice and what is done with it are two effects, `pick_set` names what was kept.
    let from = m.at - usize::from(super::lanes::m1_t12::chose(ins, m.at));
    match index(&upto[..from], upto)? {
        None if m.place != Place::Alone => step_of_picks(upto, m),
        at => Ok(at),
    }
}

/// The effect index of `m`, done with what each player of the loop that ends `upto` picked: the loop is one
/// pick for them all and then each such step once (`pick_set`, CR 101.4).
fn step_of_picks(upto: &[Value], m: &Made<'_>) -> Result<Option<i64>, Refusal> {
    let steps = super::lanes::pick_set::each_picks_then_acts(&upto[m.at]).unwrap_or_default();
    let is = |x: &Value| args(x).get("operation") == Some(m.op);
    let Some(k) = steps.iter().position(is) else {
        return Ok(None);
    };
    let n = start(&upto[..m.at])?;
    (start(upto)? == n + steps.len())
        .then(|| i64::try_from(n + k).map_err(|_| shape("this way source")))
        .transpose()
}

/// The instruction before `j` with result `r`, when its operation is one of `kinds` and it is one
/// effect: the effect's index and the operation's members.
pub(in crate::lower) fn mover<'a>(
    ins: &'a [Value],
    j: usize,
    r: i64,
    kinds: &[&str],
) -> Result<Option<(i64, &'a Value)>, Refusal> {
    let whole = made(&ins[..j], r).filter(|m| m.place != Place::Arm);
    // CR 608.2d: a `WithSelections` lowers to its pick step(s) followed by its action; the action's
    // effect is the last one of the instruction.
    if let Some(m) = whole
        .as_ref()
        .filter(|m| kind(m.op) == Some("WithSelections"))
        && let Some(act) = raw(args(m.op), "action")
        && kind(act).is_some_and(|k| kinds.contains(&k))
    {
        if m1_thisway::paired(kinds, args(act)) {
            return Ok(None);
        }
        // A choice among cards just shown lowers from the copy `shown_set` marks.
        let shown = |x: &[Value], why| {
            super::lanes::shown_set::marked_copy(x).map_or(Err(why), |c| start(&c))
        };
        let count = |x: &[Value]| start(x).or_else(|why| shown(x, why));
        let at = count(&ins[..=m.at])?.checked_sub(1);
        let more = at.is_some_and(|at| at > count(&ins[..m.at]).unwrap_or(usize::MAX));
        return match at.filter(|_| more) {
            Some(at) => Ok(Some((
                i64::try_from(at).map_err(|_| shape("this way source"))?,
                args(act),
            ))),
            None => Ok(None),
        };
    }
    let Some(m) = whole.filter(|m| kind(m.op).is_some_and(|k| kinds.contains(&k))) else {
        return Ok(None);
    };
    // Asked before the prefix lowers: a refusal there is not this read's.
    if m1_thisway::paired(kinds, args(m.op)) {
        return Ok(None);
    }
    // CR 608.2c: what each player of one target word did is kept under an id of its own.
    if let Some(id) = word::keeps(&ins[m.at]).filter(|_| m.place == Place::Alone) {
        return Ok(Some((id, args(m.op))));
    }
    // CR 608.2d: a removal from picked objects lowers to the pick and the removal.
    let picks = raw(args(m.op), "removals").and_then(Value::arr);
    let picked = |p: &Value| !raw(p, "selection").is_none_or(Value::is_null);
    if picks.is_some_and(|l| l.iter().any(picked)) {
        let at = start(&ins[..m.at])? + 1;
        let two = start(&ins[..=m.at])? == at + 1;
        let at = i64::try_from(at).map_err(|_| shape("this way source"))?;
        return Ok(two.then(|| (at, args(m.op))));
    }
    Ok(effect_of(ins, &m, None)?.map(|at| (at, args(m.op))))
}

/// The one instruction of a "for each player" loop `x`, or of the "may" that is all of its
/// body, and `x` itself when it is no such loop: the loop is one effect, and what it moved is
/// what every player's pass moved (CR 101.4, 608.2c).
fn step(x: &Value) -> &Value {
    fn only<'a>(x: &'a Value, k: &str) -> Option<&'a Value> {
        let body = args(x).get("body").filter(|_| kind(x) == Some(k))?;
        match body.get("instructions").and_then(Value::arr)? {
            [one] => Some(one),
            _ => None,
        }
    }
    let one = only(x, "ForEachPlayer").unwrap_or(x);
    if std::ptr::eq(one, x) {
        return x;
    }
    only(one, "Optional").unwrap_or(one)
}

/// The arms of an `If` or an `Optional`.
pub(in crate::lower) const ARMS: [&str; 3] = ["body", "then", "otherwise"];

/// The instruction of `x`, or of the arms in it, with result `r`, its
/// operation. A trigger's own body is not entered.
fn find(x: &Value, r: i64) -> Option<&Value> {
    let a = args(x);
    if kind(x) == Some("Effect") {
        let op = a.get("operation")?;
        return (a.get("result").and_then(Value::int) == Some(r)).then_some(op);
    }
    // A loop's body runs once for each player or object: no pass's set is the instruction's.
    if !matches!(kind(x), Some("If" | "Optional" | "ForEachPlayer")) {
        return None;
    }
    ARMS.iter().find_map(|arm| {
        let ins = a.get(arm)?.get("instructions").and_then(Value::arr)?;
        ins.iter().find_map(|i| find(i, r))
    })
}

/// Whether `x` is a choice among the cards of an earlier reveal, or cuts them into piles.
fn shown_choice(x: &Value) -> bool {
    fn holds(v: &Value, k: &str) -> bool {
        match v {
            Value::Obj(m) => kind(v) == Some(k) || m.iter().any(|(_, x)| holds(x, k)),
            Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
            _ => false,
        }
    }
    let op = args(x)
        .get("operation")
        .filter(|o| matches!(kind(o), Some("ChooseObjects" | "SeparatePiles")));
    kind(x) == Some("Effect") && op.is_some_and(|o| holds(o, "Observed"))
}

/// Whether `x` is a `RevealUntil` effect.
fn shown_reveal_until(x: &Value) -> bool {
    kind(x) == Some("Effect")
        && args(x)
            .get("operation")
            .is_some_and(|o| kind(o) == Some("RevealUntil"))
}

/// The member that says how a marked node is read.
pub(in crate::lower) const HOW: &str = "earlier";
/// Whether [`resolve`] marked `n`.
pub(in crate::lower) fn marked(n: &Value) -> bool {
    n.get(HOW).is_some()
}

/// Every object the instruction moved.
const ALL: &str = "all";
/// Those that pass the node's own `Matching` filter.
const MATCHING: &str = "matching";
/// Those the ability's controller owns.
const YOURS: &str = "yours";
/// Those the loop's player owns: whose hand, graveyard or library they were in (CR 108.3).
const THEIRS: &str = "theirs";
/// Those the loop's player controlled, as they last existed (CR 608.2h).
const HELD: &str = "held";
/// The triggering object of a graveyard zone-change trigger (CR 603.2, 608.2h).
const EVENT: &str = "event";
/// Those of the read inside that pass the tests of the zone around it.
const WITHIN: &str = "within";
/// The one object the player of the enclosing loop picked (CR 608.2c, 101.4).
const PICKED: &str = "picked";

/// Whether `v` is a read [`resolve`] marks and has not marked.
pub(in crate::lower) fn is_read(v: &Value) -> bool {
    let read = match kind(v) {
        Some("DamagedBy") => args(v).int().is_some(),
        k => matches!(k, Some("Recorded" | "MovedBy" | "Earlier" | "PlayerTook")),
    };
    read && v.get(HOW).is_none()
}

/// The operation of an instruction before the read, and its effect's index.
struct Producer<'a> {
    at: i64,
    kind: &'a str,
    op: &'a Value,
}

/// Whether the operation `op` does the action the word `what` names.
fn does(op: &Value, what: &str) -> bool {
    kind(op).is_some_and(|k| {
        Producer {
            at: 0,
            kind: k,
            op: args(op),
        }
        .does(what)
    })
}

/// Whether an operation of `v`, at any depth, exiles something.
pub(in crate::lower) fn exiles(v: &Value) -> bool {
    doers(v, "Exiled") != 0
}

/// How many operations of `v`, at any depth, do the action `what`.
fn doers(v: &Value, what: &str) -> usize {
    match v {
        Value::Obj(m) => {
            usize::from(does(v, what)) + m.iter().map(|(_, x)| doers(x, what)).sum::<usize>()
        }
        Value::Arr(xs) => xs.iter().map(|x| doers(x, what)).sum(),
        _ => 0,
    }
}

/// Whether result `r` before `j` is one of the operations read here; any other
/// (a discover) is another reader's.
fn ours(ins: &[Value], j: usize, r: i64) -> bool {
    made(&ins[..j], r).is_some_and(|m| {
        m.place != Place::Arm && kind(m.op).is_some_and(|k| PRODUCERS.contains(&k))
    })
}

/// The operations whose moved objects are read here.
const PRODUCERS: &[&str] = &[
    "Mill",
    "Discard",
    "Destroy",
    "Sacrifice",
    "Move",
    "ChooseObjects",
];
/// The operations that leave the objects they act on where they are, by the test that names them.
const DAMAGE: &[&str] = &["DealDamage"];
const PUT: &str = "PutCounters";
const PUT_CHOSEN: &str = "PutChosenCounters";

/// The result of the put of counters `e` names ("that had a counter put on it this way").
fn put_on(ins: &[Value], j: usize, e: &Value) -> Option<i64> {
    let r = args(e).int().filter(|_| kind(e) == Some("Affected"))?;
    matches!(kind(made(&ins[..j], r)?.op), Some(PUT | PUT_CHOSEN)).then_some(r)
}

/// The instruction before `j` that `r` (its result) or else `what` names, when it lowers
/// to one effect. A word that two instructions answer names neither (CR 608.2c).
fn producer<'a>(
    ins: &'a [Value],
    j: usize,
    r: Option<i64>,
    what: Option<&str>,
) -> Result<Producer<'a>, Refusal> {
    let r = match (r, what) {
        (Some(r), _) => r,
        (None, Some(w)) => {
            let own = |x: &&Value| {
                kind(x) == Some("Effect")
                    && does(args(x).get("operation").unwrap_or(&Value::Null), w)
            };
            let one = ins[..j]
                .iter()
                .map(step)
                .find(own)
                .and_then(|x| args(x).get("result"));
            let all: usize = ins[..j].iter().map(|x| doers(x, w)).sum();
            one.and_then(Value::int)
                .filter(|_| all == 1)
                .ok_or_else(|| shape("earlier ambiguous"))?
        }
        (None, None) => return Err(shape("earlier read")),
    };
    let Some((at, op)) = mover(ins, j, r, PRODUCERS)? else {
        return Err(shape("earlier read"));
    };
    let kind = made(&ins[..j], r).and_then(|m| kind(m.op)).unwrap_or("");
    let p = Producer { at, kind, op };
    if what.is_some_and(|w| !p.does(w)) {
        return Err(shape("earlier read"));
    }
    Ok(p)
}

impl Producer<'_> {
    fn to(&self, zone: &str) -> bool {
        self.op
            .get("destination")
            .is_some_and(|d| d.get(zone).is_some())
    }

    /// Whether it does the action the word `what` names.
    fn does(&self, what: &str) -> bool {
        match (what, self.kind) {
            ("Milled", "Mill") => true,
            ("PutInGraveyard", "Destroy" | "Sacrifice" | "Mill" | "Discard") => true,
            ("PutInGraveyard", "Move") => self.to("Graveyard"),
            ("Exiled", "Move") => self.to("Exile"),
            ("Returned", "Move") => self.to("OwnersHand") || self.to("Battlefield"),
            ("Selected", "ChooseObjects") => true,
            _ => false,
        }
    }

    /// Whether it moves cards of hands or graveyards, or from the top of libraries, each of them its player's own.
    fn of_own_cards(&self) -> bool {
        let o = self.op.get("objects").unwrap_or(&Value::Null);
        let top = kind(o) == Some("Take");
        let o = if top {
            args(o).get("objects").unwrap_or(&Value::Null)
        } else {
            o
        };
        let from = args(o).get("scope").and_then(|s| s.get("Players"));
        kind(o) == Some("Zone")
            && match from.and_then(|f| f.get("zone")).and_then(Value::str) {
                Some("Hand" | "Graveyard") => !top,
                Some("Library") => top,
                _ => false,
            }
    }

    /// Whether it exiles the one top card of a library.
    fn exiles_top_card(&self) -> bool {
        let o = self.op.get("objects").unwrap_or(&Value::Null);
        let n = args(o).get("count").unwrap_or(&Value::Null);
        self.kind == "Move"
            && self.to("Exile")
            && kind(o) == Some("Take")
            && args(o).get("from").and_then(Value::str) == Some("Top")
            && kind(n) == Some("Constant")
            && args(n).int() == Some(1)
    }
}

/// Who a read's `by` or `player` member names.
enum By {
    Nobody,
    You,
    Bound,
}

/// The player a read names: nobody, or the ability's controller.
fn by(v: Option<&Value>) -> Result<By, Refusal> {
    let Some(v) = v.filter(|v| !null(Some(v))) else {
        return Ok(By::Nobody);
    };
    let p = if kind(v) == Some("One") { args(v) } else { v };
    match kind(p) {
        Some("AbilityController") => Ok(By::You),
        Some("Bound") => Ok(By::Bound),
        _ => Err(shape("earlier read")),
    }
}

/// What a set read names: its instruction, and who it says did it.
fn set_read<'a>(ins: &'a [Value], j: usize, n: &Value) -> Result<(Producer<'a>, By), Refusal> {
    let a = args(n);
    if kind(n) == Some("Recorded") && a.int().is_some() {
        return Ok((producer(ins, j, a.int(), None)?, By::Nobody));
    }
    if let (Some("DamagedBy"), Some(r)) = (kind(n), a.int()) {
        let (at, op) = mover(ins, j, r, DAMAGE)?.ok_or_else(|| shape("damaged this way"))?;
        let kind = "DealDamage";
        return Ok((Producer { at, kind, op }, By::Nobody));
    }
    if let Some(r) = put_on(ins, j, n) {
        let (at, op) =
            mover(ins, j, r, &[PUT, PUT_CHOSEN])?.ok_or_else(|| shape("counters put this way"))?;
        let kind = if kind(op) == Some(PUT_CHOSEN) {
            PUT_CHOSEN
        } else {
            PUT
        };
        return Ok((Producer { at, kind, op }, By::Nobody));
    }
    let r = a.get("result").and_then(Value::int);
    match kind(n) {
        Some("Transition") => {
            let r = exiled_each(ins, j, n).ok_or_else(|| shape("earlier read"))?;
            let (at, op) = mover(ins, j, r, &[UNTIL])?.ok_or_else(|| shape("earlier read"))?;
            let kind = UNTIL;
            Ok((Producer { at, kind, op }, By::Nobody))
        }
        Some("MovedBy") => {
            let who = by(a.get("player"))?;
            // A discarded card is the same card before the move and after it (CR 701.9a).
            crate::lower::before(a).ok_or_else(|| shape("earlier read"))?;
            Ok((producer(ins, j, r, None)?, who))
        }
        Some("Earlier") if a.get("measure").is_none() => {
            let who = by(a.get("by"))?;
            Ok((
                producer(ins, j, r, a.get("what").and_then(Value::str))?,
                who,
            ))
        }
        _ => Err(shape("earlier read")),
    }
}

/// The exile of cards until one passes: of one player `library::until` reads it with what follows.
const UNTIL: &str = "ExileLibraryUntil";

/// The result of an [`UNTIL`] that each player of a loop before `j` did, when `e` is every card
/// exiled so (CR 101.4, 406.1, 608.2c).
fn exiled_each(ins: &[Value], j: usize, e: &Value) -> Option<i64> {
    let after = kind(e) == Some("Transition") && crate::lower::before(args(e)) == Some(false);
    let r = args(e)
        .get("result")
        .and_then(Value::int)
        .filter(|_| after)?;
    let m = made(&ins[..j], r)?;
    (m.place == Place::Loop && kind(m.op) == Some(UNTIL)).then_some(r)
}

/// `n` marked as a read of effect `at`, read as `how`.
fn mark(n: &Value, at: i64, how: &str) -> Value {
    with(
        &with(n, EFFECT, Value::Int(at)),
        HOW,
        Value::Str(how.to_owned()),
    )
}

/// Whether `a`, what an earlier instruction did, is a word that another reader marks: the one card revealed
/// (`reveal_top`), every card its player exiled for as long as they liked (`library::until`), what a permanent
/// devoured, or whether evidence was collected for the spell: no results of an instruction (`super::arith`,
/// `lanes::paid_cast`).
fn read_elsewhere(ins: &[Value], a: &Value) -> bool {
    match a.get("what").and_then(Value::str) {
        Some("Revealed" | "Devoured" | "Evidence" | "LeftGraveyard") => true,
        Some("Sacrificed") => {
            a.get("measure").is_none() && crate::lower::lanes::paid_cast::has_additional()
        }
        Some("Exiled") => {
            a.get("measure").is_none()
                && (crate::lower::library::until::asked(ins)
                    || matches!(by(a.get("by")), Ok(By::Bound))
                        && ins
                            .iter()
                            .any(|x| kind(x) == Some("ForEachPlayer") && doers(x, "Exiled") == 1))
        }
        _ => false,
    }
}

/// The marked copy of node `n`, read by instruction `j` of `ins`, when it holds one of these
/// reads in a place that is read; `Ok(None)` for any other node.
pub(in crate::lower) fn resolve(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    // A bare result id of an instruction another reader takes.
    let e = match kind(n) {
        Some("Matching") => a.get("objects").unwrap_or(&Value::Null),
        Some("CountObjects") => a,
        _ => n,
    };
    let bare = (kind(e) == Some("Recorded"))
        .then(|| args(e).int())
        .flatten();
    if n.get(HOW).is_some() || bare.is_some_and(|r| !ours(ins, j, r)) {
        return Ok(None);
    }
    match kind(n) {
        Some("Stickers") => super::sticker::that_one(ins, j, n),
        Some("Matching") => matched(ins, j, n, e),
        Some("Difference") => other_than_yours(ins, j, n),
        Some("Transition") => of_those(ins, j, n, e),
        Some("Zone") => within(ins, j, n),
        Some("CreateReplacement") => heard(ins, j, n),
        Some("ObjectMatches") => was_moved(ins, j, n),
        Some("CountObjects") if is_read(a) || put_on(ins, j, a).is_some() => counted(ins, j, n, a),
        Some("ObjectProperty") => exiled_card(ins, j, n),
        Some("Performed") => destroyed(ins, j, n),
        Some("CountPlayers") => match hurt_of(ins, j, a)? {
            Some(set) => Ok(Some(with(n, "args", set))),
            None => takers(ins, j, a),
        },
        // Objects dealt damage are asked for in a zone ([`within`]): these are players.
        Some("DamagedBy") => hurt_players(ins, j, n),
        Some("PlayerTook") => took(ins, j, a),
        Some("Earlier") if read_elsewhere(ins, a) => Ok(None),
        Some("Earlier") if a.get("measure").is_some() => measured(ins, j, n),
        // One object an earlier instruction acted on: `result_set::kept` names it.
        Some("Recorded") if a.int().is_none() => Ok(None),
        Some("Recorded" | "Earlier" | "MovedBy")
            if args(n).get("what").and_then(Value::str) == Some("Selected") =>
        {
            // pick_set marks the pick's own object (CR 608.2c, 101.4); its by is a player of
            // the loop or none (the controller's pick).
            Ok(None)
        }
        Some("Recorded" | "Earlier" | "MovedBy") => match set_read(ins, j, n)? {
            (p, By::Nobody) if matches!(p.kind, "Mill" | "Discard") => Ok(Some(mark(n, p.at, ALL))),
            _ => Err(shape("earlier read")),
        },
        _ => Ok(None),
    }
}

/// The count `n` of what an earlier instruction moved, whose set `a` names it.
fn counted(ins: &[Value], j: usize, n: &Value, a: &Value) -> Swap<Value> {
    // "Discards any number of cards, then draws that many", of each player of a loop.
    if let Some(at) = any_of_theirs(ins, j, a)? {
        return Ok(Some(with(n, "args", mark(a, at, THEIRS))));
    }
    let (p, who) = set_read(ins, j, a)?;
    let how = match (p.kind, who) {
        ("Mill" | "Discard" | PUT | PUT_CHOSEN, By::Nobody) => ALL,
        ("Move", By::Nobody) if p.to("Exile") => ALL,
        ("Discard", By::You) => YOURS,
        (_, By::Bound) => looped(&p, a)?,
        // "If you sacrificed a permanent this way".
        ("Sacrifice", By::You) => looped(&p, a)?,
        _ => return Err(shape("earlier read")),
    };
    Ok(Some(with(n, "args", mark(a, p.at, how))))
}

/// The effect index of the loop before `j` in which each player does `r` with one object of
/// their own, or none when they decline or have none, and how a read finds whose it was.
/// `None` for any other instruction: that somebody did it is then no question of what moved.
fn own_move(ins: &[Value], j: usize, r: i64) -> Result<Option<(i64, &'static str)>, Refusal> {
    let is = |x: &&Value| args(x).get("result").and_then(Value::int) == Some(r);
    let Some((i, how)) = ins[..j].iter().enumerate().find_map(|(i, x)| {
        let steps = each_does(x)?;
        let last = steps.last().filter(is)?;
        Some((i, one_of_theirs(steps, args(last).get("operation")?)?))
    }) else {
        return Ok(None);
    };
    Ok(index(&ins[..i], &ins[..=i])?.map(|at| (at, how)))
}

/// What each player of the loop `x` does, or may do.
fn each_does(x: &Value) -> Option<&[Value]> {
    let steps = args(x)
        .get("body")
        .filter(|_| kind(x) == Some("ForEachPlayer"))?;
    match steps.get("instructions")?.arr()? {
        [may] if kind(may) == Some("Optional") => args(may).get("body")?.get("instructions")?.arr(),
        steps => Some(steps),
    }
}

/// The effect index of the loop before `j` in which each player discards any number of cards of
/// their own hand, when the read `e` counts the loop's player's (CR 608.2c, 608.2d, 701.9b).
fn any_of_theirs(ins: &[Value], j: usize, e: &Value) -> Result<Option<i64>, Refusal> {
    let a = args(e);
    let r = a.get("result").and_then(Value::int);
    if kind(e) != Some("MovedBy") || r.is_none() || !matches!(by(a.get("player")), Ok(By::Bound)) {
        return Ok(None);
    }
    let Some(i) = ins[..j].iter().position(|x| {
        let Some([pick, act]) = each_does(x) else {
            return false;
        };
        let op = |x: &Value| args(x).get("operation").cloned().unwrap_or(Value::Null);
        args(act).get("result").and_then(Value::int) == r
            && kind(&op(act)) == Some("DiscardObjects")
            && picked_of_own(pick, args(&op(act)).get("objects"), &["Hand"]).is_some()
    }) else {
        return Ok(None);
    };
    // The card is the same before the discard and after it (CR 701.9a).
    crate::lower::before(a).ok_or_else(|| shape("earlier read"))?;
    index(&ins[..i], &ins[..=i])
}

/// The count of the choice `pick`, by the loop's player, of cards of their own in one of `zones`,
/// when `sel` is what it chose.
fn picked_of_own<'a>(pick: &'a Value, sel: Option<&Value>, zones: &[&str]) -> Option<&'a Value> {
    let bound = |p: Option<&Value>| p.is_some_and(|p| matches!(by(Some(p)), Ok(By::Bound)));
    let op = args(pick).get("operation")?;
    let c = args(op);
    let from = args(c.get("objects")?).get("scope")?.get("Players")?;
    (kind(op) == Some("ChooseObjects")
        && kind(sel?) == Some("Selected")
        && args(sel?).int()
            == Some(
                args(pick)
                    .get("result")
                    .map_or(0, |r| r.int().unwrap_or(-1)),
            )
        && bound(c.get("player"))
        && bound(from.get("players"))
        && from
            .get("zone")
            .and_then(Value::str)
            .is_some_and(|z| zones.contains(&z)))
    .then(|| c.get("count"))?
}

/// How a read finds whose the one object is that `op`, the last of a loop's `steps`, moves.
fn one_of_theirs(steps: &[Value], op: &Value) -> Option<&'static str> {
    let a = args(op);
    let one = |n: Option<&Value>| {
        n.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1))
    };
    let bound = |p: Option<&Value>| p.is_some_and(|p| matches!(by(Some(p)), Ok(By::Bound)));
    match (kind(op)?, steps) {
        ("Discard", [_]) => (one(a.get("amount")) && bound(a.get("players"))).then_some(THEIRS),
        ("Sacrifice", [_]) => {
            let n = a.get("choose").and_then(|c| c.get("AsManyAsCan"));
            (one(n) && bound(a.get("players"))).then_some(HELD)
        }
        ("Move", [pick, _]) => {
            let n = picked_of_own(pick, a.get("objects"), &["Hand", "Graveyard"])?;
            one(n.get("AsManyAsCan")).then_some(THEIRS)
        }
        _ => None,
    }
}

/// A typed-form node.
fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("kind".into(), Value::Str(k.into())),
        ("args".into(), a),
    ])
}

/// `PlayerTook` of arguments `a`: whether one of the objects its instruction moved is the
/// loop's player's (CR 608.2c). `Ok(None)` for an instruction [`own_move`] does not read.
fn took(ins: &[Value], j: usize, a: &Value) -> Swap<Value> {
    let (Some(p), Some(r)) = (a.get("player"), a.get("result").and_then(Value::int)) else {
        return Ok(None);
    };
    let Some((at, how)) = own_move(ins, j, r)?.filter(|_| kind(p) == Some("Bound")) else {
        return Ok(None);
    };
    let read = Value::Obj(vec![
        ("player".into(), p.clone()),
        ("result".into(), Value::Int(r)),
    ]);
    let test = Value::Obj(vec![
        ("comparison".into(), Value::Str("Greater".into())),
        ("value".into(), node("Constant", Value::Int(0))),
    ]);
    Ok(Some(node(
        "Compare",
        Value::Obj(vec![
            (
                "left".into(),
                node("CountObjects", mark(&node("MovedBy", read), at, how)),
            ),
            ("test".into(), node("Compare", test)),
        ]),
    )))
}

/// The set `set` of players an earlier instruction dealt damage to, marked: all of them, or those of
/// another set. `Ok(None)` for any other set.
fn hurt_of(ins: &[Value], j: usize, set: &Value) -> Swap<Value> {
    let is = |x: &Value| kind(x) == Some("DamagedBy") && is_read(x);
    let read = |x: &Value| set_read(ins, j, x).map(|(p, _)| mark(x, p.at, ALL));
    if is(set) {
        return read(set).map(Some);
    }
    let Some([a, b]) = args(set)
        .arr()
        .filter(|_| kind(set) == Some("Intersection"))
    else {
        return Ok(None);
    };
    let pair = match (is(a), is(b)) {
        (true, false) => vec![read(a)?, b.clone()],
        (false, true) => vec![read(b)?, a.clone()],
        _ => return Ok(None),
    };
    crate::fields::read(set);
    Ok(Some(with(set, "args", Value::Arr(pair))))
}

/// How the loops of [`hurt_players`] name their player, beside the release's own numbers.
const HURT: i64 = 7;

/// "The players dealt damage this way" `n` as the players for whom that is so (CR 120.3, 608.2c).
/// `Ok(None)` for another word.
fn hurt_players(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if !is_read(n) {
        return Ok(None);
    }
    let me = node("One", node("Bound", Value::Int(HURT)));
    let mine = node("Intersection", Value::Arr(vec![n.clone(), me]));
    let mine = hurt_of(ins, j, &mine)?.ok_or_else(|| shape("damaged this way"))?;
    let member = |k: &str, v: Value| (k.to_owned(), v);
    let more = Value::Obj(vec![
        member("comparison", Value::Str("Greater".into())),
        member("value", node("Constant", Value::Int(0))),
    ]);
    let asks = Value::Obj(vec![
        member("left", node("CountPlayers", mine)),
        member("test", node("Compare", more)),
    ]);
    let set = Value::Obj(vec![
        member("binding", Value::Int(HURT)),
        member("condition", node("Compare", asks)),
    ]);
    Ok(Some(node("Matching", set)))
}

/// How many of the players `set` a damage instruction marked in it hurt; `None` for any other set.
pub(in crate::lower) fn hurt(set: &Value) -> Answer<Expr> {
    let of = |x: &Value| {
        let i = (kind(x) == Some("DamagedBy") && marked(x)).then(|| m1_thisway::index(x))?;
        Some(i)
    };
    if let Some(i) = of(set) {
        return Some(i.map(|i| Expr::Hurt(i, None)));
    }
    let [a, b] = args(set)
        .arr()
        .filter(|_| kind(set) == Some("Intersection"))?
    else {
        return None;
    };
    let i = of(a)?;
    Some(i.and_then(|i| match crate::lower::filter::player_set(b)? {
        PlayerSet::All => Ok(Expr::Hurt(i, None)),
        PlayerSet::One(p) => Ok(Expr::Hurt(i, Some(p))),
        _ => Err(shape("damaged this way")),
    }))
}

/// "For each opponent who does": `CountPlayers` of the players `set` who did an instruction
/// [`own_move`] reads, as the number of objects it moved, one a player (CR 608.2c).
fn takers(ins: &[Value], j: usize, set: &Value) -> Swap<Value> {
    let c = args(set).get("condition").unwrap_or(&Value::Null);
    let bound = args(c).get("player").filter(|p| kind(p) == Some("Bound"));
    let r = args(c).get("result").and_then(Value::int);
    let (Some("Matching"), Some("PlayerTook"), Some(p), Some(r)) = (kind(set), kind(c), bound, r)
    else {
        return Ok(None);
    };
    if args(set).get("binding") != Some(args(p)) {
        return Ok(None);
    }
    let Some((at, _)) = own_move(ins, j, r)? else {
        return Ok(None);
    };
    // Wrong lowering (scenario mutant): every opponent asked counts, whether they did it or not.
    if crate::toggle::on("asked-players-count-as-takers") {
        let you = node("AbilityController", Value::Null);
        return Ok(Some(node("CountPlayers", node("OpponentsOf", you))));
    }
    let read = node("Recorded", Value::Int(r));
    Ok(Some(node("CountObjects", mark(&read, at, ALL))))
}

/// How a count for the loop's player reads what `p` moved: a discard or a move of cards
/// from a hand or a graveyard by their owner, a sacrifice by who controlled the permanent.
fn looped(p: &Producer<'_>, read: &Value) -> Result<&'static str, Refusal> {
    let before = crate::lower::before(args(read)).ok_or_else(|| shape("earlier per player"))?;
    match p.kind {
        "Discard" => Ok(THEIRS),
        "Move" if p.of_own_cards() && !p.to("Battlefield") => Ok(THEIRS),
        "Sacrifice" if before => Ok(HELD),
        _ => Err(shape("earlier per player")),
    }
}

/// The tests of a filter that all hold.
pub(in crate::lower) fn tests(f: &Value) -> &[Value] {
    match kind(f) {
        Some("AllOf") => args(f).arr().unwrap_or(&[]),
        _ => std::slice::from_ref(f),
    }
}

/// The read `x` tests membership of, and whether it is "one of those" or "none of those".
fn member(x: &Value) -> Option<(&Value, bool)> {
    let (of, is) = match kind(x)? {
        "Not" => (args(x), false),
        _ => (x, true),
    };
    match kind(of)? {
        "InSet" => Some((args(of), is)),
        // The test is the read itself.
        "DamagedBy" if is => Some((of, true)),
        _ => None,
    }
}

/// The test `x` with its read ([`member`]) put as `read`.
fn read_as(x: &Value, read: Value) -> Value {
    match kind(x) {
        Some("Not") => with(x, "args", with(args(x), "args", read)),
        Some("InSet") => with(x, "args", read),
        _ => read,
    }
}

/// The filter `f` with its test `k` put as `test`.
fn with_test(f: &Value, k: usize, test: Value) -> Value {
    if kind(f) != Some("AllOf") {
        return test;
    }
    let mut all = tests(f).to_vec();
    all[k] = test;
    with(f, "args", Value::Arr(all))
}

/// The objects an event of a replacement for this turn is heard of, when they are those an earlier
/// instruction dealt damage to (CR 120.3, 608.2c, 614.1): the replacement `n` with the read marked.
fn heard(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    let ev = a.get("event").unwrap_or(&Value::Null);
    let Some((z, f)) = ev
        .get("ZoneChange")
        .and_then(|z| Some((z, z.get("objects")?)))
    else {
        return Ok(None);
    };
    let is = |x: &Value| kind(x) == Some("DamagedBy") && is_read(x);
    let Some((k, x)) = tests(f).iter().enumerate().find(|(_, x)| is(x)) else {
        return Ok(None);
    };
    let (p, _) = set_read(ins, j, x)?;
    crate::fields::read(x);
    let z = with(z, "objects", with_test(f, k, mark(x, p.at, ALL)));
    let ev = with(ev, "ZoneChange", z);
    Ok(Some(with(n, "args", with(a, "event", ev))))
}

/// The set of an event's objects `f` when they are those an earlier instruction acted on ([`heard`]),
/// with the other tests as they stood then.
pub(in crate::lower) fn heard_set(f: &Value) -> Option<Result<ObjSet, Refusal>> {
    let k = tests(f)
        .iter()
        .position(|x| kind(x) == Some("DamagedBy") && marked(x))?;
    let others = tests(f).iter().enumerate().filter(|(i, _)| *i != k);
    let others: Result<Vec<Filter>, Refusal> = others
        .map(|(_, x)| crate::lower::filter::filter(x))
        .collect();
    let i = m1_thisway::index(&tests(f)[k]);
    Some(others.and_then(|fs| {
        Ok(match fs.is_empty() {
            true => ObjSet::Moved(i?),
            false => ObjSet::MovedWhere(i?, Box::new(Filter::AllOf(fs))),
        })
    }))
}

/// Whether the arm of the `If` `x`, which asks what the damage `op` was dealt to, acts on the target of
/// that damage: "it" is what was dealt the damage, another object once that is redirected (CR 614.9).
fn does_to_target(x: &Value, op: &Value) -> bool {
    fn has(v: &Value, t: &Value) -> bool {
        v == t
            || match v {
                Value::Obj(m) => m.iter().any(|(_, x)| has(x, t)),
                Value::Arr(xs) => xs.iter().any(|x| has(x, t)),
                _ => false,
            }
    }
    let to = op.get("recipients").filter(|r| kind(r) == Some("Objects"));
    let to = to
        .map(args)
        .filter(|o| kind(o) == Some("One") && kind(args(o)) == Some("Target"));
    let arm = args(x).get("then").filter(|_| kind(x) == Some("If"));
    to.zip(arm).is_some_and(|(o, arm)| has(arm, args(o)))
}

/// The zone the arguments `a` of a `Zone` name.
fn scoped_zone(a: &Value) -> Option<&str> {
    let scope = a.get("scope")?;
    let theirs = || scope.get("Players")?.get("zone").and_then(Value::str);
    scope.get("Shared").and_then(Value::str).or_else(theirs)
}

/// A `Zone` whose filter asks if an object is one of those an earlier instruction moved, or is none of
/// them (CR 608.2c, 400.7j): what is asked about is the object the move made, so a card that went
/// elsewhere, or left again since, is not one.
fn within(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    let f = a.get("filter").unwrap_or(&Value::Null);
    let all = tests(f);
    let mut reads = (all.iter().enumerate())
        .filter_map(|(k, x)| Some((k, member(x)?)))
        .filter(|(_, (e, _))| {
            let unmarked = || e.get(HOW).is_none();
            is_read(e)
                || unmarked() && (put_on(ins, j, e).is_some() || exiled_each(ins, j, e).is_some())
        });
    let Some((k, (e, is))) = reads.next() else {
        return Ok(None);
    };
    if reads.next().is_some() {
        return Err(shape("earlier read"));
    }
    // An instruction that acts on objects where they are has another reader (`affected`).
    if let ("Recorded", Some(r)) = (kind(e).unwrap_or(""), args(e).int())
        && mover(ins, j, r, PRODUCERS)?.is_none()
    {
        return Ok(None);
    }
    // Wrong lowering (scenario mutant): every object there was dealt damage, or had a counter put on it.
    if matches!(kind(e), Some("DamagedBy" | "Affected"))
        && crate::toggle::on("damaged-by-every-object")
    {
        let any = Value::Obj(vec![("kind".to_owned(), Value::Str("Any".to_owned()))]);
        return Ok(Some(with(
            n,
            "args",
            with(a, "filter", with_test(f, k, any)),
        )));
    }
    let (p, who) = set_read(ins, j, e)?;
    if p.kind == "DealDamage" && does_to_target(&ins[j], p.op) {
        return Err(shape("target of damage this way"));
    }
    // In the zone they were taken from the text means them as they last were there, which is no set
    // of objects that are there now (CR 400.7).
    let there = |z: &str| match p.kind {
        "DealDamage" | PUT | PUT_CHOSEN => z == "Battlefield",
        UNTIL => z == "Exile",
        _ => p.to(z) || (z == "Graveyard" && p.does("PutInGraveyard")),
    };
    if !scoped_zone(a).is_some_and(there) {
        return Err(shape("earlier zone"));
    }
    let how = match who {
        By::Nobody => ALL,
        By::You if p.kind == "Sacrifice" => HELD,
        _ => looped(&p, e)?,
    };
    let inner = mark(e, p.at, how);
    crate::fields::read(e);
    let zone = with(
        n,
        "args",
        with(a, "filter", with_test(f, k, read_as(&all[k], inner))),
    );
    Ok(Some(if is { mark(&zone, p.at, WITHIN) } else { zone }))
}

/// "That card" and "all other cards" after a payment: the node `v` with the card in a graveyard that
/// the payment made (`made` of the node that names it, CR 400.7j, 608.2c), as the set itself or left
/// out of another. `None` for any other node.
pub(in crate::lower) fn put_there(
    v: &Value,
    made: &dyn Fn(&Value) -> Option<Value>,
) -> Option<Value> {
    let a = args(v);
    if kind(v) == Some("Difference") {
        let those = made(a.get("excluding")?)?;
        return Some(with(v, "args", with(a, "excluding", those)));
    }
    let f = a.get("filter").filter(|f| kind(f) == Some("InSet"))?;
    let scope = a.get("scope")?.get("Players")?;
    let yards = scope.get("zone").and_then(Value::str) == Some("Graveyard")
        && scope.get("players").and_then(kind) == Some("All");
    if kind(v) != Some("Zone") || a.get("kind").and_then(Value::str) != Some("Card") || !yards {
        return None;
    }
    let those = made(args(f))?;
    crate::fields::read(a.get("scope")?);
    Some(those)
}

/// The objects a [`WITHIN`] mark on the `Zone` `v` names.
fn of_zone(v: &Value) -> Result<ObjSet, Refusal> {
    let a = args(v);
    let scope = a.get("scope").unwrap_or(&Value::Null);
    let (zone, _) = crate::lower::filter::scope(scope)?;
    let _ = crate::lower::filter::object_kind(a.get("kind").unwrap_or(&Value::Null))?;
    let mut all = Vec::new();
    // Wrong lowering (scenario mutant): what was moved is read, wherever it went.
    if !crate::toggle::on("earlier-died-anywhere") {
        all.push(Filter::Zone(zone));
    }
    if let Some(p) = scope.get("Players").and_then(|s| s.get("players")) {
        match crate::lower::filter::owned_by(p)? {
            Filter::Any => {}
            Filter::Owner(r) if zone == Zone::Battlefield => all.push(Filter::Controller(r)),
            f => all.push(f),
        }
    }
    let mut from = None;
    for x in tests(a.get("filter").unwrap_or(&Value::Null)) {
        match member(x).filter(|(e, is)| *is && marked(e)) {
            Some((e, _)) => from = Some(moved(e)?),
            None => all.push(crate::lower::filter::filter(x)?),
        }
    }
    let i = m1_thisway::index(v)?;
    // Wrong lowering (scenario mutant): every moved object passes.
    if crate::toggle::on("earlier-filter-ignored") {
        return Ok(ObjSet::Moved(i));
    }
    let one = |mut all: Vec<Filter>| match all.len() {
        1 => all.remove(0),
        _ => Filter::AllOf(all),
    };
    Ok(match from {
        Some(ObjSet::MovedBefore(i, w)) => {
            all.push(*w);
            ObjSet::MovedBefore(i, Box::new(one(all)))
        }
        Some(ObjSet::MovedWhere(i, w)) => {
            all.push(*w);
            ObjSet::MovedWhere(i, Box::new(one(all)))
        }
        _ if all.is_empty() => ObjSet::Moved(i),
        _ => ObjSet::MovedWhere(i, Box::new(one(all))),
    })
}

/// The cards a player was the one to have moved, of the set `e` of those that are in exile.
fn exiled_there(e: &Value) -> Option<&Value> {
    let of = args(e)
        .get("objects")
        .filter(|_| kind(e) == Some("InZone"))?;
    let there = args(e).get("zone").and_then(Value::str) == Some("Exile");
    (there && kind(of) == Some("MovedBy") && is_read(of)).then_some(of)
}

/// `Matching { filter, objects }` of `objects` `e`, when those are ones an earlier instruction moved.
fn matched(ins: &[Value], j: usize, n: &Value, e: &Value) -> Swap<Value> {
    match kind(e) {
        Some("Earlier") if read_elsewhere(ins, args(e)) => Ok(None),
        _ if is_read(e) => passing(ins, j, n, e),
        Some("Transition") => of_those(ins, j, n, e),
        _ if exiled_there(e).is_some() => still_exiled(ins, j, n, e),
        _ => Ok(None),
    }
}

/// `Matching { filter, objects }` of `objects` `e`, one player's cards of those exiled and still there
/// ([`exiled_there`]). A card that left exile is another object, no longer one of those moved (CR 400.7).
fn still_exiled(ins: &[Value], j: usize, n: &Value, e: &Value) -> Swap<Value> {
    let of = exiled_there(e).ok_or_else(|| shape("earlier read"))?;
    match set_read(ins, j, of)? {
        (p, By::Bound) if p.to("Exile") => {
            crate::fields::read(e);
            let cards = with(args(n), "objects", of.clone());
            passing(ins, j, &with(n, "args", cards), of)
        }
        _ => Err(shape("earlier read")),
    }
}

/// `Matching { filter, objects }` of `objects` `e`: the milled or discarded cards that pass.
fn passing(ins: &[Value], j: usize, n: &Value, e: &Value) -> Swap<Value> {
    crate::fields::read(e);
    let theirs = |how, at| {
        let inner = with(args(n), "objects", mark(e, at, how));
        Ok(Some(mark(&with(n, "args", inner), at, MATCHING)))
    };
    match set_read(ins, j, e)? {
        (p, By::Nobody) if matches!(p.kind, "Mill" | "Discard") => {
            let inner = with(args(n), "objects", mark(e, p.at, ALL));
            Ok(Some(mark(&with(n, "args", inner), p.at, MATCHING)))
        }
        // The part of the loop's player, or of the ability's controller, that passes.
        (p, By::Bound) => theirs(looped(&p, e)?, p.at),
        (p, By::You) if matches!(p.kind, "Discard" | "Sacrifice") => theirs(looped(&p, e)?, p.at),
        _ => Err(shape("earlier read")),
    }
}

/// "Another" card than the permanent you sacrificed (CR 608.2c, 608.2h): the set `n` without those you controlled
/// that the sacrifice moved, so one of yours that another player sacrificed is still among them.
fn other_than_yours(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    let one = a
        .get("excluding")
        .filter(|x| kind(x) == Some("One"))
        .map(args);
    let read = one.filter(|x| kind(x) == Some("Recorded") && null(args(x).get("by")));
    let Some((e, r)) = read.and_then(|x| Some((x, args(x).get("result")?.int()?))) else {
        return Ok(None);
    };
    let Some((at, op)) = mover(ins, j, r, &["Sacrifice"])? else {
        return Ok(None);
    };
    // Of a sacrifice by others alone "the permanent" isn't yours.
    if op.get("players").and_then(kind) != Some("All") {
        return Err(shape("earlier read"));
    }
    crate::fields::read(e);
    let you = node("AbilityController", Value::Null);
    let of = [
        ("phase", Value::Str("Before".to_owned())),
        ("player", you),
        ("result", Value::Int(r)),
    ];
    let of = Value::Obj(of.map(|(k, v)| (k.to_owned(), v)).to_vec());
    // Wrong lowering (scenario mutant): what the others sacrificed is left out too.
    let how = match crate::toggle::on("another-is-no-sacrifice") {
        true => ALL,
        false => HELD,
    };
    let those = mark(&node("MovedBy", of), at, how);
    Ok(Some(with(n, "args", with(a, "excluding", those))))
}

/// `Transition`, bare or in `Matching { filter, .. }`: the cards each player exiled that pass, or [`destroyed_of`].
fn of_those(ins: &[Value], j: usize, n: &Value, e: &Value) -> Swap<Value> {
    if exiled_each(ins, j, e).is_none() {
        return destroyed_of(ins, j, n, e);
    }
    let (p, _) = set_read(ins, j, e)?;
    crate::fields::read(e);
    if kind(n) == Some("Transition") {
        return Ok(Some(mark(n, p.at, ALL)));
    }
    let inner = with(args(n), "objects", mark(e, p.at, ALL));
    Ok(Some(mark(&with(n, "args", inner), p.at, MATCHING)))
}

/// `Matching { controlled by the loop's player, Transition }` of an earlier destroy ("a permanent
/// they controlled was destroyed this way"): as `MovedBy` that player, for they controlled it as
/// it last existed (CR 608.2h).
fn destroyed_of(ins: &[Value], j: usize, n: &Value, e: &Value) -> Swap<Value> {
    let f = args(n).get("filter").unwrap_or(&Value::Null);
    let r = args(e).get("result").and_then(Value::int);
    let before = args(e).get("phase").and_then(Value::str) == Some("Before");
    let theirs = kind(f) == Some("ControlledBy") && matches!(by(Some(args(f))), Ok(By::Bound));
    let Some(r) = r.filter(|_| theirs && before) else {
        return Ok(None);
    };
    let Some((at, _)) = mover(ins, j, r, &["Destroy"])? else {
        return Ok(None);
    };
    crate::fields::read(e);
    let mut of = args(e).obj().unwrap_or(&[]).to_vec();
    of.push(("player".to_owned(), args(f).clone()));
    let kind = ("kind".to_owned(), Value::Str("MovedBy".to_owned()));
    let read = Value::Obj(vec![kind, ("args".to_owned(), Value::Obj(of))]);
    Ok(Some(mark(&read, at, HELD)))
}

/// `ins[..=i]` with the earlier read of instruction `i`'s own `objects` marked, as the body
/// lowers it: what counts its effects. `None` when the objects hold no such read.
pub(in crate::lower) fn prefix(ins: &[Value], i: usize) -> Swap<Vec<Value>> {
    let op = args(&ins[i]).get("operation").unwrap_or(&Value::Null);
    let objects = args(op).get("objects").unwrap_or(&Value::Null);
    if !matching(objects) {
        return Ok(None);
    }
    Ok(resolve(&ins[..i], i, objects)?.map(|read| {
        let op = with(op, "args", with(args(op), "objects", read));
        let mut upto = ins[..=i].to_vec();
        upto[i] = with(&ins[i], "args", with(args(&ins[i]), "operation", op));
        upto
    }))
}

/// Whether `objects` are the cards of an earlier instruction that pass a test ("each
/// creature card milled this way"), marked or not.
pub(in crate::lower) fn matching(objects: &Value) -> bool {
    let of = args(objects).get("objects").and_then(kind);
    kind(objects) == Some("Matching") && matches!(of, Some("Recorded" | "MovedBy" | "Earlier"))
}

/// `ObjectProperty { object: Result { index: 0, result: r } }` of an exile of one top card, or
/// `ObjectProperty { object: Earlier { by: Bound(b), what: "Exiled" } }` of a per-player exile
/// loop: the exiled object as it last existed (CR 400.7j, 608.2h).
fn exiled_card(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    let o = a.get("object").unwrap_or(&Value::Null);
    let known = a.get("information").and_then(Value::str) == Some("CurrentOrLastKnown");
    if !known || prop(a.get("property")).is_err() {
        return Ok(None);
    }
    if kind(o) == Some("Earlier") && args(o).get("what").and_then(Value::str) == Some("Exiled") {
        if !matches!(by(args(o).get("by"))?, By::Bound) {
            return Ok(None);
        }
        let all: usize = ins[..j].iter().map(|x| doers(x, "Exiled")).sum();
        let Some(k) = ins[..j]
            .iter()
            .position(|x| kind(x) == Some("ForEachPlayer") && doers(x, "Exiled") == 1)
            .filter(|_| all == 1)
        else {
            return Ok(None);
        };
        let Some(at) = index(&ins[..k], &ins[..=k])? else {
            return Ok(None);
        };
        crate::fields::read(o);
        return Ok(Some(mark(n, at, HELD)));
    }
    let (Some("Result"), Some(0)) = (kind(o), args(o).get("index").and_then(Value::int)) else {
        return Ok(None);
    };
    let Some(r) = args(o).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some((at, op)) = mover(ins, j, r, &["Move"])? else {
        return Ok(None);
    };
    let p = Producer {
        at,
        kind: "Move",
        op,
    };
    if !p.exiles_top_card() {
        return Ok(None);
    }
    // A card in exile has its own characteristics, as it had in the library.
    crate::lower::before(args(o)).ok_or_else(|| shape("earlier read"))?;
    crate::fields::read(o);
    Ok(Some(mark(n, at, ALL)))
}

/// `ObjectMatches { object: Result { index: 0, phase: Before, result: r }, filter }` ("if an
/// artifact was destroyed this way"): whether instruction `r` moved a permanent that passes
/// the filter as it last existed (CR 608.2c, 608.2h), marked for `found_read::cond`.
///
/// The release writes "if you controlled that permanent" and "if it had counters on it" the
/// same way, and those hold of a target the instruction did not destroy: a test of its
/// controller alone or of its counters refuses `shape:earlier held`. A destroy of one target
/// creature with no further test is "if that creature dies this way", every such text of the
/// release; of any other permanent it is "if that permanent is destroyed this way". After a return to a hand
/// only "a permanent" and "a token" are read here, since a commander its owner puts into the
/// command zone instead (CR 903.9b) was an artifact too; any other test is `m1_l19`'s.
fn was_moved(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    let o = a.get("object").unwrap_or(&Value::Null);
    let of = |k: &str| args(o).get(k);
    if n.get(EFFECT).is_some()
        || kind(o) != Some("Result")
        || of("phase").and_then(Value::str) != Some("Before")
        || of("index").and_then(Value::int) != Some(0)
    {
        return Ok(None);
    }
    let Some(r) = of("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some((at, op)) = mover(ins, j, r, &["Destroy", "Sacrifice", "Move"])? else {
        return Ok(None);
    };
    let f = a.get("filter").unwrap_or(&Value::Null);
    let test = kind(f).or(f.str());
    if let Some(to) = op.get("destination") {
        if !matches!(test, Some("Any" | "Token")) || to.get("OwnersHand").is_none() {
            return Ok(None);
        }
    } else if matches!(test, Some("ControlledBy" | "Counters")) {
        return Err(shape("earlier held"));
    }
    Ok(Some(mark(n, at, MATCHING)))
}

/// `Performed` of an earlier destroy: how many were destroyed. One that can't be destroyed, and
/// one a player chose not to destroy, did not move (CR 608.2c, 702.12b).
fn destroyed(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let Some(r) = args(n).int() else {
        return Ok(None);
    };
    Ok(match crate::lower::result_set::producer(ins, j, n, r)? {
        Some((at, op)) if kind(op) == Some("Destroy") => Some(mark(n, at, ALL)),
        _ => None,
    })
}

/// The one instruction that does `what` before the read `n` in the same arm of the "if" or "may"
/// `ins[j]`, when nothing before that does it too (CR 608.2c): what it moved is named by the index
/// of `ins[j]`, as `result_set` names it. With a result it is the instruction that has it.
fn own_arm<'a>(
    ins: &'a [Value],
    j: usize,
    n: &Value,
    (what, r): (&str, Option<i64>),
) -> Result<Option<Producer<'a>>, Refusal> {
    fn only(v: &Value, what: &str) -> Option<i64> {
        match v {
            Value::Obj(m) => {
                let does = args(v).get("operation").is_some_and(|o| does(o, what));
                let own = (does && kind(v) == Some("Effect")).then(|| args(v).get("result")?.int());
                own.flatten()
                    .or_else(|| m.iter().find_map(|(_, x)| only(x, what)))
            }
            Value::Arr(xs) => xs.iter().find_map(|x| only(x, what)),
            _ => None,
        }
    }
    let at = ins.get(j).filter(|x| kind(x) != Some("Effect"));
    let all: usize = ins.iter().take(j + 1).map(|x| doers(x, what)).sum();
    let r = match r {
        Some(r) => at
            .filter(|x| find(x, r).is_some_and(|o| does(o, what)))
            .map(|_| r),
        None => at.filter(|_| all == 1).and_then(|x| only(x, what)),
    };
    let Some(r) = r else {
        return Ok(None);
    };
    let found = crate::lower::result_set::producer(ins, j, n, r)?;
    Ok(found.and_then(|(at, op)| {
        Some(Producer {
            at,
            kind: kind(op)?,
            op: args(op),
        })
    }))
}

/// `Expr::Earlier`: a measure of what an earlier instruction moved.
fn measured(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    if !null(a.get("filter")) {
        return Err(shape("earlier read"));
    }
    let what = a.get("what").and_then(Value::str);
    let who = by(a.get("by"))?;
    let r = a.get("result").and_then(Value::int);
    let m = a.get("measure").unwrap_or(&Value::Null);
    if what == Some("PutInGraveyard")
        && matches!(who, By::Nobody)
        && r.is_none()
        && m.get("Of").is_some()
        && super::evsubj::in_graveyard_body()
        && ins[..j]
            .iter()
            .map(|x| doers(x, "PutInGraveyard"))
            .sum::<usize>()
            == 0
    {
        return Ok(Some(mark(n, 0, EVENT)));
    }
    let p = match what {
        Some(w) => own_arm(ins, j, n, (w, r))?,
        None => None,
    };
    let p = p.map_or_else(|| producer(ins, j, r, what), Ok)?;
    let how = match (what, who) {
        (Some("Returned"), By::Nobody) if p.to("OwnersHand") && m.str() == Some("Count") => ALL,
        (Some("Returned"), By::You) if p.to("OwnersHand") && m.str() == Some("Count") => YOURS,
        (Some("Milled"), By::Nobody) if m.get("Total").is_some() => ALL,
        (Some("Exiled"), By::Nobody) if m.get("Of").is_some() && p.exiles_top_card() => ALL,
        (Some("Exiled"), By::Nobody) if m.get("Total").is_some() && r.is_some() => ALL,
        _ => return Err(shape("earlier read")),
    };
    Ok(Some(mark(n, p.at, how)))
}

/// The characteristic a measure or a property names.
fn prop(p: Option<&Value>) -> Result<Prop, Refusal> {
    match p.and_then(Value::str) {
        Some("Power") => Ok(Prop::Power),
        Some("Toughness") => Ok(Prop::Toughness),
        Some("ManaValue") => Ok(Prop::ManaValue),
        _ => Err(shape("earlier read")),
    }
}

/// The loop's player a marked `MovedBy`, or the `InSet` around one, names, or the ability's
/// controller.
fn relation(v: &Value) -> Result<Relation, Refusal> {
    let src = match kind(v) {
        Some("ObjectProperty") => args(v).get("object").map(args).unwrap_or(&Value::Null),
        _ => args(v),
    };
    let p = src.get("player").or_else(|| src.get("by"));
    let p = p.unwrap_or(&Value::Null);
    let p = if kind(p) == Some("One") { args(p) } else { p };
    if kind(p) == Some("AbilityController") {
        return Ok(Relation::You);
    }
    args(p)
        .int()
        .and_then(|b| u8::try_from(b).ok())
        .map(Relation::Bound)
        .ok_or_else(|| shape("earlier per player"))
}

/// The objects a marked node names.
pub(in crate::lower) fn moved(v: &Value) -> Result<ObjSet, Refusal> {
    let i = m1_thisway::index(v)?;
    let only = |f| ObjSet::MovedWhere(i, Box::new(f));
    match v.get(HOW).and_then(Value::str) {
        // Wrong lowering (scenario mutant): every player's part is read.
        Some(YOURS) if crate::toggle::on("earlier-yours-reads-all") => Ok(ObjSet::Moved(i)),
        Some(ALL) => Ok(ObjSet::Moved(i)),
        Some(YOURS) => Ok(only(Filter::Owner(Relation::You))),
        // Wrong lowering (scenario mutant): the cards of every player are read.
        Some(THEIRS | HELD) if crate::toggle::on("per-player-reads-all-players") => {
            Ok(ObjSet::Moved(i))
        }
        Some(THEIRS) => {
            let own = Filter::Owner(relation(v)?);
            Ok(only(own))
        }
        Some(HELD) => Ok(ObjSet::MovedBefore(
            i,
            Box::new(Filter::Controller(relation(v)?)),
        )),
        Some(WITHIN) => of_zone(v),
        Some(PICKED) => {
            let b = args(v)
                .get("by")
                .filter(|x| kind(x) == Some("Bound"))
                .and_then(|x| args(x).int())
                .and_then(|b| u8::try_from(b).ok())
                .ok_or_else(|| shape("earlier per player"))?;
            Ok(only(Filter::Controller(Relation::Bound(b))))
        }
        // Wrong lowering (scenario mutant): every moved object passes.
        Some(MATCHING) if crate::toggle::on("earlier-filter-ignored") => Ok(ObjSet::Moved(i)),
        Some(MATCHING) => {
            let f = args(v).get("filter").unwrap_or(&Value::Null);
            let f = crate::lower::filter::filter(f)?;
            // Whose part of them, when the read says so.
            Ok(
                match args(v).get("objects").filter(|e| e.get(HOW).is_some()) {
                    None => only(f),
                    Some(e) => match moved(e)? {
                        ObjSet::MovedWhere(i, w) => ObjSet::MovedWhere(i, and(*w, f)),
                        ObjSet::MovedBefore(i, w) => ObjSet::MovedBefore(i, and(*w, f)),
                        _ => only(f),
                    },
                },
            )
        }
        _ => Err(shape("earlier read")),
    }
}

/// Both filters.
fn and(a: Filter, b: Filter) -> Box<Filter> {
    Box::new(Filter::AllOf(vec![a, b]))
}

/// The marked `ObjectSet` `v`, asked after the lanes (`filter::set`).
pub(in crate::lower) fn set(v: &Value) -> Answer<ObjSet> {
    match kind(v) {
        Some("Matching" | "Zone") if v.get(HOW).is_some() => Some(moved(v)),
        Some("Recorded" | "MovedBy" | "Earlier" | "Affected") if v.get(HOW).is_some() => {
            Some(moved(v))
        }
        _ => super::filter::created_where(v),
    }
}

/// The marked number `v`, asked after the lanes (`filter::number`).
pub(in crate::lower) fn number(v: &Value) -> Answer<Num> {
    let a = args(v);
    let sum = |p: Result<Prop, Refusal>| -> Result<Num, Refusal> {
        // Wrong lowering (scenario mutant): the ability's source is read.
        if crate::toggle::on("earlier-source-read") {
            return Ok(Num::Expr(Box::new(Expr::Of(p?, ObjRef::Source))));
        }
        Ok(Num::Expr(Box::new(Expr::Sum(p?, moved(v)?))))
    };
    match kind(v) {
        Some("ObjectProperty") if v.get(HOW).is_some() => Some(sum(prop(a.get("property")))),
        Some("Performed") if v.get(HOW).is_some() => {
            Some(moved(v).map(|s| Num::Count(Box::new(s))))
        }
        Some("Earlier") if v.get(HOW).and_then(Value::str) == Some(EVENT) => {
            let m = a.get("measure").unwrap_or(&Value::Null);
            let obj = if crate::toggle::on("earlier-source-read") {
                ObjRef::Source
            } else {
                ObjRef::EventSubject
            };
            Some(prop(m.get("Of")).map(|p| Num::Expr(Box::new(Expr::Of(p, obj)))))
        }
        Some("Earlier") if v.get(HOW).is_some() => {
            let m = a.get("measure").unwrap_or(&Value::Null);
            Some(match m.str() {
                Some("Count") => moved(v).map(|s| Num::Count(Box::new(s))),
                _ => sum(prop(m.get("Total").or_else(|| m.get("Of")))),
            })
        }
        _ => None,
    }
}
