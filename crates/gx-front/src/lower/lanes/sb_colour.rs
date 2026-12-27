//! `gx-front::lower::lanes::sb_colour`: a colour, or one of the abilities the text lists, of the
//! controller's choice made as the ability resolves (CR 608.2d, 105.1).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ChooseValue { kind: Color, choosers: One(AbilityController), options: [AnyColor], count: Exactly 1 }` (result unused), then the instructions up to the last that names `Chosen(Color)` | `Effect::ChooseAmong` of five lists, W U B R G: each those instructions with `Chosen(Color)` read as that colour |
//! | the same with no listed options and `count: AtLeast 1` ("the colour or colours of your choice"), read by `ChosenColor` changes | `Effect::ChooseSubset` of 31 lists, one per non-empty set of the five colours |
//! | `ChooseValue { kind: Ability, choosers: One(AbilityController), options: [a, b, ..], count: Exactly 1 }`, then the instructions up to the last that names the ability | `Effect::ChooseAmong` of one list per option, in the order of the text: each those instructions with `ChosenAbility` read as `GrantKeyword(option)` and a lost `TheChosenAbility` as the option (CR 113.10, 613.1f) |
//! | the action `ChooseProtection` ("protection from artifacts or from the colour of your choice"), then the instructions that name the colour | `Effect::ChooseAmong` of six lists: the five colours, then artifacts where the text names the colour (CR 702.16a) |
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
//! the instructions, a nested choice, or any other `Chosen` read in the range, but for the creature
//! type the source chose as it entered. Mana of the chosen colour, and mana symbols counted of it,
//! name it too (CR 106.1, 700.5).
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

/// What the controller chooses.
#[derive(Clone, Copy)]
enum Choice<'a> {
    /// Any one colour.
    Colour,
    /// "The colour or colours of your choice": at least one.
    Colours,
    /// One of the abilities listed.
    Ability(&'a [Value]),
    /// "Protection from artifacts or from the colour of your choice".
    Protection,
}

/// The choice made, as the instructions of one list name it.
#[derive(Clone, Copy)]
enum Named<'a> {
    /// These colours.
    Colours(&'a [&'a str]),
    /// This option of a choice of an ability.
    Ability(&'a Value),
    /// Artifacts, where the text names the chosen colour.
    Artifact,
}

/// How instruction `inst` is the controller's choice of colours or of an ability whose result
/// no instruction reads.
fn choice(inst: &Value) -> Option<Choice<'_>> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = at(a, "operation");
    let protection = protection_choice(op);
    if kind(op) != Some("ChooseValue") && !protection {
        return None;
    }
    let unused = at(a, "result")
        .uint()
        .or_else(|| at(a, "result").int().and_then(|i| u64::try_from(i).ok()));
    if !unused.is_some_and(|r| r >= UNUSED) {
        return None;
    }
    if protection {
        return Some(Choice::Protection);
    }
    let o = args(op);
    let chooser = at(o, "choosers");
    let ability = at(o, "kind").str() == Some("Ability");
    if !(ability || at(o, "kind").str() == Some("Color"))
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
    if ability {
        let options = at(t, "options").arr().filter(|x| x.len() > 1)?;
        return count("Exactly").map(|()| Choice::Ability(options));
    }
    let any = matches!(at(t, "options").arr(), Some([x]) if kind(x) == Some("Term")
        && at(args(x), "family").str() == Some("ChoosableColor")
        && at(args(x), "form").str() == Some("AnyColor")
        && empty(at(args(x), "operands")));
    if any && count("Exactly").is_some() {
        Some(Choice::Colour)
    } else if empty(at(t, "options")) && count("AtLeast").is_some() {
        Some(Choice::Colours)
    } else {
        None
    }
}

/// Whether operation `op` is the controller's choice of artifacts or a colour (CR 702.16a).
fn protection_choice(op: &Value) -> bool {
    let actor = at(args(op), "actor");
    kind(op) == Some("Keyword")
        && at(args(op), "action").str() == Some("ChooseProtection")
        && kind(actor) == Some("One")
        && kind(args(actor)) == Some("AbilityController")
}

/// Whether `v` is a `ChosenColor` change (CR 613.1e).
fn chosen_change(v: &Value) -> bool {
    kind(v) == Some("ChosenColor")
}

/// Whether `v` gives the chosen ability (CR 613.1f).
fn ability_change(v: &Value) -> bool {
    kind(v) == Some("ChosenAbility")
}

/// Whether `v` is the term "the chosen ability", which an effect takes away (CR 113.10).
fn ability_term(v: &Value) -> bool {
    kind(v) == Some("Term") && at(args(v), "form").str() == Some("TheChosenAbility")
}

/// Whether `v` names the chosen ability, given or taken away.
fn names_ability(v: &Value) -> bool {
    ability_change(v) || ability_term(v)
}

/// The keyword that option `o` of a choice of an ability gives; `None` for another option.
fn keyword(o: &Value) -> Option<&Value> {
    let a = args(o);
    (kind(o) == Some("Ability") && kind(a) == Some("Keyword")).then(|| args(a))
}

/// Whether `v` reads the chosen colour.
fn of_colour(v: &Value) -> bool {
    kind(v) == Some("Chosen") && args(v).str() == Some("Color")
}

/// Whether the field `k: v` is the colour of mana made, or of mana symbols counted, and is the
/// chosen one (CR 106.1, 700.5).
fn mana_field(k: &str, v: &Value) -> bool {
    match k {
        "color" => v.str() == Some("Chosen"),
        "colors" => matches!(v.arr(), Some([x]) if x.str() == Some("Chosen")),
        _ => false,
    }
}

/// Whether the object `v` holds a `ChosenColor` change at any depth.
fn has_chosen(v: &Value) -> bool {
    let mut n = 0;
    count(v, chosen_change, &mut n);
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

/// Whether `v` names the choice `c` (`own`: `Chosen(Color)` or a `ChosenColor` change for a colour,
/// `ChosenAbility` or "the chosen ability" for an ability) or holds any other `Chosen` read or
/// `ChooseValue` (`other`), at any depth.
fn reads(v: &Value, c: Choice<'_>, own: &mut bool, other: &mut bool) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| reads(x, c, own, other)),
        Value::Obj(kv) => {
            let of_ability = matches!(c, Choice::Ability(_));
            if names_ability(v) {
                *(if of_ability { &mut *own } else { &mut *other }) = true;
            } else if kv.iter().any(|(k, x)| mana_field(k, x)) || chosen_change(v)
                || of_colour(v)
            {
                *(if of_ability { &mut *other } else { &mut *own }) = true;
            } else if matches!(kind(v), Some("Chosen" | "ChooseValue"))
                && !(kind(v) == Some("Chosen") && args(v).str() == Some("CreatureType"))
            {
                *other = true;
            }
            kv.iter().for_each(|(_, x)| reads(x, c, own, other));
        }
        _ => {}
    }
}

/// `v` with the choice named: [`coloured`], or `ChosenAbility` as the keyword `o` gives and "the
/// chosen ability" as `o`. What `o` cannot name stays, and is refused.
fn named(v: &Value, n: Named<'_>) -> Value {
    let o = match n {
        Named::Colours(cs) => return coloured(v, cs),
        Named::Ability(o) => o,
        Named::Artifact => &Value::Null,
    };
    match (v, keyword(o)) {
        (Value::Obj(_), _) if matches!(n, Named::Artifact) && of_colour(v) => Value::Obj(vec![
            ("args".to_owned(), Value::Str("Artifact".to_owned())),
            ("kind".to_owned(), Value::Str("CardType".to_owned())),
        ]),
        (Value::Arr(xs), _) => Value::Arr(xs.iter().map(|x| named(x, n)).collect()),
        (Value::Obj(_), Some(k)) if ability_change(v) => Value::Obj(vec![
            ("args".to_owned(), k.clone()),
            ("kind".to_owned(), Value::Str("GrantKeyword".to_owned())),
        ]),
        (Value::Obj(_), None) if ability_term(v) && !matches!(n, Named::Artifact) => o.clone(),
        (Value::Obj(kv), _) => {
            Value::Obj(kv.iter().map(|(k, x)| (k.clone(), named(x, n))).collect())
        }
        (x, _) => x.clone(),
    }
}

/// `v` with every `Chosen(Color)` read as the colour `cs[0]` and every
/// `ChosenColor` change as the colours `cs`.
fn coloured(v: &Value, cs: &[&str]) -> Value {
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| coloured(x, cs)).collect()),
        Value::Obj(kv) if v.get("changes").is_some_and(has_chosen) => {
            Value::Obj(
                kv.iter()
                    .map(|(k, x)| (k.clone(), lasts(k, coloured(x, cs))))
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
        Value::Obj(_) if of_colour(v) => {
            Value::Obj(vec![
                ("args".to_owned(), Value::Str(cs[0].to_owned())),
                ("kind".to_owned(), Value::Str("Color".to_owned())),
            ])
        }
        Value::Obj(kv) => {
            let c = |k: &str, x: &Value| match (mana_field(k, x), x) {
                (true, Value::Arr(_)) => Value::Arr(vec![Value::Str(cs[0].to_owned())]),
                (true, _) => Value::Str(cs[0].to_owned()),
                _ => coloured(x, cs),
            };
            Value::Obj(kv.iter().map(|(k, x)| (k.clone(), c(k, x))).collect())
        }
        x => x.clone(),
    }
}

/// The choice at `ins[at]` and the instructions after it up to the
/// last that names it, if they are the shape: how many instructions
/// it takes, and what is chosen. A choice of
/// more colours is read only by `ChosenColor` changes: a `Chosen(Color)` read
/// names one colour, so it keeps the refusal.
fn matched(ins: &[Value], at: usize) -> Option<(usize, Choice<'_>)> {
    let what = choice(ins.get(at)?)?;
    let mut last = None;
    for (i, x) in ins.iter().enumerate().skip(at + 1) {
        let (mut own, mut other) = (false, false);
        reads(x, what, &mut own, &mut other);
        if other || (matches!(what, Choice::Colours) && plain(x)) {
            return None;
        }
        if own {
            last = Some(i);
        }
    }
    last.map(|j| (j - at + 1, what))
}

/// Whether `v` holds a `Chosen(Color)` read, or mana of the chosen colour, at any depth.
fn plain(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(plain),
        Value::Obj(kv) => {
            of_colour(v)
                || kv.iter().any(|(k, x)| mana_field(k, x) || plain(x))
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
        arm(rest, Named::Colours(&cs), m == 1)
    };
    let lists = (1..1usize << COLOURS.len()).map(leaf).collect::<Result<Vec<_>, _>>()?;
    Ok(Effect::ChooseSubset(lists))
}

/// Lowers `rest` with its reads of the choice naming `n`. #3536: on the
/// first arm (`credit`), each member of `rest` the naming changed is read
/// where that lowering read its named copy (one naming changes the same nodes
/// as any).
fn arm(rest: &[Value], n: Named<'_>, credit: bool) -> Result<Vec<Effect>, Refusal> {
    let arm: Vec<Value> = rest.iter().map(|x| named(x, n)).collect();
    let since = crate::fields::mark();
    let lowered = crate::lower::ability::instructions(&arm);
    if credit && lowered.is_ok() {
        rest.iter().zip(&arm).for_each(|(x, c)| crate::fields::read_rewritten(since, x, c));
    }
    if let (Named::Ability(o), true) = (n, lowered.is_ok()) {
        crate::fields::read_rewritten(since, o, o);
    }
    lowered
}

/// Lowers the choice at `ins[at]` ([`matched`]) to
/// [`Effect::ChooseAmong`]; `None` for any other instruction.
pub(crate) fn split(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (used, what) = matched(ins, at)?;
    let rest = &ins[at + 1..at + used];
    // Wrong on purpose (test-only): every list is the first of the choice.
    let of = |i: usize| if crate::toggle::on("chosen-ability-is-the-first") { 0 } else { i };
    // The five colours, then artifacts where the choice has them.
    let first = |n: usize| {
        (0..n).map(|i| {
            let c = COLOURS.get(of(i));
            arm(rest, c.map_or(Named::Artifact, |c| Named::Colours(core::slice::from_ref(c))), i == 0)
        })
    };
    let lists = match what {
        Choice::Colours => return Some((used, subsets(rest))),
        Choice::Colour => first(5).collect::<Result<Vec<_>, _>>(),
        Choice::Protection => first(6).collect(),
        Choice::Ability(os) => (0..os.len())
            .map(|i| arm(rest, Named::Ability(&os[of(i)]), i == 0))
            .collect(),
    };
    Some((used, lists.map(Effect::ChooseAmong)))
}

/// Whether every `ChooseValue` in ability `a` is a choice [`split`]
/// lowers (CR 608.2d), or, for `Change::ChosenColor`, every such change sits
/// after one (CR 613.1e), as for the names of a chosen ability, or, for `ChoiceCount::AtLeast`, every such count is
/// the count of a choice of one or more colours (CR 105.3).
fn exempt(a: &Value, k: &str) -> bool {
    let mut n = [0; 10];
    tally(a, &mut n);
    match k {
        "KeywordAction::ChooseProtection" => n[8] > 0 && n[8] == n[9],
        "Operation::ChooseValue" => n[0] > 0 && n[0] == n[1],
        "ValueKind::Ability" | "Change::ChosenAbility" | "Operand::Term[CheckHasable/TheChosenAbility]" => {
            n[0] == n[1] && n[6] > 0 && n[6] == n[7]
        }
        "Change::ChosenColor" => n[2] > 0 && n[2] == n[3],
        "ChoiceCount::AtLeast" => n[4] > 0 && n[4] == n[5],
        _ => false,
    }
}

/// Counts the `ChooseValue` operations under `v` (`n[0]`), the instructions
/// that open a matched colour choice (`n[1]`), the `ChosenColor` changes
/// (`n[2]`) and those inside a matched choice's instructions (`n[3]`), the
/// `AtLeast` counts (`n[4]`), the matched choices of one or more colours
/// (`n[5]`), the names of a chosen ability (`n[6]`) and those inside a matched choice's
/// instructions (`n[7]`), the choices of a protection (`n[8]`) and the matched ones (`n[9]`).
fn tally(v: &Value, n: &mut [usize; 10]) {
    match v {
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                if let Some((used, what)) = matched(xs, i) {
                    n[if matches!(what, Choice::Protection) { 9 } else { 1 }] += 1;
                    n[5] += usize::from(matches!(what, Choice::Colours));
                    for x in &xs[i + 1..i + used] {
                        count(x, chosen_change, &mut n[3]);
                        count(x, names_ability, &mut n[7]);
                    }
                }
                tally(x, n);
            }
        }
        Value::Obj(kv) => {
            n[0] += usize::from(kind(v) == Some("ChooseValue"));
            n[8] += usize::from(at(args(v), "action").str() == Some("ChooseProtection"));
            n[2] += usize::from(chosen_change(v));
            n[6] += usize::from(names_ability(v));
            n[4] += kv.iter().filter(|(k, _)| k == "AtLeast").count();
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        _ => {}
    }
}

/// Adds the nodes under `v` that `f` holds for to `n`.
fn count(v: &Value, f: fn(&Value) -> bool, n: &mut usize) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| count(x, f, n)),
        Value::Obj(kv) => {
            *n += usize::from(f(v));
            kv.iter().for_each(|(_, x)| count(x, f, n));
        }
        _ => {}
    }
}
