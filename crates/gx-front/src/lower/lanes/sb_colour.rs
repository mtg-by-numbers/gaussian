//! `gx-front::lower::lanes::sb_colour`: "the colour of your choice" chosen as
//! the ability resolves (CR 608.2d, 105.1), a reason the single-blocker
//! census ranked (sb-run6).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ChooseValue { kind: Color, choosers: One(AbilityController), options: [AnyColor], count: Exactly 1 }` (result unused), then the instructions up to the last that names `Chosen(Color)` | `Effect::ChooseAmong` of five lists, W U B R G: each those instructions with `Chosen(Color)` read as that colour |
//!
//! "Target creature you control gains protection from the colour of your
//! choice until end of turn", "return all permanents of the colour of your
//! choice", "creatures of the chosen colour". The choice is one decision of
//! five options on resolution (CR 608.2d), not a mode chosen on casting (CR
//! 700.2). Any other chooser, option set or reference keeps the refusal:
//! another player choosing, a choice nothing names, a name of the choice past
//! the instructions, a nested choice, or any other `Chosen` read in the range.
//! The kind `Operation::ChooseValue` is exempted only inside an ability whose
//! every `ChooseValue` is such a choice ([`exempt`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers: none; `Operation::ChooseValue` is
/// [`exempt`]ed inside the colour shape only.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption (the instructions are matched in
/// [`split`], asked from `ability::instructions`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The colours in the order the choice poses them (CR 105.1).
const COLOURS: [&str; 5] = ["White", "Blue", "Black", "Red", "Green"];

/// A result number at or above this is not read by a later instruction.
const UNUSED: u64 = 0x8000_0000;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is absent, `null`, `false` or the empty array.
fn empty(v: &Value) -> bool {
    matches!(v, Value::Null | Value::Bool(false)) || v.arr().is_some_and(<[Value]>::is_empty)
}

/// Whether instruction `inst` is the controller's choice of any one colour
/// whose result no instruction reads.
fn colour_choice(inst: &Value) -> bool {
    if kind(inst) != Some("Effect") {
        return false;
    }
    let a = args(inst);
    let op = at(a, "operation");
    if kind(op) != Some("ChooseValue") {
        return false;
    }
    let unused = at(a, "result")
        .uint()
        .or_else(|| at(a, "result").int().and_then(|i| u64::try_from(i).ok()));
    if !unused.is_some_and(|r| r >= UNUSED) {
        return false;
    }
    let o = args(op);
    let chooser = at(o, "choosers");
    if at(o, "kind").str() != Some("Color")
        || kind(chooser) != Some("One")
        || kind(args(chooser)) != Some("AbilityController")
    {
        return false;
    }
    let t = at(o, "terms");
    let one = at(at(at(t, "count"), "Exactly"), "args").int() == Some(1)
        && kind(at(at(t, "count"), "Exactly")) == Some("Constant");
    let any = matches!(at(t, "options").arr(), Some([x]) if kind(x) == Some("Term")
        && at(args(x), "family").str() == Some("ChoosableColor")
        && at(args(x), "form").str() == Some("AnyColor")
        && empty(at(args(x), "operands")));
    one && any
        && ["except", "ordered", "random", "secret", "unchosen"]
            .iter()
            .all(|k| empty(at(t, k)))
}

/// Whether `v` holds `Chosen(Color)` (`colour`) or any other `Chosen` read or
/// `ChooseValue` (`other`), at any depth.
fn reads(v: &Value, colour: &mut bool, other: &mut bool) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| reads(x, colour, other)),
        Value::Obj(kv) => {
            match kind(v) {
                Some("Chosen") if args(v).str() == Some("Color") => *colour = true,
                Some("Chosen" | "ChooseValue") => *other = true,
                _ => {}
            }
            kv.iter().for_each(|(_, x)| reads(x, colour, other));
        }
        _ => {}
    }
}

/// `v` with every `Chosen(Color)` read as the colour `c`.
fn named(v: &Value, c: &str) -> Value {
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| named(x, c)).collect()),
        Value::Obj(_) if kind(v) == Some("Chosen") && args(v).str() == Some("Color") => {
            Value::Obj(vec![
                ("args".to_owned(), Value::Str(c.to_owned())),
                ("kind".to_owned(), Value::Str("Color".to_owned())),
            ])
        }
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), named(x, c))).collect()),
        x => x.clone(),
    }
}

/// The colour choice at `ins[at]` and the instructions after it up to the
/// last that names the choice, if they are the shape: how many instructions
/// it takes, and their lowering.
fn matched(ins: &[Value], at: usize) -> Option<usize> {
    if !colour_choice(ins.get(at)?) {
        return None;
    }
    let mut last = None;
    for (i, x) in ins.iter().enumerate().skip(at + 1) {
        let (mut colour, mut other) = (false, false);
        reads(x, &mut colour, &mut other);
        if other {
            return None;
        }
        if colour {
            last = Some(i);
        }
    }
    last.map(|j| j - at + 1)
}

/// Lowers the colour choice at `ins[at]` ([`matched`]) to
/// [`Effect::ChooseAmong`]; `None` for any other instruction.
pub(crate) fn split(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let used = matched(ins, at)?;
    let rest = &ins[at + 1..at + used];
    let lists = COLOURS
        .iter()
        .map(|c| {
            let arm: Vec<Value> = rest.iter().map(|x| named(x, c)).collect();
            crate::lower::ability::instructions(&arm)
        })
        .collect::<Result<Vec<_>, _>>();
    Some((used, lists.map(Effect::ChooseAmong)))
}

/// Whether every `ChooseValue` in ability `a` is a colour choice [`split`]
/// lowers (CR 608.2d).
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::ChooseValue" && {
        let mut n = [0; 2];
        tally(a, &mut n);
        n[0] > 0 && n[0] == n[1]
    }
}

/// Counts the `ChooseValue` operations under `v` (`n[0]`) and the
/// instructions that open a matched colour choice (`n[1]`).
fn tally(v: &Value, n: &mut [usize; 2]) {
    match v {
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                n[1] += usize::from(matched(xs, i).is_some());
                tally(x, n);
            }
        }
        Value::Obj(kv) => {
            n[0] += usize::from(kind(v) == Some("ChooseValue"));
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        _ => {}
    }
}
