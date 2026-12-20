//! `gx-front::lower::lanes::m1_t5`: "N damage or counters divided as you
//! choose among up to K targets" (CR 601.2d, 115.1, 120.2, 122.1, 608.2b).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a spell, activated or triggered ability with one target word, `count: UpTo(Constant K)` or `Between(1 or 0, Constant K)` with `2 <= K <= 8`, `distribute: Constant N` with `K <= N`, no chooser or constraint, whose leading instructions are `DealDamage` or `PutCounters` of `DistributedShare(0)` to `Targets(0)` (followed optionally by instructions that name no target or share) | `K` targets (`TargetKind::UpTo`, the first plain for a minimum of 1), `Body::divided` = `Divided { total: N }`, each divided instruction once per target `i` with `Targets(i)` and `Value::Share(i)`, then any trailing instructions once | 601.2d, 115.1, 120.2, 122.1 |
//! | the same spell whose `distribute` is not constant (an aggregate read as it is cast), whose count is `UpTo(distribute)` or `AnyNumber` ("among any number of target creatures") and whose word names objects | one optional place and a run word (`TargetCount` with no X bound, the damage on `Objects(RunWord)` with `Share(0)`), `Divided { up_to: total, total }` with the total's `Value`; the engine sizes the run by the total read as the spell is cast, at most 32 picks, and asks each pick its share (#4344) | 601.2c, 601.2d, 115.1d |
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
use gx_ir::effect::{Body, Effect, Recipient, TargetCount, TargetForm};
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
        (_, Value::Obj(m)) => m.iter_mut().all(|(_, x)| retarget(x, i)),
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

/// `a` with the word spread one spec per target and each leading divided
/// instruction once per target, followed by any trailing instructions that
/// name no target or share; `None` for any other body shape.
fn spread(a: &Value, w: &Word) -> Option<Value> {
    let args = a.get("args")?;
    let spec = args.get("announcement")?.get("targets")?.arr()?.first()?;
    let instrs = args.get("body")?.get("instructions")?.arr()?;
    let constant = w.dynamic.is_none();
    let divided = |x: &Value| {
        let op = (x.get("kind").and_then(Value::str) == Some("Effect"))
            .then(|| x.get("args")?.get("operation")?.get("kind")?.str())
            .flatten();
        (op == Some("DealDamage") || (constant && op == Some("PutCounters"))) && has_share(x)
    };
    let head = instrs.iter().take_while(|x| divided(x)).count();
    let rest = &instrs[head..];
    if head == 0 || (!rest.is_empty() && (!constant || rest.iter().any(names_target_or_share))) {
        return None;
    }
    let (mut specs, mut out) = (vec![], vec![]);
    for i in 0..w.max {
        let mut s = spec.clone();
        set(&mut s, "slot", Value::Int(i));
        set(&mut s, "count", Value::Null);
        set(&mut s, "distribute", Value::Null);
        specs.push(s);
        for x in &instrs[..head] {
            let mut x = x.clone();
            retarget(&mut x, i).then_some(())?;
            out.push(x);
        }
    }
    out.extend(rest.iter().cloned());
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
    Some(a)
}

/// One divided spell, activated or triggered ability (see the module).
fn ability(a: &Value) -> Answer<Ability> {
    let w = word(a)?;
    let spread = spread(a, &w)?;
    Some(super::super::ability::ability(&spread).and_then(|mut ab| {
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
        b.divided = Some(TargetForm::Divided {
            spec,
            up_to,
            total,
        });
        if w.run {
            run_word(b);
        }
        Ok(ab)
    }))
}

/// `b`'s one place made a run word (CR 601.2c, 601.2d): no X bounds its picks, and the
/// damage to the place is dealt to each pick with its own share (`gx-compile`'s
/// `routine::word`, `RUN_SHARE`).
fn run_word(b: &mut Body) {
    b.counts.push(TargetCount {
        start: 0,
        places: 1,
        min_x: false,
        max_x: false,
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
    let Some(w) = word(a).filter(|w| spread(a, w).is_some()) else {
        return false;
    };
    k == "Count::Between" || (w.dynamic.is_some() && matches!(k, "Count::UpTo" | "Count::AnyNumber"))
}
