//! `gx-front::lower::lanes::m1_t4_range`: the fixed and the ranged target words `m1_t4`
//! spreads (CR 115.1, 115.3, 601.2c, 603.3d).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a `TargetSpec` with `count: Between { minimum: 1, maximum: m }`, both constants, `2 <= m <= 4`, no chooser, constraints or division, in a spell, activated or triggered ability with no modes | one required target, then `m - 1` places `TargetKind::UpTo(base, k)`, `k` from 1, that continue its word: none may be left out before the first target, none repeats an earlier one | 601.2c, 115.3 |
//!
//! It is the row "up to N other targets" already has, written by one spec. Every reference
//! to the word and to a later target is rewritten as for the other words of `m1_t4`. Any
//! other range keeps a refusal that names what stands in the way ([`refuse`]). A divided
//! word is `m1_t5`'s.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_t4::{MAX_TARGETS, MAX_WORD, spell_specs};
use crate::json::Value;
use crate::lower::shape;

/// The parser kinds this lane lowers: none; [`exempt`] answers for each ability.
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

const BETWEEN: &str = "Count::Between";

/// Whether member `k` of spec `t` is absent, null or empty.
fn plain(t: &Value, k: &str) -> bool {
    t.get(k)
        .is_none_or(|v| v.is_null() || v.arr() == Some(&[]))
}

fn constant(v: &Value) -> Option<i64> {
    (v.get("kind")?.str()? == "Constant").then(|| v.get("args")?.int())?
}

/// The count `n` of a fixed multi-target object spec (`Exactly(Constant(n))`,
/// `2 <= n <= MAX_TARGETS`, plain chooser, constraints and distribute, CR 115.1,
/// 115.3, 601.2c) that `m1_t4` spreads into `n` required distinct slots.
pub(super) fn fixed_multi(t: &Value) -> Option<i64> {
    let n = constant(t.get("count")?.get("Exactly")?)?;
    ((2..=MAX_TARGETS as i64).contains(&n) && word_kind(t) && plain_word(t)).then_some(n)
}

fn word_kind(t: &Value) -> bool {
    t.get("kind").is_some_and(|k| {
        k.get("Object").is_some() || matches!(k.str(), Some("Player" | "DamageRecipient"))
    })
}

fn plain_word(t: &Value) -> bool {
    plain(t, "chooser") && plain(t, "constraints") && plain(t, "distribute")
}

/// The most targets of a plain range word this lane lowers (module table).
pub(super) fn range(t: &Value) -> Option<i64> {
    let b = t.get("count")?.get("Between")?;
    let (min, max) = (constant(b.get("minimum")?)?, constant(b.get("maximum")?)?);
    (min == 1 && (2..=MAX_WORD).contains(&max) && word_kind(t) && plain_word(t)).then_some(max)
}

/// The place of target `p` of a range word whose first target is `start`: its place in the
/// word when it may be left unchosen (CR 601.2c), and the earlier targets a required one
/// must differ from (CR 115.3).
pub(super) fn place(p: i64, start: u8) -> (Option<u8>, (u8, u8)) {
    // Scoped wrong lowerings (CR 601.2c, 115.3).
    if crate::toggle::on("range-exact-at-its-maximum") {
        return (None, if p > 0 { (start, start + p as u8) } else { (0, 0) });
    }
    if crate::toggle::on("range-place-may-repeat") && p > 0 {
        return (Some(0), (0, 0));
    }
    let required = p == 0 && !crate::toggle::on("range-minimum-zero");
    ((!required).then_some(p as u8), (0, 0))
}

/// How many `Between` counts `v` holds.
fn ranges(v: &Value) -> usize {
    match v {
        Value::Arr(a) => a.iter().map(ranges).sum(),
        Value::Obj(o) => o
            .iter()
            .map(|(k, x)| usize::from(k == "Between") + ranges(x))
            .sum(),
        _ => 0,
    }
}

/// The ability's own range words this lane lowers.
fn own(a: &Value) -> usize {
    spell_specs(a).map_or(0, |(_, ts)| {
        ts.iter().filter(|t| range(t).is_some()).count()
    })
}

/// Whether `k` is `Count::Between` and every one in ability `a` counts a word [`range`]
/// takes.
fn exempt(a: &Value, k: &str) -> bool {
    k == BETWEEN && own(a) > 0 && own(a) == ranges(a)
}

/// Why spec `t`, whose count is a range, is not lowered.
fn why(t: &Value) -> &'static str {
    let b = t.get("count").and_then(|c| c.get("Between"));
    let bound = |k: &str| b.and_then(|b| constant(b.get(k)?));
    if !plain(t, "distribute") {
        "divided target range"
    } else if !plain(t, "chooser") {
        "target range chooser"
    } else if !plain(t, "constraints") {
        "target range constraint"
    } else {
        match (bound("minimum"), bound("maximum")) {
            (Some(_), Some(m)) if m > MAX_TARGETS as i64 => "target range over eight targets",
            (Some(_), Some(_)) if range(t).is_some() => "target range in a mode",
            (Some(_), Some(_)) => "target range bounds",
            _ => "target range not constant",
        }
    }
}

/// The reasons of every target spec in `v` that counts a range.
fn reasons(v: &Value, out: &mut Vec<String>) {
    if v.get("count").is_some_and(|c| c.get("Between").is_some()) && v.get("slot").is_some() {
        out.push(shape(why(v)));
    }
    match v {
        Value::Arr(a) => a.iter().for_each(|x| reasons(x, out)),
        Value::Obj(o) => o.iter().for_each(|(_, x)| reasons(x, out)),
        _ => {}
    }
}

/// What a refused `Count::Between` of ability `a` reports instead of itself: for each range
/// word the thing that keeps it out; `None` when some range counts no target.
pub(crate) fn refuse(a: &Value, k: &str) -> Option<Vec<String>> {
    if k != BETWEEN {
        return None;
    }
    let mut out = vec![];
    reasons(a, &mut out);
    (out.len() == ranges(a)).then_some(out)
}
