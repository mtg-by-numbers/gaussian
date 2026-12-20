//! `gx-front::lower::lanes::m1p_impulse_fold`: the census credit of an
//! ability `m1p_impulse` lowered from a copy whose exile-and-permission pairs
//! are folded into one `ImpulseExile` instruction each (#3536). Helper of
//! `m1p_impulse`; it lowers no parser kind of its own.
//!
//! A fold makes the copy's instruction list shorter than the original's, so
//! [`crate::fields::read_rewritten`] stops there. [`lowered`] lines the two
//! lists up again (a folded instruction stands for the exile, the pick when
//! there was one, and the permission) and credits each other instruction from
//! its copy, as `m1_thisway::lowered_copy` credits a copy of the same length:
//! a member is read only when the lowering read its counterpart.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1p_impulse::OP;
use crate::fields::{Mark, mark, read_rewritten};
use crate::json::Value;
use crate::lower::Refusal;
use crate::lower::ability::ability as lower_ability;
use gx_ir::ability::Ability;

/// The parser kinds this lane lowers: none.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none; `m1p_impulse` asks [`lowered`].
pub const HOOKS: Hooks = Hooks::NONE;

/// The shared lowering of `copy`, `m1p_impulse`'s rewrite of `a`; once it
/// lowers, each member of `a` whose counterpart the lowering read is read.
pub(super) fn lowered(a: &Value, copy: &Value) -> Result<Ability, Refusal> {
    let since = mark();
    let out = lower_ability(copy);
    if out.is_ok() {
        credit(since, a, copy);
    }
    out
}

/// Member `k` of `v`, found without a read (`Value::get` credits).
fn raw<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.obj()?.iter().find(|(n, _)| n == k).map(|(_, x)| x)
}

/// The original instructions a folded copy instruction stands for: the exile,
/// a pick when there was one, and the permission; alone or as the one body
/// instruction of a loop or a choice. `None` for any other instruction.
fn folded(c: &Value) -> Option<usize> {
    let body = || raw(raw(c, "args")?, "body").and_then(|b| raw(b, "instructions"));
    let one = match body().and_then(Value::arr) {
        Some([x]) => op(x),
        _ => None,
    };
    let a = op(c).or(one)?;
    Some(2 + usize::from(matches!(raw(a, "choose_one"), Some(Value::Bool(true)))))
}

/// The arguments of a folded `ImpulseExile` instruction `x`.
fn op(x: &Value) -> Option<&Value> {
    let o = raw(raw(x, "args")?, "operation")?;
    (raw(o, "kind")?.str() == Some(OP)).then(|| raw(o, "args"))?
}

/// Credits `o` from `c`, then each instruction list under them a fold shortened.
fn credit(since: Mark, o: &Value, c: &Value) {
    read_rewritten(since, o, c);
    nested(since, o, c);
}

/// The instruction lists under `o` and `c` a fold made differ in length, lined up.
fn nested(since: Mark, o: &Value, c: &Value) {
    match (o, c) {
        (Value::Obj(m), Value::Obj(_)) => {
            for (k, v) in m {
                let Some(w) = raw(c, k) else { continue };
                match (k.as_str(), v.arr(), w.arr()) {
                    ("instructions", Some(os), Some(cs)) if os.len() != cs.len() => {
                        align(since, os, cs);
                    }
                    _ => nested(since, v, w),
                }
            }
        }
        (Value::Arr(os), Value::Arr(cs)) if os.len() == cs.len() => {
            os.iter().zip(cs).for_each(|(v, w)| nested(since, v, w));
        }
        _ => {}
    }
}

/// Lines up `os` with its folded copy `cs` and credits each other instruction;
/// nothing when the two do not line up exactly.
fn align(since: Mark, os: &[Value], cs: &[Value]) {
    let (mut i, mut pairs) = (0, Vec::with_capacity(cs.len()));
    for c in cs {
        match folded(c) {
            Some(n) => i += n,
            None => {
                let Some(o) = os.get(i) else { return };
                pairs.push((o, c));
                i += 1;
            }
        }
    }
    if i == os.len() {
        pairs.into_iter().for_each(|(o, c)| credit(since, o, c));
    }
}
