//! `gx-front::lower::lanes::sb_affected`: "untap them" after an effect on a
//! set (CR 608.2c, 701.26b), a reason the single-blocker census ranked
//! (sb-run7).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `CreateContinuousEffect { affected: Objects(S), result: r }`, then `SetTapped { Affected(r), tapped: false }` | the effect as it lowers alone, then `Effect::Untap(S)` |
//!
//! "Creatures target player controls get +2/+2 until end of turn. Untap
//! them." The second instruction names the objects the first affected; its
//! set is the first's own, read again as the second resolves (CR 608.2c).
//! That is the same group while nothing between the two moves it, which is
//! why an effect that changes control, a union of sets and a reference to
//! any other instruction keep the `ObjectSet::Affected` refusal. The kind is
//! exempted only inside an ability whose every `Affected` reference is such
//! an untap ([`exempt`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::set;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers: none; `ObjectSet::Affected` is
/// [`exempt`]ed inside the untap shape only.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption (the untap is matched in
/// [`untap`], asked from `lanes::m1_t15::pair`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The set an earlier `CreateContinuousEffect` with result `r` affects, when
/// it is one plain set whose members the effect does not move.
fn affected_set(before: &[Value], r: i64) -> Option<&Value> {
    let inst = before.iter().find(|i| {
        kind(i) == Some("Effect") && at(args(i), "result").int() == Some(r)
    })?;
    let op = at(args(inst), "operation");
    if kind(op) != Some("CreateContinuousEffect") {
        return None;
    }
    let o = args(op);
    let objects = at(at(o, "affected"), "Objects");
    let moves = at(o, "changes").arr()?.iter().any(|c| {
        matches!(kind(c), Some("SetController" | "SetControllerOf"))
    });
    (kind(objects) != Some("Union") && !objects.is_null() && !moves).then_some(objects)
}

/// The reference `ins[at]` makes, when it is an untap of `Affected(r)`.
fn untap_of(ins: &[Value], at_: usize) -> Option<&Value> {
    let inst = ins.get(at_)?;
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = at(args(inst), "operation");
    let o = args(op);
    let objects = at(o, "objects");
    if kind(op) != Some("SetTapped")
        || kind(objects) != Some("Affected")
        || !matches!(at(o, "tapped"), Value::Bool(false))
    {
        return None;
    }
    affected_set(&ins[..at_], args(objects).int()?)
}

/// Lowers the untap at `ins[at]` to `Effect::Untap` of the affected set;
/// `None` for any other instruction.
pub(crate) fn untap(ins: &[Value], at_: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let objects = untap_of(ins, at_)?;
    Some((1, set(objects).map(Effect::Untap)))
}

/// Whether every `Affected` set in ability `a` is an untap [`untap`] lowers.
fn exempt(a: &Value, k: &str) -> bool {
    k == "ObjectSet::Affected" && {
        let mut n = [0; 2];
        tally(a, &mut n);
        n[0] > 0 && n[0] == n[1]
    }
}

/// Counts the `Affected` references under `v` (`n[0]`) and the instructions
/// that are a lowered untap of one (`n[1]`).
fn tally(v: &Value, n: &mut [usize; 2]) {
    match v {
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                n[1] += usize::from(untap_of(xs, i).is_some());
                tally(x, n);
            }
        }
        Value::Obj(kv) => {
            n[0] += usize::from(kind(v) == Some("Affected"));
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        _ => {}
    }
}
