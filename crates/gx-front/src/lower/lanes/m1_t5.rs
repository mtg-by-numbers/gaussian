//! `gx-front::lower::lanes::m1_t5`: "N damage or counters divided as you
//! choose among up to K targets" (CR 601.2d, 115.1, 120.2, 122.1, 608.2b).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a spell, activated or triggered ability with one target word, `count: UpTo(Constant K)` or `Between(1 or 0, Constant K)` with `2 <= K <= 8`, `distribute: Constant N` with `K <= N`, no chooser or constraint, whose leading instructions are `DealDamage`, `PutCounters` or a shield (`CreateReplacement`) of `DistributedShare(0)` to `Targets(0)` (followed optionally by instructions that name no target or share) | `K` targets (`TargetKind::UpTo`, the first plain for a minimum of 1), `Body::divided` = `Divided { total: N }`, each divided instruction once per target `i` with `Targets(i)` and `Value::Share(i)`, then any trailing instructions once | 601.2d, 115.1, 120.2, 122.1 |
//! | the same spell whose `distribute` is not constant (an aggregate read as it is cast), whose count is `UpTo(distribute)` or `AnyNumber` ("among any number of target creatures") and whose word names objects | one optional place and a run word (`TargetCount` bounded by X, else a `TargetRead` of the total; the damage on `Objects(RunWord)` with `Share(0)`), `Divided { up_to: total, total }` with the total's `Value`; the engine sizes the run by the total read as the spell is cast, at most 32 picks, and asks each pick its share (#4344) | 601.2c, 601.2d, 115.1d |
//! | an activated ability with such a total, or a word that may name a player | `MAX_READ` (7) optional targets, the same `Divided` | 601.2d, 602.2b |
//! | `DistributedShare(i)` | `Value::Share(i)` | 601.2d |
//!
//! The controller divides `N` as the spell is put on the stack, at least 1 to
//! each chosen target (CR 601.2d); each damage reads its target's share at
//! resolution, and a target gone illegal by then loses its share (CR 608.2b).
//! An activated or triggered ability with a constant total divides the same
//! way (CR 602.2b, 603.3d). Any other division (a count of X, a triggered
//! ability with a non-constant total or intervening "if", other instructions)
//! keeps today's refusal.
//!
//! The routine holds one register per target and one for every share, so a
//! word reads at most 7 targets; a constant word of 8 lowers and is refused at
//! compile (`compile:registers`). A legal choice above 7 is not offered: that
//! is the store's size (`MAX_TARGETS`), not this lane's.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::shape;
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Effect, Recipient, TargetCount, TargetForm, TargetRead};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Expr::DistributedShare"];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    number: Some(number),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The most targets of one divided word (the engine's most targets).
const MAX: i64 = 8;

/// The most targets of a word whose total is read as the spell is cast: each
/// target keeps a register for its share beside its own (the routine has 8).
const MAX_READ: i64 = 7;

/// A divided word: its most targets, its total and whether one is required.
struct Word {
    max: i64,
    total: i64,
    required: bool,
    /// The release's `distribute` when the total is not a constant: "any
    /// number of targets" among which a number read as the spell is cast is
    /// divided (CR 601.2d).
    dynamic: Option<Value>,
    /// A spell's word with such a total: one place and a run word, its picks past the
    /// eight places (CR 601.2c, 601.2d; design 05 "X-bounded target word past eight places").
    run: bool,
}

fn constant(v: &Value) -> Option<i64> {
    (v.get("kind")?.str()? == "Constant")
        .then(|| v.get("args")?.int())
        .flatten()
}

/// The divided word of spell, activated or triggered ability `a`, when it is
/// one this lane lowers.
fn word(a: &Value) -> Option<Word> {
    let kind = a.get("kind")?.str()?;
    if !matches!(kind, "Spell" | "Activated" | "Triggered") {
        return None;
    }
    let args = a.get("args")?;
    if kind == "Triggered" && !args.get("intervening_if").is_none_or(Value::is_null) {
        return None;
    }
    let ann = args.get("announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    let [t] = ann.get("targets")?.arr()? else {
        return None;
    };
    let c = t.get("count")?;
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let dist = t.get("distribute")?;
    let Some(total) = constant(dist) else {
        if kind == "Triggered" {
            return None;
        }
        // A total read as the spell is cast: "any number of targets" is the
        // count `AnyNumber`, or `UpTo` of that same number (CR 601.2d).
        let any = c.str() == Some("AnyNumber") || c.get("UpTo") == Some(dist);
        return (any
            && !dist.is_null()
            && t.get("slot")?.int() == Some(0)
            && plain("chooser")
            && plain("constraints"))
        .then(|| {
            // A run holds objects only (`RUN_WORD`), so a word that may name a player
            // keeps the spread.
            let run = kind == "Spell" && t.get("kind").and_then(|k| k.get("Object")).is_some();
            Word {
                max: if run { 1 } else { MAX_READ },
                total: 0,
                required: false,
                dynamic: Some(dist.clone()),
                run,
            }
        });
    };
    let (min, max) = match c.get("UpTo") {
        Some(u) => (0, constant(u)?),
        None => {
            let b = c.get("Between")?;
            (constant(b.get("minimum")?)?, constant(b.get("maximum")?)?)
        }
    };
    (t.get("slot")?.int() == Some(0)
        && plain("chooser")
        && plain("constraints")
        && min <= 1
        && (2..=MAX).contains(&max)
        && max <= total)
        .then_some(Word {
            max,
            total,
            required: min == 1,
            dynamic: None,
            run: false,
        })
}

/// `v` with the word's target 0 and share 0 named `i`; false when it names
/// any other target.
fn retarget(v: &mut Value, i: i64) -> bool {
    let k = v.get("kind").and_then(Value::str).map(str::to_owned);
    match (k.as_deref(), &mut *v) {
        (Some("Targets" | "DistributedShare"), Value::Obj(m)) => {
            let Some((_, a)) = m.iter_mut().find(|(n, _)| n == "args") else {
                return false;
            };
            let ok = a.int() == Some(0);
            *a = Value::Int(i);
            ok
        }
        (Some("Target"), _) => false,
        (_, Value::Arr(xs)) => xs.iter_mut().all(|x| retarget(x, i)),
        (_, Value::Obj(m)) => m.iter_mut().all(|(n, x)| {
            // The recipients of a damage event are the bare key (`DamageRecipients`).
            if n == "Targets" && matches!(x, Value::Int(_)) {
                let ok = x.int() == Some(0);
                *x = Value::Int(i);
                return ok;
            }
            retarget(x, i)
        }),
        _ => true,
    }
}

fn set(v: &mut Value, k: &str, x: Value) {
    if let Value::Obj(m) = v
        && let Some((_, f)) = m.iter_mut().find(|(n, _)| n == k)
    {
        *f = x;
    }
}

/// Whether `v` names any `DistributedShare` node.
fn has_share(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(has_share),
        Value::Obj(m) => {
            v.get("kind").and_then(Value::str) == Some("DistributedShare")
                || m.iter().any(|(_, x)| has_share(x))
        }
        _ => false,
    }
}

/// Whether `v` names any target or share node (`Targets`, `Target`, `DistributedShare`).
fn names_target_or_share(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(names_target_or_share),
        Value::Obj(m) => {
            matches!(
                v.get("kind").and_then(Value::str),
                Some("Targets" | "Target" | "DistributedShare")
            ) || m.iter().any(|(_, x)| names_target_or_share(x))
        }
        _ => false,
    }
}

/// Whether `v` names any `Target` or `DistributedShare` node, or any `Targets(s)` with `s != 0`.
fn names_other_target_or_share(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(names_other_target_or_share),
        Value::Obj(m) => {
            let k = v.get("kind").and_then(Value::str);
            matches!(k, Some("Target" | "DistributedShare"))
                || (k == Some("Targets") && v.get("args").and_then(Value::int) != Some(0))
                || m.iter().any(|(_, x)| names_other_target_or_share(x))
        }
        _ => false,
    }
}

/// Rewrites every `Targets(0)` in `v` into `m1_t4`'s marked union of targets `0..max`
/// (with the whole-set mark when `max > 4`, CR 608.2c, 608.2f).
fn rewrite_word_union(v: &mut Value, max: i64) {
    if v.get("kind").and_then(Value::str) == Some("Targets")
        && v.get("args").and_then(Value::int) == Some(0)
    {
        let arms: Vec<Value> = (0..max)
            .map(|j| super::m1_t4::node("Targets", Value::Int(j)))
            .collect();
        let mut u = super::m1_t4::node("Union", Value::Arr(arms));
        if let Value::Obj(o) = &mut u {
            o.push((super::m1_t4::MARK.into(), Value::Bool(true)));
            if max > super::m1_t4::MAX_WORD {
                o.push(("up_to_set".into(), Value::Bool(true)));
            }
        }
        *v = u;
        return;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(|x| rewrite_word_union(x, max)),
        Value::Obj(m) => m.iter_mut().for_each(|(_, x)| rewrite_word_union(x, max)),
        _ => {}
    }
}

/// Expands divided instructions `div` once per target `0..max`, retargeting slot 0 and share 0.
fn expand_divided(div: &[Value], max: i64) -> Option<Vec<Value>> {
    let mut out = Vec::with_capacity(div.len() * max as usize);
    for i in 0..max {
        for x in div {
            let mut x = x.clone();
            retarget(&mut x, i).then_some(())?;
            out.push(x);
        }
    }
    Some(out)
}

/// Expands a single `Optional` or `If { otherwise: [] }` whose body/then holds only
/// divided instructions (constant totals only, CR 601.2d, 608.2d).
fn expand_wrapped(inst: &Value, max: i64, is_divided: &impl Fn(&Value) -> bool) -> Option<Value> {
    let k = inst.get("kind")?.str()?;
    let args = inst.get("args")?;
    let key = match k {
        "Optional" => "body",
        "If" if !names_target_or_share(args.get("condition")?)
            && args
                .get("otherwise")
                .and_then(|o| o.get("instructions"))
                .and_then(Value::arr)
                .is_some_and(<[_]>::is_empty) =>
        {
            "then"
        }
        _ => return None,
    };
    let inner = args.get(key)?.get("instructions")?.arr()?;
    if inner.is_empty() || !inner.iter().all(is_divided) {
        return None;
    }
    let expanded = expand_divided(inner, max)?;
    let mut out = inst.clone();
    if let Value::Obj(top) = &mut out
        && let Some((_, Value::Obj(af))) = top.iter_mut().find(|(n, _)| n == "args")
        && let Some((_, sub)) = af.iter_mut().find(|(n, _)| n == key)
    {
        set(sub, "instructions", Value::Arr(expanded));
        return Some(out);
    }
    None
}

/// Credits trailing instructions of `a` that `spread` preserved after expanding
/// the divided head instructions, including any rewritten `Targets(0)` nodes (#3536).
fn credit_trailing(since: crate::fields::Mark, orig: &Value, copy: &Value, rest_len: usize) {
    crate::fields::read_rewritten(since, orig, copy);
    if rest_len == 0 {
        return;
    }
    fn instrs(v: &Value) -> Option<&[Value]> {
        v.get("args")
            .and_then(|a| a.get("body"))
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)
    }
    let (Some(os), Some(cs)) = (instrs(orig), instrs(copy)) else {
        return;
    };
    if os.len() < rest_len || cs.len() < rest_len {
        return;
    }
    for (o, c) in os[os.len() - rest_len..]
        .iter()
        .zip(&cs[cs.len() - rest_len..])
    {
        crate::fields::read_rewritten(since, o, c);
        credit_targets_zero(o);
    }
}

/// Credits `Targets(0)` nodes in `v` that `rewrite_word_union` replaced with a union (#3536).
fn credit_targets_zero(v: &Value) {
    match v {
        Value::Obj(m) => {
            if v.get("kind").and_then(Value::str) == Some("Targets")
                && v.get("args").and_then(Value::int) == Some(0)
            {
                return;
            }
            m.iter().for_each(|(_, x)| credit_targets_zero(x));
        }
        Value::Arr(xs) => xs.iter().for_each(credit_targets_zero),
        _ => {}
    }
}

/// `a` with the word spread one spec per target and its divided instructions
/// expanded once per target (leading, or inside one `Optional`/`If`), with any
/// trailing `Targets(0)` rewritten to the word's union, plus the number of
/// trailing instructions; `None` for any other shape.
fn spread(a: &Value, w: &Word) -> Option<(Value, usize)> {
    let args = a.get("args")?;
    let spec = args.get("announcement")?.get("targets")?.arr()?.first()?;
    let instrs = args.get("body")?.get("instructions")?.arr()?;
    let constant = w.dynamic.is_none();
    let is_divided = |x: &Value| {
        let op = (x.get("kind").and_then(Value::str) == Some("Effect"))
            .then(|| x.get("args")?.get("operation")?.get("kind")?.str())
            .flatten();
        // A total read as the spell is cast is one share to each of a run only for damage.
        let shield = op == Some("CreateReplacement") && !w.run;
        (op == Some("DealDamage") || shield || (constant && op == Some("PutCounters")))
            && has_share(x)
    };
    let head = instrs.iter().take_while(|x| is_divided(x)).count();
    let mut out = Vec::new();
    let rest = if head > 0 {
        out.extend(expand_divided(&instrs[..head], w.max)?);
        &instrs[head..]
    } else if constant {
        let pre = instrs.iter().take_while(|x| !names_target_or_share(x)).count();
        let wrapped = expand_wrapped(instrs.get(pre)?, w.max, &is_divided)?;
        out.extend(instrs[..pre].iter().cloned());
        out.push(wrapped);
        &instrs[pre + 1..]
    } else {
        return None;
    };
    let rest_len = rest.len();
    if !rest.is_empty() {
        if !constant || rest.iter().any(names_other_target_or_share) {
            return None;
        }
        for x in rest {
            let mut x = x.clone();
            rewrite_word_union(&mut x, w.max);
            out.push(x);
        }
    }
    let mut specs = Vec::with_capacity(w.max as usize);
    for i in 0..w.max {
        let mut s = spec.clone();
        set(&mut s, "slot", Value::Int(i));
        set(&mut s, "count", Value::Null);
        set(&mut s, "distribute", Value::Null);
        specs.push(s);
    }
    let mut a = a.clone();
    let Value::Obj(top) = &mut a else {
        return None;
    };
    let (_, Value::Obj(f)) = top.iter_mut().find(|(n, _)| n == "args")? else {
        return None;
    };
    for (n, v) in f.iter_mut() {
        match n.as_str() {
            "announcement" => set(v, "targets", Value::Arr(std::mem::take(&mut specs))),
            "body" => set(v, "instructions", Value::Arr(std::mem::take(&mut out))),
            _ => {}
        }
    }
    Some((a, rest_len))
}

/// One divided spell, activated or triggered ability (see the module).
fn ability(a: &Value) -> Answer<Ability> {
    let w = word(a)?;
    let (spread, rest_len) = spread(a, &w)?;
    let since = crate::fields::mark();
    let lowered = super::super::ability::ability(&spread);
    if lowered.is_ok() {
        credit_trailing(since, a, &spread, rest_len);
    }
    Some(lowered.and_then(|mut ab| {
        let (Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. }) = &mut ab
        else {
            return Err(shape("divided target"));
        };
        // A minimum of 1 makes the first target required: it is plain, and
        // the second continues its word (CR 601.2c).
        let spec = b.targets.first().cloned().ok_or_else(|| shape("divided target"))?;
        let places: Vec<Option<u8>> = (0..b.targets.len())
            .map(|i| (i > 0 || !w.required).then_some(i as u8))
            .collect();
        super::m1_t4::mark(&mut b.targets, &places)?;
        let (up_to, total) = match &w.dynamic {
            Some(d) => {
                let n = crate::lower::filter::number(d)?;
                (n.clone(), n)
            }
            None => (Num::Fixed(w.max as i32), Num::Fixed(w.total as i32)),
        };
        if w.run {
            run_word(b, &total);
        }
        b.divided = Some(TargetForm::Divided { spec, up_to, total });
        Ok(ab)
    }))
}

/// `b`'s one place made a run word (CR 601.2c, 601.2d): `total`, the announced X or a number
/// read from the game, bounds its picks, since each takes at least 1 of it, and the damage to
/// the place is dealt to each pick with its own share (`gx-compile`'s `routine::word`,
/// `RUN_SHARE`).
fn run_word(b: &mut Body, total: &Num) {
    let max_x = *total == Num::X;
    b.counts.push(TargetCount {
        start: 0,
        places: 1,
        min_x: false,
        max_x,
    });
    b.read = (!max_x).then(|| TargetRead {
        start: 0,
        places: 1,
        max: total.clone(),
    });
    for e in &mut b.effects {
        if let Effect::Damage {
            to: to @ (Recipient::Target(0) | Recipient::Objects(ObjSet::One(ObjRef::Target(0)))),
            amount: Num::Share(0),
        } = e
        {
            *to = Recipient::Objects(ObjSet::RunWord);
        }
    }
}

/// `DistributedShare(i)`: target `i`'s share (CR 601.2d).
fn number(v: &Value) -> Answer<Num> {
    if v.get("kind")?.str()? != "DistributedShare" {
        return None;
    }
    let i = v.get("args")?.int().and_then(|i| u8::try_from(i).ok());
    Some(i.map(Num::Share).ok_or_else(|| shape("divided share")))
}

/// The word's count kind is lowered here, in a divided spell, activated or triggered ability only.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Count::Between" && word(a).is_some_and(|w| spread(a, &w).is_some())
}
