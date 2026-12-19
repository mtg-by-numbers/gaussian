//! `gx-front::lower::lanes::sb_colour`: a colour of the controller's choice made as
//! the ability resolves (CR 608.2d, 105.1), a reason the single-blocker
//! census ranked (sb-run6).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ChooseValue { kind: Color, choosers: One(AbilityController), options: [AnyColor], count: Exactly 1 }` (result unused), then the instructions up to the last that names `Chosen(Color)` | `Effect::ChooseAmong` of five lists, W U B R G: each those instructions with `Chosen(Color)` read as that colour |
//! | the same with no listed options and `count: AtLeast 1` ("the colour or colours of your choice"), read by `ChosenColor` changes | `Effect::ChooseSubset` of 31 lists, one per non-empty set of the five colours |
//!
//! A target creature of yours gaining protection from the chosen colour until
//! end of turn, all permanents of the chosen colour returned, or creatures of
//! the chosen colour. A `ChosenColor` change ("becomes the colour of your
//! choice", CR 613.1e, 611.2a) after the choice is one more read: each list
//! rewrites it to `Colors { mode, colors: [c] }`, so the five lists lower as
//! today's colour sets (a choice of colours is one pick list of the five, then the unchosen ones and done, CR 105.3), and `Change::ChosenColor` is exempted only inside a
//! matched choice ([`exempt`]); with no choice before it the refusal stands. The choice is one decision of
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

/// How instruction `inst` is the controller's choice of colours whose result
/// no instruction reads: `Some(false)` for any one colour, `Some(true)` for
/// "the colour or colours of your choice" (at least one, no listed options).
fn colour_choice(inst: &Value) -> Option<bool> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = at(a, "operation");
    if kind(op) != Some("ChooseValue") {
        return None;
    }
    let unused = at(a, "result")
        .uint()
        .or_else(|| at(a, "result").int().and_then(|i| u64::try_from(i).ok()));
    if !unused.is_some_and(|r| r >= UNUSED) {
        return None;
    }
    let o = args(op);
    let chooser = at(o, "choosers");
    if at(o, "kind").str() != Some("Color")
        || kind(chooser) != Some("One")
        || kind(args(chooser)) != Some("AbilityController")
    {
        return None;
    }
    let t = at(o, "terms");
    if !["except", "ordered", "random", "secret", "unchosen"]
        .iter()
        .all(|k| empty(at(t, k)))
    {
        return None;
    }
    let count = |k: &str| {
        let n = at(at(t, "count"), k);
        (kind(n) == Some("Constant") && at(n, "args").int() == Some(1)).then_some(())
    };
    let any = matches!(at(t, "options").arr(), Some([x]) if kind(x) == Some("Term")
        && at(args(x), "family").str() == Some("ChoosableColor")
        && at(args(x), "form").str() == Some("AnyColor")
        && empty(at(args(x), "operands")));
    if any && count("Exactly").is_some() {
        Some(false)
    } else if empty(at(t, "options")) && count("AtLeast").is_some() {
        Some(true)
    } else {
        None
    }
}

/// Whether `v` is a `ChosenColor` change (CR 613.1e).
fn chosen_change(v: &Value) -> bool {
    kind(v) == Some("ChosenColor")
}

/// Whether the object `v` holds a `ChosenColor` change at any depth.
fn has_chosen(v: &Value) -> bool {
    let mut n = 0;
    changes(v, &mut n);
    n > 0
}

/// The `duration` of an effect that sets the chosen colour, `x` under key `k`:
/// two test-only wrong lowerings (docs/hld/16-scenarios.md) drop the end of
/// "until end of turn" or end an indefinite one with the turn.
fn lasts(k: &str, x: Value) -> Value {
    let wrong = match x.str() {
        Some("EndOfTurn") => "chosen-colour-duration-dropped",
        Some("Indefinite") => "chosen-colour-indefinite-eot",
        _ => return x,
    };
    if k != "duration" || !crate::toggle::on(wrong) {
        return x;
    }
    Value::Str(if wrong.ends_with("dropped") { "Indefinite" } else { "EndOfTurn" }.to_owned())
}

/// Whether `v` holds `Chosen(Color)` or a `ChosenColor` change (`colour`) or any other `Chosen` read or
/// `ChooseValue` (`other`), at any depth.
fn reads(v: &Value, colour: &mut bool, other: &mut bool) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| reads(x, colour, other)),
        Value::Obj(kv) => {
            match kind(v) {
                Some("ChosenColor") => *colour = true,
                Some("Chosen") if args(v).str() == Some("Color") => *colour = true,
                Some("Chosen" | "ChooseValue") => *other = true,
                _ => {}
            }
            kv.iter().for_each(|(_, x)| reads(x, colour, other));
        }
        _ => {}
    }
}

/// `v` with every `Chosen(Color)` read as the colour `cs[0]` and every
/// `ChosenColor` change as the colours `cs`.
fn named(v: &Value, cs: &[&str]) -> Value {
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| named(x, cs)).collect()),
        Value::Obj(kv) if v.get("changes").is_some_and(has_chosen) => {
            Value::Obj(
                kv.iter()
                    .map(|(k, x)| (k.clone(), lasts(k, named(x, cs))))
                    .collect(),
            )
        }
        Value::Obj(_) if chosen_change(v) => Value::Obj(vec![
            (
                "args".to_owned(),
                Value::Obj(vec![
                    (
                        "colors".to_owned(),
                        Value::Arr(
                            cs.iter()
                                .map(|c| {
                                    // Wrong on purpose (test-only): every list reads white.
                                    let white = crate::toggle::on("chosen-colour-arm-white");
                                    Value::Str(if white { "White" } else { c }.to_owned())
                                })
                                .collect(),
                        ),
                    ),
                    (
                        "mode".to_owned(),
                        args(v).get("mode").cloned().unwrap_or(Value::Null),
                    ),
                ]),
            ),
            ("kind".to_owned(), Value::Str("Colors".to_owned())),
        ]),
        Value::Obj(_) if kind(v) == Some("Chosen") && args(v).str() == Some("Color") => {
            Value::Obj(vec![
                ("args".to_owned(), Value::Str(cs[0].to_owned())),
                ("kind".to_owned(), Value::Str("Color".to_owned())),
            ])
        }
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), named(x, cs))).collect()),
        x => x.clone(),
    }
}

/// The colour choice at `ins[at]` and the instructions after it up to the
/// last that names the choice, if they are the shape: how many instructions
/// it takes, and whether the choice is of one or more colours. A choice of
/// more colours is read only by `ChosenColor` changes: a `Chosen(Color)` read
/// names one colour, so it keeps the refusal.
fn matched(ins: &[Value], at: usize) -> Option<(usize, bool)> {
    let multi = colour_choice(ins.get(at)?)?;
    let mut last = None;
    for (i, x) in ins.iter().enumerate().skip(at + 1) {
        let (mut colour, mut other) = (false, false);
        reads(x, &mut colour, &mut other);
        if other || (multi && plain(x)) {
            return None;
        }
        if colour {
            last = Some(i);
        }
    }
    last.map(|j| (j - at + 1, multi))
}

/// Whether `v` holds a `Chosen(Color)` read at any depth.
fn plain(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(plain),
        Value::Obj(kv) => {
            (kind(v) == Some("Chosen") && args(v).str() == Some("Color"))
                || kv.iter().any(|(_, x)| plain(x))
        }
        _ => false,
    }
}

/// The colour sets a choice of "one or more colours" is, as one
/// [`Effect::ChooseSubset`] of the five colours W U B R G (CR 105.1, 105.3,
/// 608.2d): 31 lists, list `m - 1` for the set whose colour `i` is in it iff
/// bit `i` of `m` is set, so the empty set is never offered. Each is `rest`
/// with its colours named.
fn subsets(rest: &[Value]) -> Result<Effect, Refusal> {
    let leaf = |m: usize| -> Result<Vec<Effect>, Refusal> {
        // Wrong on purpose (test-only): the white, blue and black, or the red and green, are lost.
        let lost = if crate::toggle::on("chosen-colours-wub-dropped") {
            0b00111
        } else if crate::toggle::on("chosen-colours-rg-dropped") {
            0b11000
        } else {
            0
        };
        let cs: Vec<&str> = (0..5)
            .filter(|b| m >> b & 1 == 1 && lost >> b & 1 == 0)
            .map(|b| COLOURS[b])
            .collect();
        arm(rest, &cs, m == 1)
    };
    let lists = (1..1usize << COLOURS.len()).map(leaf).collect::<Result<Vec<_>, _>>()?;
    Ok(Effect::ChooseSubset(lists))
}

/// Lowers `rest` with its reads of the choice naming `cs`. #3536: on the
/// first arm (`credit`), each member of `rest` the naming changed is read
/// where that lowering read its named copy (one naming changes the same nodes
/// as any).
fn arm(rest: &[Value], cs: &[&str], credit: bool) -> Result<Vec<Effect>, Refusal> {
    let arm: Vec<Value> = rest.iter().map(|x| named(x, cs)).collect();
    let since = crate::fields::mark();
    let lowered = crate::lower::ability::instructions(&arm);
    if credit && lowered.is_ok() {
        rest.iter().zip(&arm).for_each(|(x, c)| crate::fields::read_rewritten(since, x, c));
    }
    lowered
}

/// Lowers the colour choice at `ins[at]` ([`matched`]) to
/// [`Effect::ChooseAmong`]; `None` for any other instruction.
pub(crate) fn split(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (used, multi) = matched(ins, at)?;
    let rest = &ins[at + 1..at + used];
    if multi {
        return Some((used, subsets(rest)));
    }
    let lists = COLOURS
        .iter()
        .enumerate()
        .map(|(i, c)| arm(rest, &[c], i == 0))
        .collect::<Result<Vec<_>, _>>();
    Some((used, lists.map(Effect::ChooseAmong)))
}

/// Whether every `ChooseValue` in ability `a` is a colour choice [`split`]
/// lowers (CR 608.2d), or, for `Change::ChosenColor`, every such change sits
/// after one (CR 613.1e), or, for `ChoiceCount::AtLeast`, every such count is
/// the count of a choice of one or more colours (CR 105.3).
fn exempt(a: &Value, k: &str) -> bool {
    let mut n = [0; 6];
    tally(a, &mut n);
    match k {
        "Operation::ChooseValue" => n[0] > 0 && n[0] == n[1],
        "Change::ChosenColor" => n[2] > 0 && n[2] == n[3],
        "ChoiceCount::AtLeast" => n[4] > 0 && n[4] == n[5],
        _ => false,
    }
}

/// Counts the `ChooseValue` operations under `v` (`n[0]`), the instructions
/// that open a matched colour choice (`n[1]`), the `ChosenColor` changes
/// (`n[2]`) and those inside a matched choice's instructions (`n[3]`), the
/// `AtLeast` counts (`n[4]`) and the matched choices of one or more colours
/// (`n[5]`).
fn tally(v: &Value, n: &mut [usize; 6]) {
    match v {
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                if let Some((used, multi)) = matched(xs, i) {
                    n[1] += 1;
                    n[5] += usize::from(multi);
                    xs[i + 1..i + used].iter().for_each(|r| changes(r, &mut n[3]));
                }
                tally(x, n);
            }
        }
        Value::Obj(kv) => {
            n[0] += usize::from(kind(v) == Some("ChooseValue"));
            n[2] += usize::from(chosen_change(v));
            n[4] += kv.iter().filter(|(k, _)| k == "AtLeast").count();
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        _ => {}
    }
}

/// Adds the `ChosenColor` changes under `v` to `n`.
fn changes(v: &Value, n: &mut usize) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| changes(x, n)),
        Value::Obj(kv) => {
            *n += usize::from(chosen_change(v));
            kv.iter().for_each(|(_, x)| changes(x, n));
        }
        _ => {}
    }
}
