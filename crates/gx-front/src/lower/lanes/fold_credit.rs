//! `gx-front::lower::lanes::fold_credit`: the census credit of an ability a
//! lane lowered from a copy in which some instructions were folded into one
//! (#3536). Helper of `m1p_impulse` and `reveal_top`; it lowers no parser
//! kind of its own.
//!
//! A fold makes the copy's instruction list shorter than the original's, so
//! [`crate::fields::read_rewritten`] stops there. [`lowered`] lines the two
//! lists up again, a folded instruction standing for the originals the lane's
//! [`Folded`] names, and credits each other instruction from its copy as
//! `m1_thisway::lowered_copy` credits a copy of the same length: a member is
//! read only when the lowering read its counterpart. Lists that do not line
//! up exactly get no credit.
//!
//! | Lane | Folded instruction | Originals |
//! |---|---|---|
//! | `m1p_impulse` | `ImpulseExile`, alone or the one body instruction of a loop or a choice | the exile, the pick when there was one, the permission ([`impulse`]) |
//! | `reveal_top` | the `If` of a pick of the revealed card, or the `If`/`Optional` of an optional top-card look/reveal | the `ChooseObjects` and its `Move`, or the `PayCost` and its `If` ([`pick`]) |
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1p_impulse::OP;
use super::reveal_top::{LOOK_TOP, PAY_OP};
use crate::fields::{Mark, mark, read_rewritten};
use crate::json::Value;
use crate::lower::Refusal;
use crate::lower::ability::ability as lower_ability;
use gx_ir::ability::Ability;

/// The parser kinds this lane lowers: none.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none; the folding lanes ask [`lowered`].
pub const HOOKS: Hooks = Hooks::NONE;

/// Matched fold span: original instructions consumed, plus an optional inner
/// `(orig_sub, copy_sub)` instruction pair to align recursively.
pub(super) type Match<'a> = (usize, Option<(&'a [Value], &'a [Value])>);

/// How many original instructions, from the first of `rest`, the copy's
/// instruction `c` stands for, plus an optional inner `(orig_sub, copy_sub)`
/// pair to align recursively; `None` when it stands for one, unfolded.
pub(super) type Folded = for<'a> fn(c: &'a Value, rest: &'a [Value]) -> Option<Match<'a>>;

/// The shared lowering of `copy`, a lane's rewrite of `a` with instructions
/// folded as `folded` says; once it lowers, each member of `a` whose
/// counterpart the lowering read is read.
pub(super) fn lowered(a: &Value, copy: &Value, folded: Folded) -> Result<Ability, Refusal> {
    let since = mark();
    let out = lower_ability(copy);
    if out.is_ok() {
        credit(since, a, copy, folded);
    }
    out
}

/// Member `k` of `v`, found without a read (`Value::get` credits).
fn raw<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.obj()?.iter().find(|(n, _)| n == k).map(|(_, x)| x)
}

/// The kind of `v`, found without a read.
fn raw_kind(v: &Value) -> Option<&str> {
    raw(v, "kind")?.str()
}

/// The operation kind of an `Effect` instruction `v`, found without a read.
fn op_kind(v: &Value) -> Option<&str> {
    (raw_kind(v) == Some("Effect")).then(|| raw_kind(raw(raw(v, "args")?, "operation")?))?
}

/// The arguments of a folded `ImpulseExile` instruction `x`.
fn impulse_op(x: &Value) -> Option<&Value> {
    let o = raw(raw(x, "args")?, "operation")?;
    (raw_kind(o) == Some(OP)).then(|| raw(o, "args"))?
}

/// `m1p_impulse`'s fold: the exile, a pick when there was one, and the
/// permission, alone or as the one body instruction of a loop or a choice.
pub(super) fn impulse<'a>(c: &'a Value, _: &'a [Value]) -> Option<Match<'a>> {
    let body = || raw(raw(c, "args")?, "body").and_then(|b| raw(b, "instructions"));
    let one = match body().and_then(Value::arr) {
        Some([x]) => impulse_op(x),
        _ => None,
    };
    let a = impulse_op(c).or(one)?;
    Some((
        2 + usize::from(matches!(raw(a, "choose_one"), Some(Value::Bool(true)))),
        None,
    ))
}

/// Inner body instructions of a folded `[PayCost, If]` instruction `c`.
fn pay_fold_body(c: &Value) -> Option<&[Value]> {
    let opt = match raw_kind(c)? {
        "Optional" => c,
        "If" => match raw(raw(raw(c, "args")?, "then")?, "instructions")?.arr()? {
            [o] if raw_kind(o) == Some("Optional") => o,
            _ => return None,
        },
        _ => return None,
    };
    let ins = raw(raw(raw(opt, "args")?, "body")?, "instructions")?.arr()?;
    (ins.len() >= 2 && matches!(op_kind(&ins[0]), Some(LOOK_TOP | PAY_OP | "Reveal")))
        .then_some(&ins[1..])
}

/// `reveal_top`'s folds: a pick of the revealed card and its move, as one `If`,
/// or an optional top-card look/reveal `PayCost` and its `If(PaymentChosen)`.
pub(super) fn pick<'a>(c: &'a Value, rest: &'a [Value]) -> Option<Match<'a>> {
    if let [p, iff, ..] = rest
        && op_kind(p) == Some("PayCost")
        && raw_kind(iff) == Some("If")
        && let Some(c_body) = pay_fold_body(c)
    {
        let o_body = raw(raw(raw(iff, "args")?, "then")?, "instructions")?.arr()?;
        return Some((2, Some((o_body, c_body))));
    }
    let pair = matches!(
        rest,
        [p, m, ..] if op_kind(p) == Some("ChooseObjects") && op_kind(m) == Some("Move")
    );
    (raw_kind(c) == Some("If") && pair).then_some((2, None))
}

/// Credits `o` from `c`, then each instruction list under them a fold shortened.
fn credit(since: Mark, o: &Value, c: &Value, folded: Folded) {
    read_rewritten(since, o, c);
    nested(since, o, c, folded);
}

/// The instruction lists under `o` and `c` a fold made differ in length, lined up.
fn nested(since: Mark, o: &Value, c: &Value, folded: Folded) {
    match (o, c) {
        (Value::Obj(m), Value::Obj(_)) => {
            for (k, v) in m {
                let Some(w) = raw(c, k) else { continue };
                match (k.as_str(), v.arr(), w.arr()) {
                    ("instructions", Some(os), Some(cs)) if os.len() != cs.len() => {
                        align(since, os, cs, folded);
                    }
                    _ => nested(since, v, w, folded),
                }
            }
        }
        (Value::Arr(os), Value::Arr(cs)) if os.len() == cs.len() => {
            os.iter().zip(cs).for_each(|(v, w)| nested(since, v, w, folded));
        }
        _ => {}
    }
}

/// Lines up `os` with its folded copy `cs` and credits each other instruction;
/// nothing when the two do not line up exactly.
fn align(since: Mark, os: &[Value], cs: &[Value], folded: Folded) {
    let (mut i, mut pairs, mut inner) = (0, Vec::with_capacity(cs.len()), Vec::new());
    for c in cs {
        match folded(c, os.get(i..).unwrap_or(&[])) {
            Some((n, sub)) => {
                if let Some(pair) = sub {
                    inner.push(pair);
                }
                i += n;
            }
            None => {
                let Some(o) = os.get(i) else { return };
                pairs.push((o, c));
                i += 1;
            }
        }
    }
    if i == os.len() {
        pairs.into_iter().for_each(|(o, c)| credit(since, o, c, folded));
        inner.into_iter().for_each(|(o, c)| align(since, o, c, folded));
    }
}
