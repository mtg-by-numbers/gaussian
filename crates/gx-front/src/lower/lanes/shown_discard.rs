//! `gx-front::lower::lanes::shown_discard`: a player shows cards of their hand and another
//! chooses among them what is discarded, where [`Discard::ChosenFromHand`] cannot say it
//! (CR 608.2d, 609.3, 701.20a, 701.20e, 701.9a).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `RevealFromHand { actor: One(p), count: n }`, `ChooseObjects { Observed, AsManyAsCan k }`, `DiscardObjects { Selected }` | `Discard::ChosenFromShown { shown: Some(n), .. }` | 701.20a, 608.2d |
//! | `Reveal` or `LookAt` of p's hand, `ChooseObjects { AsManyAsCan X, or as many as were discarded }`, `DiscardObjects` | `ChosenFromShown { shown: None, .. }` | 608.2d, 609.3 |
//! | the same with `UpTo k`, or the choice and the discard in an `Optional` of the controller | `ChosenFromShown { upto: true, .. }`: one pick list, no yes or no before it | 608.2d |
//! | what follows the discard in that `Optional` | `Effect::If` on the count discarded | 608.2c |
//!
//! A whole hand with a fixed, compulsory count stays `super::hand_discard`'s,
//! which is asked first. A count read from anything else (counters on a
//! permanent) refuses by name: the parser writes "up to" as "as many as" there.
//! The kinds are exempted by `super::picked_discard`, which asks [`run`].
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use super::hand_discard::{
    UNUSED, discard_selected, effect_op, field, is_observed_hand, keys, lower_hand_filter,
    reads_any, reveal_or_look_hand,
};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::filter::{number, player_ref};
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// None: `super::picked_discard` exempts a run's kinds.
pub const KINDS: &[&str] = &[];

/// No hook: `super::picked_discard` asks [`run`].
pub const HOOKS: Hooks = Hooks::NONE;

/// What the first instruction shows.
struct Shown<'a> {
    result: u64,
    /// `None` is the whole hand.
    count: Option<&'a Value>,
    reveal: bool,
    from: &'a Value,
}

fn shown(inst: &Value) -> Option<Shown<'_>> {
    if let Some((result, reveal, from)) = reveal_or_look_hand(inst) {
        return Some(Shown {
            result,
            count: None,
            reveal,
            from,
        });
    }
    let (result, "RevealFromHand", a) = effect_op(inst)? else {
        return None;
    };
    let actor = field(a, "actor");
    (keys(a, &["actor", "at_random", "cards", "count"])
        && field(a, "at_random") == &Value::Bool(false)
        && kind(field(a, "cards")) == Some("Any")
        && kind(actor) == Some("One")
        && result < UNUSED)
        .then(|| Shown {
            result,
            count: Some(field(a, "count")),
            reveal: true,
            from: args(actor),
        })
}

/// The choice among the cards shown and the discard of it: its result, its
/// count and whether fewer may be chosen, and the test on a card.
struct Pick<'a> {
    result: u64,
    discard: u64,
    count: &'a Value,
    upto: bool,
    filter: Option<&'a Value>,
}

fn pick<'a>(choose: &'a Value, discard: &'a Value, r0: u64) -> Option<Pick<'a>> {
    let (result, "ChooseObjects", a) = effect_op(choose)? else {
        return None;
    };
    if result >= UNUSED
        || !keys(a, &["constraints", "count", "objects", "player"])
        || !field(a, "constraints").arr().is_some_and(<[_]>::is_empty)
        || kind(field(a, "player")) != Some("AbilityController")
    {
        return None;
    }
    let n = field(a, "count");
    let upto = keys(n, &["UpTo"]);
    let count = n.get("UpTo").or_else(|| n.get("AsManyAsCan"))?;
    let objects = field(a, "objects");
    let filter = if kind(objects) == Some("Matching") {
        let m = args(objects);
        if !keys(m, &["filter", "objects"]) || !is_observed_hand(field(m, "objects"), r0) {
            return None;
        }
        Some(field(m, "filter"))
    } else {
        is_observed_hand(objects, r0).then_some(None)?
    };
    Some(Pick {
        result,
        discard: discard_selected(discard, result)?,
        count,
        upto,
        filter,
    })
}

/// The body of an `Optional` the ability's controller decides.
fn optional(inst: &Value) -> Option<&[Value]> {
    let a = (kind(inst) == Some("Optional")).then(|| args(inst))?;
    (keys(a, &["body", "decider"]) && kind(field(a, "decider")) == Some("AbilityController"))
        .then(|| field(a, "body").get("instructions").and_then(Value::arr))?
}

/// Whether the count is one the parser writes as the text says it: a number,
/// the announced X, or the cards an earlier instruction discarded.
fn counted(n: &Value) -> bool {
    match kind(n) {
        Some("Constant" | "AnnouncedX") => true,
        Some("CountObjects") => kind(args(n)) == Some("Transition"),
        _ => false,
    }
}

/// Lowers the run that starts at `ins[at]` when it is one of this lane's
/// (module docs): how many instructions it takes, and the effects.
pub(super) fn run(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let first = shown(ins.get(at)?)?;
    let second = ins.get(at + 1)?;
    let (p, may, rest, used) = match optional(second) {
        Some([choose, discard, rest @ ..]) => (pick(choose, discard, first.result)?, true, rest, 2),
        Some(_) => return None,
        None => (pick(second, ins.get(at + 2)?, first.result)?, false, &[][..], 3),
    };
    let upto = p.upto || may;
    // `super::hand_discard`'s own shape.
    if first.count.is_none() && !upto && kind(p.count) == Some("Constant") {
        return None;
    }
    let live = (p.discard < UNUSED).then_some(p.discard);
    let read = |xs: &[Value]| {
        xs.iter()
            .any(|x| reads_any(x, first.result, p.result, live))
    };
    if read(rest) || read(ins.get(at + used..)?) {
        return None;
    }
    let lowered = effect(&first, &p, upto).and_then(|e| {
        let mut out = vec![e];
        if !rest.is_empty() {
            out.push(after(ins, at, rest)?);
        }
        Ok(out)
    });
    Some((used, lowered))
}

fn effect(first: &Shown<'_>, p: &Pick<'_>, upto: bool) -> Result<Effect, Refusal> {
    if !counted(p.count) {
        return Err(shape("count of shown cards"));
    }
    let from = player_ref(first.from)?;
    let filter = p
        .filter
        .map_or(Ok(Filter::Any), |f| lower_hand_filter(f, from))?;
    Ok(Effect::Discard(Box::new(Discard::ChosenFromShown {
        chooser: gx_ir::filter::PlayerRef::You,
        from,
        shown: first.count.map(number).transpose()?,
        filter,
        count: number(p.count)?,
        upto,
        reveal: first.reveal,
    })))
}

/// Whether `v` holds a run whose "if you do" steps stand where [`after`] would count wrong: in
/// a branch, or in a body an intervening "if" or a filtered event puts one effect before. The
/// ability then keeps the refusals of its kinds.
pub(super) fn misplaced(v: &Value) -> bool {
    misplaced_in(v, false)
}

/// [`misplaced`], `inner` when `v` stands in such a place.
fn misplaced_in(v: &Value, inner: bool) -> bool {
    match v {
        Value::Obj(m) => {
            let list = v.get("instructions").and_then(Value::arr);
            let steps = |ins: &[Value], i: usize| {
                let some = ins.get(i + 1).and_then(optional);
                some.is_some_and(|b| b.len() > 2) && run(ins, i).is_some()
            };
            let led = !null(v.get("intervening_if"))
                || v.get("event")
                    .is_some_and(|e| crate::lower::flow::filtered(e).is_some());
            let here = inner && list.is_some_and(|l| (0..l.len()).any(|i| steps(l, i)));
            here || m
                .iter()
                .any(|(_, x)| misplaced_in(x, inner || led || list.is_some()))
        }
        Value::Arr(xs) => xs.iter().any(|x| misplaced_in(x, inner)),
        _ => false,
    }
}

/// `steps`, done when the run at `at` discarded a card (CR 608.2c).
fn after(ins: &[Value], at: usize, steps: &[Value]) -> Result<Effect, Refusal> {
    let i = u8::try_from(instructions(&ins[..at])?.len()).map_err(|_| shape("this way source"))?;
    let n = Num::Count(Box::new(ObjSet::Moved(i)));
    Ok(Effect::If {
        cond: Cond::Compare(n, Cmp::Ge, Num::Fixed(1)),
        then: instructions(steps)?,
        otherwise: vec![],
    })
}
