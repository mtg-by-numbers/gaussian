//! `gx-front::lower::lanes::m1_t5`: "N damage or counters divided as you
//! choose among up to K targets" (CR 601.2d, 115.1, 120.2, 122.1, 608.2b).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a spell, activated or triggered ability with a target word, `count: UpTo(Constant K)` or `Between(1 or 0, Constant K)` with `2 <= K <= 8`, `distribute: Constant N` with `K <= N`, no chooser or constraint (alone, or first and with no least number before words of a fixed number of targets, which take no share), whose leading instructions are `DealDamage`, `PutCounters` or a shield (`CreateReplacement`) of `DistributedShare(0)` to `Targets(0)` (followed optionally by instructions that read no share) | `K` targets (`TargetKind::UpTo`, the first plain for a minimum of 1), `Body::divided` = `Divided { total: N }`, each divided instruction once per target `i` with `Targets(i)` and `Value::Share(i)`, then any trailing instructions once | 601.2d, 115.1, 120.2, 122.1 |
//! | a word of objects, or of "any target" that is dealt damage, last after fixed single targets, whose `count` is `AnyNumber` or `UpTo` of its own `distribute` ("among any number of target creatures"): the announced X or a number read from the game, or a constant beside other targets | one optional place and a run word (`xrun::divided`), `Divided { up_to: total, total }`; the engine sizes the run by the total as the targets are chosen and asks each pick its share | 601.2c, 601.2d, 602.2b, 603.3d, 115.1d |
//! | a spell or an activated ability with a total not constant that the run does not take (one that names X beside a number, a shield on "any target") | `MAX_READ` (7) optional targets, the same `Divided` | 601.2d, 602.2b |
//! | `DistributedShare(i)` | `Value::Share(i)` | 601.2d |
//!
//! The controller divides `N` as the spell is put on the stack, at least 1 to
//! each chosen target (CR 601.2d); each damage reads its target's share at
//! resolution, and a target gone illegal by then loses its share (CR 608.2b).
//! An activated or triggered ability with a constant total divides the same
//! way (CR 602.2b, 603.3d). Any other division (a count of X over players, other instructions) keeps its refusal.
//!
//! The routine holds one register per target and one for every share, so a
//! word reads at most 7 targets; a constant word of 8 lowers and is refused at
//! compile (`compile:registers`). A legal choice above 7 is not offered: that
//! is the store's size (`MAX_TARGETS`), not this lane's.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{constant, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::TargetForm;
use gx_ir::value::Value as Num;

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    number: Some(number),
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
}


/// The divided word of spell, activated or triggered ability `a`, when it is
/// one this lane lowers.
fn word(a: &Value) -> Option<Word> {
    let kind = a.get("kind")?.str()?;
    if !matches!(kind, "Spell" | "Activated" | "Triggered") {
        return None;
    }
    let args = a.get("args")?;
    let ann = args.get("announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    let [t, others @ ..] = ann.get("targets")?.arr()? else {
        return None;
    };
    let c = t.get("count")?;
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let dist = t.get("distribute")?;
    let Some(total) = constant(dist) else {
        if kind == "Triggered" || !others.is_empty() {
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
        .then(|| Word {
            max: MAX_READ,
            total: 0,
            required: false,
            dynamic: Some(dist.clone()),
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
        && (others.is_empty() || min == 0 && (1i64..).zip(others).all(|(i, t)| fixed(t, i)))
        && (2..=MAX).contains(&max)
        && max <= total)
        .then_some(Word {
            max,
            total,
            required: min == 1,
            dynamic: None,
        })
}

/// Whether spec `t` at slot `i`, after the divided word, is of a fixed number of targets (CR 601.2c): it
/// takes no share, and its filter names no target.
fn fixed(t: &Value, i: i64) -> bool {
    let n = t.get("count").and_then(|c| constant(c.get("Exactly")?));
    let free = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    n.is_some()
        && t.get("slot").and_then(Value::int) == Some(i)
        && free("chooser")
        && free("constraints")
        && free("distribute")
        && t.get("filter").is_none_or(|f| !names_target_or_share(f))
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
pub(super) fn names_target_or_share(v: &Value) -> bool {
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

/// The branch `inst`, whose arms deal a divided or a whole amount (CR 608.2c), with each arm for `max`
/// places: its divided instructions once per target, any other on the whole word.
fn expand_arms(inst: &Value, max: i64, is_divided: &impl Fn(&Value) -> bool) -> Option<Value> {
    if inst.get("kind")?.str()? != "If" || names_target_or_share(inst.get("args")?.get("condition")?) {
        return None;
    }
    let map = crate::lower::total_word::Map::first_of(max, 0);
    let mut out = inst.clone();
    let args = crate::lower::total_word::field_mut(&mut out, "args")?;
    let mut shares = false;
    for key in ["then", "otherwise"] {
        let steps = crate::lower::total_word::field_mut(crate::lower::total_word::field_mut(args, key)?, "instructions")?;
        let mut new = Vec::new();
        for x in steps.arr()? {
            if is_divided(x) {
                new.extend(expand_divided(core::slice::from_ref(x), max)?);
                shares = true;
            } else if has_share(x) {
                return None;
            } else {
                let mut x = x.clone();
                crate::lower::total_word::rewrite(&mut x, &map);
                new.push(x);
            }
        }
        *steps = Value::Arr(new);
    }
    // Wrong lowering (CR 608.2c): the amount stays divided where the text says "instead".
    if crate::toggle::on("divided-instead-ignored") {
        let divided = args.get("otherwise")?.clone();
        *crate::lower::total_word::field_mut(args, "then")? = divided;
    }
    shares.then_some(out)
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

/// Credits `Targets(0)` nodes in `v` that `total_word::rewrite` replaced with a union (#3536).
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
    let (spec, others) = args.get("announcement")?.get("targets")?.arr()?.split_first()?;
    let instrs = args.get("body")?.get("instructions")?.arr()?;
    let constant = w.dynamic.is_none();
    let is_divided = |x: &Value| {
        let op = (x.get("kind").and_then(Value::str) == Some("Effect"))
            .then(|| x.get("args")?.get("operation")?.get("kind")?.str())
            .flatten();
        let shield = op == Some("CreateReplacement");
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
        let one = instrs.get(pre)?;
        let wrapped = expand_wrapped(one, w.max, &is_divided)
            .or_else(|| others.is_empty().then(|| expand_arms(one, w.max, &is_divided))?)?;
        out.extend(instrs[..pre].iter().cloned());
        out.push(wrapped);
        &instrs[pre + 1..]
    } else {
        return None;
    };
    let rest_len = rest.len();
    if !rest.is_empty() {
        if !constant || rest.iter().any(has_share) {
            return None;
        }
        let map = crate::lower::total_word::Map::first_of(w.max, others.len());
        for x in rest {
            let mut x = x.clone();
            crate::lower::total_word::rewrite(&mut x, &map);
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
    for (i, t) in (w.max..).zip(others) {
        let mut s = t.clone();
        set(&mut s, "slot", Value::Int(i));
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
    ability_at(a, 0)
}

/// [`ability`] with its spread target references and shares shifted up by `by`
/// (a mode after earlier modes' targets, CR 700.2c).
fn ability_at(a: &Value, by: u8) -> Answer<Ability> {
    // CR 601.2c, 601.2d: a word of objects bounded by the amount alone is a run word.
    if by == 0
        && let Some(ab) = crate::lower::xrun::divided(a)
    {
        return Some(Ok(ab));
    }
    // CR 207.2c: an ability word around the ability says nothing about its targets.
    let mut a = a;
    while a.get("kind").and_then(Value::str) == Some("WithPresentation") {
        a = a.get("args")?.get("ability")?;
    }
    let w = word(a)?;
    let (mut spread, rest_len) = spread(a, &w)?;
    let unshifted = (by > 0).then(|| spread.clone());
    if by > 0
        && let Value::Obj(top) = &mut spread
        && let Some((_, Value::Obj(f))) = top.iter_mut().find(|(n, _)| n == "args")
    {
        for (n, v) in f.iter_mut() {
            match n.as_str() {
                "announcement" => *v = crate::lower::modal::shift_ann(v, i64::from(by)),
                "body" => *v = crate::lower::modal::shift(v, i64::from(by)),
                _ => {}
            }
        }
    }
    let since = crate::fields::mark();
    let lowered = super::super::ability::ability(&spread);
    if lowered.is_ok() {
        // CR 700.2c: the words of a later mode, whose places only moved up behind the earlier modes' targets.
        if let Some(own) = &unshifted {
            crate::fields::read_rewritten(since, own, &spread);
        }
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
            .map(|i| ((i > 0 || !w.required) && (i as i64) < w.max).then_some(i as u8))
            .collect();
        crate::lower::total_word::mark(&mut b.targets, &places)?;
        let (up_to, total) = match &w.dynamic {
            Some(d) => {
                let n = crate::lower::filter::number(d)?;
                (n.clone(), n)
            }
            None => (Num::Fixed(w.max as i32), Num::Fixed(w.total as i32)),
        };
        b.divided = Some(TargetForm::Divided { spec, up_to, total });
        Ok(ab)
    }))
}

/// The body of a mode or of a reflexive trigger (CR 700.2c, 603.12) whose `announcement` and `body`
/// are those of `a` with a divided word, lowered as a spell's own; `None` for any other.
pub(in crate::lower) fn part(ann: &Value, body: &Value) -> Answer<gx_ir::effect::Body> {
    part_at(ann, body, 0)
}

/// [`part`] for a mode whose targets begin at index `by` in the modal spell's target list (CR 700.2c).
pub(in crate::lower) fn part_at(ann: &Value, body: &Value, by: u8) -> Answer<gx_ir::effect::Body> {
    let a = Value::Obj(vec![
        ("kind".into(), Value::Str("Spell".into())),
        (
            "args".into(),
            Value::Obj(vec![
                ("announcement".into(), ann.clone()),
                ("body".into(), body.clone()),
            ]),
        ),
    ]);
    match ability_at(&a, by)? {
        Ok(Ability::Spell(b)) => Some(Ok(b)),
        Ok(_) => Some(Err(shape("divided target"))),
        Err(r) => Some(Err(r)),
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

