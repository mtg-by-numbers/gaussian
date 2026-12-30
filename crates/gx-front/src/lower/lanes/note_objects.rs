//! `gx-front::lower::lanes::note_objects`: a set of permanents noted once and
//! acted on by the instructions after it (CR 608.2c, 611.2c, 122.6, 701.26b).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `NoteObjects { S }` into `r`, then uses of `Selected(r)`: `PutCounters`, a `CreateContinuousEffect` until end of turn or until your next turn that grants keywords or pumps, a skipped untap step, the next one or for as long as the source remains tapped, `SetTapped`, a `GainLife` of their number | each use as it lowers alone, with `S` for `Selected(r)`; the note makes no effect |
//!
//! "Put a counter on each creature you control. Those creatures gain a
//! keyword until end of turn." Each use names the noted set, read again as
//! that use resolves. That is the same group only while nothing between the
//! note and the use can change who is in it, so the noted filter must hold
//! nothing but tests a use cannot change ([`filter_ok`], an allow list): card
//! type, supertype, subtype, colour or not that colour, controller, token, "not the source" and
//! "has not attacked or entered this turn". A filter that reads power,
//! toughness, a counter, a keyword, tapped or another object's state keeps
//! `Operation::NoteObjects`, as does a note whose result a later instruction
//! reads in any other way, a use that is not in the list, and a number that
//! reads the noted set. No state-based action runs between two instructions
//! of one resolution (CR 704.3), so nothing leaves the set either. The
//! continuous effect locks its objects as it is made (CR 611.2c): a creature
//! that enters later has neither counter nor keyword.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_thisway::with;
use crate::json::Value;
use crate::lower::{Refusal, args, effects, kind};
use gx_ir::continuous::Duration;
use gx_ir::effect::Effect;

/// This lane's hooks: none ([`run`] is asked from `lower::ability::instructions`).
pub const HOOKS: Hooks = Hooks::NONE;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn is_kind(v: &Value, k: &str) -> bool {
    kind(v) == Some(k)
}

/// Whether `v` is `Selected(r)`.
fn selected(v: &Value, r: i64) -> bool {
    is_kind(v, "Selected") && args(v).int() == Some(r)
}

/// How many `Selected(r)` references lie under `v`.
fn refs(v: &Value, r: i64) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(|x| refs(x, r)).sum(),
        Value::Obj(kv) => {
            usize::from(selected(v, r)) + kv.iter().map(|(_, x)| refs(x, r)).sum::<usize>()
        }
        _ => 0,
    }
}

/// The one-player sets a controller test may name: the ability's controller
/// or their opponents.
fn who_ok(v: &Value) -> bool {
    matches!(kind(v), Some("One" | "Opponents" | "OpponentsOf")) && is_kind(args(v), "AbilityController")
}

/// "Has not happened this turn" over the candidate: `Not(Compare(EventHistory
/// of an attack or an arrival of the candidate this turn, at least once))`.
fn history_ok(v: &Value) -> bool {
    let c = args(v);
    if !is_kind(v, "Condition") || !is_kind(c, "Not") || !is_kind(args(c), "Compare") {
        return false;
    }
    let cmp = args(args(c));
    let left = at(cmp, "left");
    let h = args(left);
    let test = at(cmp, "test");
    let ev = at(h, "event");
    let same = |o: &Value| is_kind(o, "SameObject") && is_kind(args(o), "Candidate");
    let event_ok = ev.get("Object").is_some_and(|o| {
        at(o, "event").str() == Some("Attacks") && same(at(o, "objects"))
    }) || ev.get("ZoneChange").is_some_and(|z| {
        at(z, "from").is_null() && at(z, "to").str() == Some("Battlefield") && same(at(z, "objects"))
    });
    is_kind(left, "EventHistory")
        && event_ok
        && at(h, "measure").str() == Some("Occurrences")
        && at(h, "window").str() == Some("ThisTurn")
        && is_kind(test, "Compare")
        && at(args(test), "comparison").str() == Some("GreaterOrEqual")
        && is_kind(at(args(test), "value"), "Constant")
        && args(at(args(test), "value")).int() == Some(1)
}

/// The allow list over the parser's filter kinds: only tests no use of this
/// lane changes (CR 205, 208, 110.2, 109.3: type, supertype, subtype, colour,
/// controller, token) plus "attacking" and the two turn histories.
fn filter_ok(v: &Value) -> bool {
    match kind(v) {
        Some("AllOf") => args(v).arr().is_some_and(|xs| !xs.is_empty() && xs.iter().all(filter_ok)),
        Some("CardType" | "Supertype" | "Subtype" | "Color") => args(v).str().is_some(),
        Some("Token" | "Attacking") => true,
        Some("ControlledBy") => who_ok(args(v)),
        Some("Not") => {
            let a = args(v);
            (is_kind(a, "SameObject") && is_kind(args(a), "Source"))
                || (is_kind(a, "Color") && filter_ok(a))
        }
        Some("Condition") => history_ok(v),
        _ => false,
    }
}

/// The noted set: permanents on the battlefield under an allowed filter.
fn set_ok(v: &Value) -> bool {
    let z = args(v);
    is_kind(v, "Zone")
        && at(z, "kind").str() == Some("Permanent")
        && at(z, "scope").obj().is_some_and(|m| {
            matches!(m, [(k, s)] if k == "Shared" && s.str() == Some("Battlefield"))
        })
        && filter_ok(at(z, "filter"))
}

/// An effect instruction's operation and its arguments.
fn operation(inst: &Value) -> Option<(&str, &Value)> {
    if !is_kind(inst, "Effect") {
        return None;
    }
    let op = at(args(inst), "operation");
    Some((kind(op)?, args(op)))
}

/// Whether `change` is a keyword grant or a fixed pump.
fn change_ok(c: &Value) -> bool {
    match kind(c) {
        Some("GrantKeyword") => args(c).obj().is_some(),
        Some("Pump") => {
            let a = args(c);
            is_kind(at(a, "power"), "Constant") && is_kind(at(a, "toughness"), "Constant")
        }
        _ => false,
    }
}

/// Whether the continuous effect `o` keeps its objects from untapping during their controllers'
/// next untap step, or for as long as the source remains tapped (CR 611.2b, 502.3).
fn held_tapped(o: &Value) -> bool {
    let d = at(o, "duration");
    (effects::while_source_tapped(d) || d.str() == Some("DuringControllersNextUntapStep"))
        && at(o, "evaluation").str() == Some("LiveObjects")
        && at(o, "changes").arr().is_some_and(|cs| {
            matches!(cs, [c] if is_kind(c, "Rule") && args(c).get("UntapStep").is_some())
        })
}

/// Whether `inst` is a use of `Selected(r)` this lane takes. `first` is the
/// use right after the note: its number may be counted, any later one is
/// fixed (an earlier use could change what a count reads).
fn use_ok(inst: &Value, r: i64, first: bool) -> bool {
    let Some((k, o)) = operation(inst) else {
        return false;
    };
    let expect = match k {
        "PutCounters" => {
            let Some(ps) = at(o, "placements").arr().filter(|p| !p.is_empty()) else {
                return false;
            };
            let plain = ps.iter().all(|p| {
                let to = at(p, "recipients");
                is_kind(to, "Objects")
                    && selected(args(to), r)
                    && at(p, "selection").is_null()
                    && (first || is_kind(at(p, "amount"), "Constant"))
            });
            if !plain {
                return false;
            }
            ps.len()
        }
        "CreateContinuousEffect" => {
            let changes = at(o, "changes").arr().unwrap_or(&[]);
            // CR 611.2a, 611.2c: the noted group keeps it until the turn, or your next turn, says.
            let clocked = matches!(
                effects::clock(at(o, "duration")),
                Some(Duration::EndOfTurn | Duration::UntilYourNextTurn)
            );
            let snapshot = clocked
                && at(o, "evaluation").str() == Some("Snapshot")
                && !changes.is_empty()
                && changes.iter().all(change_ok);
            let ok = matches!(at(o, "affected").obj(), Some([(k, s)]) if k == "Objects" && selected(s, r))
                && (snapshot || held_tapped(o));
            if !ok {
                return false;
            }
            1
        }
        "SetTapped" => {
            if !selected(at(o, "objects"), r) || !matches!(at(o, "tapped"), Value::Bool(_)) {
                return false;
            }
            1
        }
        // CR 608.2c: "for each of those creatures" is their number, which no use changes.
        "GainLife" => {
            let n = at(o, "amount");
            if !is_kind(n, "CountObjects") || !selected(args(n), r) {
                return false;
            }
            1
        }
        _ => return false,
    };
    // Every reference is one of the positions checked above.
    refs(inst, r) == expect
}

/// A matched chain: the note's result and set, and how many instructions the
/// note and its uses are.
struct Chain<'a> {
    r: i64,
    set: &'a Value,
    used: usize,
}

/// The chain at `ins[i]`: a note of a permanent set into `r`, at least one
/// use right after it, and no other instruction after them that names `r`.
fn chain(ins: &[Value], i: usize) -> Option<Chain<'_>> {
    let (k, o) = operation(ins.get(i)?)?;
    if k != "NoteObjects" {
        return None;
    }
    let r = at(args(&ins[i]), "result").int()?;
    let set = at(o, "objects");
    if !set_ok(set) {
        return None;
    }
    let mut j = i + 1;
    while ins.get(j).is_some_and(|u| use_ok(u, r, j == i + 1)) {
        j += 1;
    }
    let none_after = ins[j..].iter().all(|x| refs(x, r) == 0);
    (j > i + 1 && none_after).then_some(Chain {
        r,
        set,
        used: j - i,
    })
}

/// The use `u` with the noted set in the place of `Selected(r)`. The note names one group, so
/// an effect on it is a snapshot whatever its evaluation says (CR 611.2c).
fn used(u: &Value, r: i64, set: &Value) -> Value {
    let new = subst(u, r, set);
    if !operation(u).is_some_and(|(_, o)| held_tapped(o)) {
        return new;
    }
    let (a, op) = (args(&new), at(args(&new), "operation"));
    let once = with(args(op), "evaluation", Value::Str("Snapshot".into()));
    with(&new, "args", with(a, "operation", with(op, "args", once)))
}

/// `v` with each `Selected(r)` replaced by `set`.
fn subst(v: &Value, r: i64, set: &Value) -> Value {
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| subst(x, r, set)).collect()),
        Value::Obj(_) if selected(v, r) => set.clone(),
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(n, x)| (n.clone(), subst(x, r, set))).collect()),
        _ => v.clone(),
    }
}

/// The effects of the chain at `ins[i]` and the instructions it uses, or
/// `None` for any other instruction (CR 608.2c, 611.2c).
pub(crate) fn run(ins: &[Value], i: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let c = chain(ins, i)?;
    let lost = |d: &Value| {
        let next = effects::clock(d) == Some(Duration::UntilYourNextTurn);
        next && crate::toggle::on("noted-group-ends-with-the-turn")
    };
    let mut uses: Vec<Value> = ins[i + 1..i + c.used]
        .iter()
        .map(|u| used(u, c.r, c.set))
        // Wrong compile (scenario mutant): what lasts until your next turn ends with this one.
        .map(|u| match operation(&u) {
            Some((_, o)) if lost(at(o, "duration")) => {
                let (a, op) = (args(&u), at(args(&u), "operation"));
                let o = with(o, "duration", Value::Str("EndOfTurn".into()));
                with(&u, "args", with(a, "operation", with(op, "args", o)))
            }
            _ => u,
        })
        .collect();
    // Wrong compile (scenario mutant): the last use of the noted set is lost.
    if uses.len() > 1 && crate::toggle::on("noted-set-second-use-dropped") {
        uses.pop();
    }
    Some((c.used, crate::lower::ability::instructions(&uses)))
}
