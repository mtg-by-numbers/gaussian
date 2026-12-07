//! `gx-front::lower::lanes::m1_t5`: "N damage divided as you choose among up to
//! K targets" (CR 601.2d, 115.1, 120.2, 608.2b).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a spell with one target word, `count: UpTo(Constant K)` or `Between(1 or 0, Constant K)` with `2 <= K <= 8`, `distribute: Constant N` with `K <= N`, no chooser or constraint, whose every instruction is a `DealDamage` of `DistributedShare(0)` to `Targets(0)` | `K` targets (`TargetKind::UpTo`, the first plain for a minimum of 1), `Body::divided` = `Divided { total: N }`, and each instruction once per target `i` with `Targets(i)` and `Value::Share(i)` | 601.2d, 115.1, 120.2 |
//! | `DistributedShare(i)` | `Value::Share(i)` | 601.2d |
//!
//! The controller divides `N` as the spell is put on the stack, at least 1 to
//! each chosen target (CR 601.2d); each damage reads its target's share at
//! resolution, and a target gone illegal by then loses its share (CR 608.2b).
//! Any other division (a count of X, a total that is not constant, an
//! activated or triggered ability, other instructions) keeps today's refusal.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::shape;
use gx_ir::ability::Ability;
use gx_ir::effect::TargetForm;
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

/// A divided word: its most targets, its total and whether one is required.
struct Word {
    max: i64,
    total: i64,
    required: bool,
}

fn constant(v: &Value) -> Option<i64> {
    (v.get("kind")?.str()? == "Constant")
        .then(|| v.get("args")?.int())
        .flatten()
}

/// The divided word of spell ability `a`, when it is one this lane lowers.
fn word(a: &Value) -> Option<Word> {
    if a.get("kind")?.str()? != "Spell" {
        return None;
    }
    let ann = a.get("args")?.get("announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    let [t] = ann.get("targets")? .arr()? else {
        return None;
    };
    let c = t.get("count")?;
    let (min, max) = match c.get("UpTo") {
        Some(u) => (0, constant(u)?),
        None => {
            let b = c.get("Between")?;
            (constant(b.get("minimum")?)?, constant(b.get("maximum")?)?)
        }
    };
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let total = constant(t.get("distribute")?)?;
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

/// `a` with the word spread one spec per target and each instruction once
/// per target; `None` when an instruction is not a divided damage.
fn spread(a: &Value, w: &Word) -> Option<Value> {
    let args = a.get("args")?;
    let spec = args.get("announcement")?.get("targets")?.arr()?.first()?;
    let instrs = args.get("body")?.get("instructions")?.arr()?;
    let damage = |x: &Value| {
        x.get("kind").and_then(Value::str) == Some("Effect")
            && x.get("args")
                .and_then(|a| a.get("operation")?.get("kind")?.str())
                == Some("DealDamage")
    };
    if instrs.is_empty() || !instrs.iter().all(damage) {
        return None;
    }
    let (mut specs, mut out) = (vec![], vec![]);
    for i in 0..w.max {
        let mut s = spec.clone();
        set(&mut s, "slot", Value::Int(i));
        set(&mut s, "count", Value::Null);
        set(&mut s, "distribute", Value::Null);
        specs.push(s);
        for x in instrs {
            let mut x = x.clone();
            retarget(&mut x, i).then_some(())?;
            out.push(x);
        }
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
    Some(a)
}

/// One divided spell (see the module).
fn ability(a: &Value) -> Answer<Ability> {
    let w = word(a)?;
    let spread = spread(a, &w)?;
    Some(super::super::ability::ability(&spread).and_then(|mut ab| {
        let Ability::Spell(b) = &mut ab else {
            return Err(shape("divided target"));
        };
        // A minimum of 1 makes the first target required: it is plain, and
        // the second continues its word (CR 601.2c).
        let spec = b.targets.first().cloned().ok_or_else(|| shape("divided target"))?;
        let places: Vec<Option<u8>> = (0..b.targets.len())
            .map(|i| (i > 0 || !w.required).then_some(i as u8))
            .collect();
        super::m1_t4::mark(&mut b.targets, &places)?;
        b.divided = Some(TargetForm::Divided {
            spec,
            up_to: Num::Fixed(w.max as i32),
            total: Num::Fixed(w.total as i32),
        });
        Ok(ab)
    }))
}

/// `DistributedShare(i)`: target `i`'s share (CR 601.2d).
fn number(v: &Value) -> Answer<Num> {
    if v.get("kind")?.str()? != "DistributedShare" {
        return None;
    }
    let i = v.get("args")?.int().and_then(|i| u8::try_from(i).ok());
    Some(i.map(Num::Share).ok_or_else(|| shape("divided share")))
}

/// The word's count kind is lowered here, in a divided spell only.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Count::Between" && word(a).is_some_and(|w| spread(a, &w).is_some())
}
