//! `gx-front::lower::lanes::sb_ctype`: "choose a creature type" as the
//! ability resolves (CR 608.2d, 205.3m), a reason the single-blocker census
//! ranked (sb-run9).
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `ChooseValue { kind: CreatureType, choosers: One(AbilityController), options: [], count: Exactly 1 }` | [`Effect::ChooseCreatureType`] |
//!
//! "Choose a creature type. Destroy all creatures that aren't of the chosen
//! type", "creatures of the creature type of your choice get +2/+2 until end
//! of turn", "draw a card for each permanent you control of that type". The
//! instructions after it already read the choice as `Chosen(CreatureType)`,
//! which lowers to `Filter::ChosenType` (`lower::filter`); the engine keeps
//! the answer on the resolving spell or ability (CR 607.2). Any other chooser
//! ("each player chooses", a bound player), option list or term keeps the
//! refusal, and the kind `Operation::ChooseValue` is exempted only inside an
//! ability whose every `ChooseValue` is this shape with its result unread
//! ([`exempt`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind};
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers: none; `Operation::ChooseValue` is
/// [`exempt`]ed inside the creature-type shape only.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the operation and the census exemption.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// A result number at or above this is not read by a later instruction.
const UNUSED: u64 = 0x8000_0000;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is absent, `null`, `false` or the empty array.
fn empty(v: &Value) -> bool {
    matches!(v, Value::Null | Value::Bool(false)) || v.arr().is_some_and(<[Value]>::is_empty)
}

/// Whether `ChooseValue` arguments `o` are the controller's choice of one
/// creature type from all of them.
fn type_choice(o: &Value) -> bool {
    let chooser = at(o, "choosers");
    let t = at(o, "terms");
    let count = at(at(t, "count"), "Exactly");
    at(o, "kind").str() == Some("CreatureType")
        && kind(chooser) == Some("One")
        && kind(args(chooser)) == Some("AbilityController")
        && kind(count) == Some("Constant")
        && at(count, "args").int() == Some(1)
        && [
            "except", "options", "ordered", "random", "secret", "unchosen",
        ]
        .iter()
        .all(|k| empty(at(t, k)))
}

/// `ChooseValue` of [`type_choice`] lowers to [`Effect::ChooseCreatureType`].
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "ChooseValue" && type_choice(a)).then_some(Ok(Effect::ChooseCreatureType))
}

/// Whether instruction `inst` is a [`type_choice`] whose result no
/// instruction reads.
fn instruction(inst: &Value) -> bool {
    let a = args(inst);
    let op = at(a, "operation");
    let r = at(a, "result");
    let unused = r
        .uint()
        .or_else(|| r.int().and_then(|i| u64::try_from(i).ok()))
        .is_some_and(|r| r >= UNUSED);
    kind(inst) == Some("Effect")
        && kind(op) == Some("ChooseValue")
        && unused
        && type_choice(args(op))
}

/// Whether every `ChooseValue` in ability `a` is an unread [`instruction`]
/// (CR 608.2d).
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::ChooseValue" && {
        let mut n = [0; 2];
        tally(a, &mut n);
        n[0] > 0 && n[0] == n[1]
    }
}

/// Counts the `ChooseValue` operations under `v` (`n[0]`) and the
/// instructions that are [`instruction`]s (`n[1]`).
fn tally(v: &Value, n: &mut [usize; 2]) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| tally(x, n)),
        Value::Obj(kv) => {
            n[0] += usize::from(kind(v) == Some("ChooseValue"));
            n[1] += usize::from(instruction(v));
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        _ => {}
    }
}
