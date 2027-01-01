//! `gx-front::lower::total_word`: the target words of an ability with more than one place or an optional one: a
//! number of targets, "up to" one, one for each player, X or any number, and what the targets of a word have
//! in common or add up to (CR 115.1, 601.2c, 107.3a).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a `TargetSpec` with `count: UpTo(Constant n)`, `1 <= n <= 8`, no chooser, constraints or division, in a spell, activated or triggered ability with no modes | `n` targets, each `TargetKind::UpTo(base, k)` at its place `k` in the word; a word of `n >= 5` is read as one set ([`big_word`]) | 115.1, 601.2c |
//! | a plain `TargetSpec` with `count: Exactly(Constant n)`, `2 <= n <= 8`, no chooser, constraints or division, in a spell, activated, triggered, or modal ability | `n` required targets, each later target `start + p` filtered with `Not(SameObject(Target(k)))` for `start <= k < start + p` | 115.1, 115.3, 601.2c |
//! | a `TargetSpec` with `count: Between { minimum: 1, maximum: m }`, both constants, `2 <= m <= 4`, no chooser, constraints or division, in a spell, activated or triggered ability, or a mode of a modal ability | one required target, then `m - 1` places `TargetKind::UpTo(base, k)`, `k` from 1, that continue its word: none may be left out before the first target, none repeats an earlier one | 601.2c, 115.3, 700.2c |
//! | a battlefield object `TargetSpec` with `count: PerPlayer { each: UpTo(Constant 1), players }`, `players` the controller's opponents (`OpponentsOf`) or `All`, plain chooser, constraints and division | 7 (`OpponentsOf`) or 8 (`All`) independent `UpTo(base, 0)` places, filtered by `Relation::You` (for `All`) and `Relation::OpponentSeat(0..7)` | 115.1c, 101.4, 601.2c |
//! | "any number of target ..." with the one constraint `DifferentOwners`, cards in graveyards | the 8 places of the "All" row above: one of each player at most | 601.2c, 108.4a |
//! | `Targets(s)` of that word, `n > 1` | `ObjSet::Union` of its `n` targets (one batch, `routine::members`) | 608.2c, 608.2b |
//! | `Target { slot: s, index: i }` of that word | target `start(s) + i` | 115.1 |
//! | such a word with the one constraint `DifferentFromTarget(s - 1)` ("up to two other targets"), the spec before it one plain target | its places start at 1, so the word continues target `s - 1`'s and none of its targets may be that target again | 115.3, 601.2c |
//! | a spell's `TargetSpec` with `count: Exactly(AnnouncedX)`, `UpTo(AnnouncedX)` or `AnyNumber`, an object word with no chooser, constraints or division, no modes | the places the other targets leave of eight, each `TargetKind::UpTo(base, k)`, and for an X a `Body::counts` entry the announce step reads (min X for "X", none for "up to X"; max X) | 115.1d, 601.2c, 107.3a |
//! | the same word on an activated ability (X announced with its cost), or "any number of" on a triggered one (two such words share the places the other targets leave, half each); "X" and "up to X" on a triggered ability are refused (its X is not announced) | 602.2b, 603.3d |
//! | that "any number of" word with the one constraint "total mana value or power N or less" (N a number, or the cast X of the source) in a spell, activated or triggered ability with no modes, also under `Scoped` | spread as above, the constraint dropped and kept as a `Body::totals` row the announce step reads | 601.2c, 608.2b |
//! | an "up to N" or plain word with the one constraint `CommonProperty(Owners)` ("from a single graveyard") | the constraint dropped, each later target filtered "controlled by the controller of the word's first target" ([`share`]) | 601.2c, 108.4a |
//! | "two" or "up to two target" permanents with the one constraint `DifferentControllers` | the constraint dropped, the second target filtered not "controlled by the controller of the first" ([`share`]) | 601.2c, 608.2b |
//! | one target with the one constraint `DifferentFromTarget(j)` ("any other target"), spec `j` one plain target | the constraint dropped, the target filtered not the same as target `j` ([`share`]) | 115.3, 601.2c |
//! | "two target" objects with the one constraint `CommonProperty(CardTypes)`, `CommonProperty(CreatureTypes)` or `NoCommonProperty(CreatureTypes)` | the constraint dropped, the second target filtered `Filter::Alike` with the first ([`share`]) | 601.2c, 608.2b |
//! | the same word on a target of a mode of a modal spell | spread as above inside the mode ([`spread_mode`]); the modes' targets stay concatenated in mode order | 700.2c, 601.2c |
//!
//! The word's specs stay one per target, so every later target and every
//! reference to it moves up by `n - 1`. The engine reads the up-to mask the
//! compiled row keeps (`gx_compile::layout::upto`): an unchosen target ends
//! its word, and a later target of the word never repeats an earlier one.
//! Any other count, a body that names the word as one object while `n > 1`
//! (a damage recipient, a player set), or more than eight targets in all
//! keeps its refusal, and so does "other" after an optional target (DONE
//! there would end the "other" word too).
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::lanes::Answer;
use super::{constant, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Effect, TargetCount, TargetKind, TargetTotal, TotalCap, TotalProp};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};

/// The refusal of an "other" target this lane does not lower (module table).
const OTHER: &str = "SelectionConstraint::DifferentFromTarget";
/// The refusal of a per-player target count this lane does not lower.
const PER_PLAYER: &str = "Count::PerPlayer";

/// The most targets of one word whose arms are read one each (the engine reads
/// up to four earlier targets back, `gx_prog::filter::MAX_TARGET_REFS`); a
/// longer "up to" word is read as one set.
pub(in crate::lower) const MAX_WORD: i64 = 4;
/// The most targets of one ability (`gx-compile` refuses more).
pub(in crate::lower) const MAX_TARGETS: usize = 8;
/// The key that marks a union this lane wrote, so [`set`] lowers only it.
pub(in crate::lower) const MARK: &str = "up_to_word";
const WHOLE: &str = "up_to_set";
/// The refusal of a word whose picks the places left of eight would cut short (CR 601.2c, #4344).
pub(in crate::lower) const CUT: &str = "word of any number past eight places";

/// The count `n` of an "up to `n` target" spec this lane lowers, optionally
/// carrying one total-property cap ([`total_of`], CR 601.2c).
fn up_to_with(t: &Value, totals: Option<bool>) -> Option<(i64, bool)> {
    let c = t.get("count")?.get("UpTo")?;
    let n = (c.get("kind")?.str()? == "Constant").then(|| c.get("args")?.int())??;
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let totaled = t.get("kind")?.get("Object").is_some()
        && totals.is_some_and(|tr| total_of(t, tr).is_some());
    ((1..=MAX_TARGETS as i64).contains(&n)
        && plain("chooser")
        && (plain("constraints")
            || other(t).is_some()
            || totaled
            || matches!(shared(t), Some(Shared::Owner | Shared::Apart)))
        && plain("distribute"))
    .then_some((n, totaled))
}

/// The count `n` of an "up to `n` target" spec without a total cap.
fn up_to(t: &Value) -> Option<i64> {
    up_to_with(t, None).map(|(n, _)| n)
}

/// The target specs of `a` when it is a spell or ability with no modes.
pub(in crate::lower) fn spell_specs(a: &Value) -> Option<(&str, &[Value])> {
    let mut x = a;
    while matches!(
        x.get("kind").and_then(Value::str),
        Some("WithPresentation" | "Scoped")
    ) {
        x = x.get("args")?.get("ability")?;
    }
    let k = x.get("kind").and_then(Value::str)?;
    if !matches!(k, "Spell" | "Activated" | "Triggered") {
        return None;
    }
    let ann = x.get("args")?.get("announcement")?;
    let specs = ann.get("targets")?.arr()?;
    ann.get("modes")
        .is_none_or(Value::is_null)
        .then_some((k, specs))
}

/// Whether `a` is a triggered ability with an "X target" or "up to X target"
/// word: the X is its event's or source's, never announced, so it is refused
/// by name (CR 603.3d, 107.3).
fn trigger_x(a: &Value) -> bool {
    // CR 701.37c: that X is the event's.
    super::lanes::m1_t4_read::monstrous_x(a).is_none()
        && spell_specs(a).is_some_and(|(k, ts)| {
            k == "Triggered"
                && ts
                    .iter()
                    .any(|t| variable(t).is_some_and(|v| v != Var::Any))
        })
}

/// The earlier slot `j` of an "up to N other targets" word's one constraint,
/// `DifferentFromTarget(j)` (CR 115.3: "other" excludes target `j`).
fn other(t: &Value) -> Option<i64> {
    let [c] = t.get("constraints")?.arr()? else {
        return None;
    };
    c.get("DifferentFromTarget")?.int()
}

/// The place the first target of spec `s` takes in its word: 0, or 1 for
/// "up to N other targets" (CR 601.2c), which continues the plain target just
/// before it so no target of it repeats that one. `None`: "other" this lane
/// does not lower.
fn first_place(specs: &[Value], s: usize) -> Option<u8> {
    match up_to(&specs[s]).and(other(&specs[s])) {
        None => Some(0),
        Some(j) if s > 0 && j == s as i64 - 1 && continuable(&specs[s - 1]) => Some(1),
        Some(_) => None,
    }
}

/// The earlier plain target that spec `s`, "any other target", must differ from (CR 115.3).
fn other_one(specs: &[Value], s: usize) -> Option<i64> {
    let (t, j) = (&specs[s], other(&specs[s])?);
    let plain = |k: &str| t.get(k).is_none_or(Value::is_null);
    let one = super::ability::count_one(t.get("count")?) == Ok(1);
    let first = specs[..s].get(usize::try_from(j).ok()?)?;
    (one && plain("chooser") && plain("distribute") && continuable(first)).then_some(j)
}

/// Sets field `k` of `c` to `v` when it has one.
fn clear(c: &mut Value, k: &str, v: Value) {
    if let Some(x) = field_mut(c, k) {
        *x = v;
    }
}

/// Whether spec `t` at slot `s` is a plain target the "other" word at slot
/// `s + 1` may continue: exactly one, required, with no constraint, so a
/// DONE on the word never ends it (CR 601.2c).
fn continuable(t: &Value) -> bool {
    let one = t
        .get("count")
        .is_some_and(|c| super::ability::count_one(c) == Ok(1));
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    one && plain("chooser") && plain("constraints") && plain("distribute")
}

/// The ability's node under any presentation wrapper, mutable.
pub(in crate::lower) fn inner(a: &mut Value) -> Option<&mut Value> {
    if a.get("kind").and_then(Value::str) != Some("WithPresentation") {
        return Some(a);
    }
    inner(field_mut(field_mut(a, "args")?, "ability")?)
}

pub(in crate::lower) fn field_mut<'a>(v: &'a mut Value, k: &str) -> Option<&'a mut Value> {
    match v {
        Value::Obj(m) => m.iter_mut().find(|(n, _)| n == k).map(|(_, v)| v),
        _ => None,
    }
}

/// Where each original slot's targets start and how many it has.
pub(in crate::lower) struct Map {
    start: Vec<i64>,
    count: Vec<i64>,
    /// Slots of a variable-count word, whose union is read as one set.
    whole: Vec<bool>,
}

impl Map {
    /// The first slot's word over `n` places, and each of the `others` slots after it on one.
    pub(in crate::lower) fn first_of(n: i64, others: usize) -> Self {
        let after = (0..others as i64).map(|i| n + i);
        Self {
            start: core::iter::once(0).chain(after).collect(),
            count: core::iter::once(n).chain((0..others).map(|_| 1)).collect(),
            whole: vec![n > MAX_WORD],
        }
    }

    /// The `n` specs with that of slot `q` moved behind the others, one place each.
    pub(in crate::lower) fn moved(q: i64, n: i64) -> Self {
        let to = |s: i64| match s {
            s if s < q => s,
            s if s == q => n - 1,
            s => s - 1,
        };
        Self {
            start: (0..n).map(to).collect(),
            count: (0..n).map(|_| 1).collect(),
            whole: vec![false; n as usize],
        }
    }

    fn slot(&self, s: i64) -> Option<(i64, i64)> {
        let i = usize::try_from(s).ok()?;
        Some((*self.start.get(i)?, *self.count.get(i)?))
    }
}

/// The union of a word's arms, marked as this lane's (`whole`: read as one set).
fn word_union(arms: Vec<Value>, whole: bool) -> Value {
    let mut u = node("Union", Value::Arr(arms));
    if let Value::Obj(o) = &mut u {
        o.push((MARK.into(), Value::Bool(true)));
        if whole {
            o.push((WHOLE.into(), Value::Bool(true)));
        }
    }
    u
}

/// Rewrites target references in a target spec's filter: expands
/// `Not(InSet(Targets(s)))` into per-target `Not(SameObject(Target(j, 0)))`
/// exclusions (CR 115.3) for any spread word of at most `MAX_WORD` places, and
/// rewrites remaining target references once (never double-remapping).
fn rewrite_filter(v: &mut Value, m: &Map) {
    if let Some(s) = not_in_set_targets(v)
        && let Some((start, n)) = m.slot(s)
        && n <= MAX_WORD
    {
        let not_same = |j: i64| {
            let t = node(
                "Target",
                Value::Obj(vec![
                    ("slot".into(), Value::Int(j)),
                    ("index".into(), Value::Int(0)),
                ]),
            );
            node("Not", node("SameObject", t))
        };
        *v = if n == 1 {
            not_same(start)
        } else {
            node(
                "AllOf",
                Value::Arr((start..start + n).map(not_same).collect()),
            )
        };
        return;
    }
    let kind = v.get("kind").and_then(Value::str);
    if matches!(kind, Some("Targets" | "Target")) {
        rewrite(v, m);
        return;
    }
    match v {
        Value::Arr(a) => a.iter_mut().for_each(|x| rewrite_filter(x, m)),
        Value::Obj(o) => o.iter_mut().for_each(|(_, x)| rewrite_filter(x, m)),
        _ => {}
    }
}

/// Raw object slice lookup without crediting the unread-field ledger.
fn raw_obj(v: &Value) -> Option<&[(String, Value)]> {
    match v {
        Value::Obj(m) => Some(m),
        _ => None,
    }
}

/// Member `k` of `v`, found without crediting the unread-field ledger.
pub(in crate::lower) fn raw<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    raw_obj(v)?.iter().find(|(n, _)| n == k).map(|(_, x)| x)
}

/// The target specs of `a` (without crediting the unread-field ledger).
fn raw_spell_specs(a: &Value) -> Option<&[Value]> {
    let mut x = a;
    while matches!(
        raw(x, "kind").and_then(Value::str),
        Some("WithPresentation" | "Scoped")
    ) {
        x = raw(raw(x, "args")?, "ability")?;
    }
    let k = raw(x, "kind")?.str()?;
    if !matches!(k, "Spell" | "Activated" | "Triggered") {
        return None;
    }
    let ann = raw(raw(x, "args")?, "announcement")?;
    if !raw(ann, "modes").is_none_or(Value::is_null) {
        return None;
    }
    raw(ann, "targets")?.arr()
}

/// The slot `s` of `Not(InSet(Targets(s)))`, or `None`.
/// Uses raw lookups and enforces exact `("kind", "args")` shape (`len() == 2`)
/// on all three nodes so no extra sibling key is silently waived.
pub(in crate::lower) fn not_in_set_targets(v: &Value) -> Option<i64> {
    if raw_obj(v)?.len() != 2 || raw(v, "kind")?.str() != Some("Not") {
        return None;
    }
    let inner = raw(v, "args")?;
    if raw_obj(inner)?.len() != 2 || raw(inner, "kind")?.str() != Some("InSet") {
        return None;
    }
    let set = raw(inner, "args")?;
    if raw_obj(set)?.len() != 2 || raw(set, "kind")?.str() != Some("Targets") {
        return None;
    }
    raw(set, "args")?.int()
}

/// Credits original `Not(InSet(Targets(s)))` target-filter nodes rewritten by
/// [`rewrite_filter`] into `AllOf(arms)` (`n >= 2`) by aligning against `arms[0]`.
fn credit_not_in_set(since: crate::fields::Mark, orig: &Value, copy: &Value, m: &Map) {
    if let Some(s) = not_in_set_targets(orig)
        && let Some((_, n)) = m.slot(s)
        && (2..=MAX_WORD).contains(&n)
        && raw(copy, "kind").and_then(Value::str) == Some("AllOf")
        && let Some(arms) = raw(copy, "args").and_then(Value::arr)
        && let Some(first) = arms.first()
    {
        crate::fields::read_rewritten(since, orig, first);
        return;
    }
    match (orig, copy) {
        (Value::Obj(om), Value::Obj(_)) => {
            for (k, v) in om {
                if let Some(w) = raw(copy, k) {
                    credit_not_in_set(since, v, w, m);
                }
            }
        }
        (Value::Arr(os), Value::Arr(cs)) if os.len() == cs.len() => {
            for (v, w) in os.iter().zip(cs) {
                credit_not_in_set(since, v, w, m);
            }
        }
        _ => {}
    }
}

/// Credits `orig`'s target-spec filters against their spread counterparts in
/// `copy`, plus any `Not(InSet(Targets(s)))` nodes rewritten into `AllOf(arms)`.
fn credit_spec_filters(since: crate::fields::Mark, a: &Value, copy: &Value, m: &Map) {
    let (Some(orig_ts), Some(copy_ts)) = (raw_spell_specs(a), raw_spell_specs(copy)) else {
        return;
    };
    for (s, t) in orig_ts.iter().enumerate() {
        if let Some((start, _)) = m.slot(s as i64)
            && let Some(c) = copy_ts.get(start as usize)
        {
            crate::fields::read_rewritten(since, t, c);
            if let (Some(f), Some(cf)) = (raw(t, "filter"), raw(c, "filter")) {
                credit_not_in_set(since, f, cf, m);
            }
        }
    }
}

/// Rewrites every reference to a target in `v` (see the module table).
pub(in crate::lower) fn rewrite(v: &mut Value, m: &Map) {
    let kind = v.get("kind").and_then(Value::str).map(str::to_owned);
    let arg_int = v.get("args").and_then(Value::int);
    match (kind.as_deref(), arg_int) {
        (Some("Targets"), Some(s)) => {
            if let Some((start, n)) = m.slot(s) {
                *v = if n == 1 {
                    node("Targets", Value::Int(start))
                } else {
                    let arms = (start..start + n).map(|j| node("Targets", Value::Int(j)));
                    word_union(arms.collect(), m.whole.get(s as usize) == Some(&true))
                };
            }
            return;
        }
        (Some("Target"), None) => {
            let a = v.get("args");
            let (s, i) = (
                a.and_then(|a| a.get("slot")?.int()),
                a.and_then(|a| a.get("index")?.int()),
            );
            if let (Some((start, n)), Some(i)) = (s.and_then(|s| m.slot(s)), i)
                && let Some(args) = field_mut(v, "args")
            {
                // An index past the word stays out of range and refuses.
                let (slot, index) = if i < n { (start + i, 0) } else { (start, i) };
                if let Some(x) = field_mut(args, "slot") {
                    *x = Value::Int(slot);
                }
                if let Some(x) = field_mut(args, "index") {
                    *x = Value::Int(index);
                }
            }
            return;
        }
        _ => {}
    }
    match v {
        Value::Arr(a) => a.iter_mut().for_each(|x| rewrite(x, m)),
        Value::Obj(o) => o.iter_mut().for_each(|(_, x)| rewrite(x, m)),
        _ => {}
    }
}

pub(in crate::lower) struct SpreadSpecs {
    pub(in crate::lower) specs: Vec<Value>,
    pub(in crate::lower) map: Map,
    pub(in crate::lower) places: Vec<Option<u8>>,
    pub(in crate::lower) opps: Vec<Option<Relation>>,
    /// Earlier target slots `[lo..hi)` a spread required target must differ from (CR 115.3).
    pub(in crate::lower) distinct: Vec<(u8, u8)>,
    /// The variable-count word, if any: (first target, places, count).
    pub(in crate::lower) var: Option<(u8, u8, Var)>,
    /// The total caps of any totaled target words in this announcement.
    pub(in crate::lower) totals: Vec<TargetTotal>,
    /// Whether a word of objects that no total holds small has fewer places than its text allows
    /// picks (CR 601.2c, 115.1d): "X target" or "any number of target" with no run word.
    pub(in crate::lower) cut: bool,
}

enum SpecKind {
    Plain,
    UpTo {
        n: i64,
        first: u8,
        total: bool,
    },
    Fixed(i64),
    /// One to this many targets ([`range`]).
    Range(i64),
    /// One optional target for each of this many qualities ([`one_each`]).
    OneEach(i64),
    /// One target of each of these players; whether it must be chosen.
    PerPlayer(&'static [Relation], bool),
    /// One required target, another than the one of this earlier spec ([`other_one`]).
    Another(i64),
    /// A variable-count word spread to `places` optional places.
    Var {
        places: i64,
        var: Var,
    },
}

/// How many targets a spec of `kind` spreads to.
fn places(kind: &SpecKind) -> i64 {
    match *kind {
        SpecKind::Plain | SpecKind::Another(_) => 1,
        SpecKind::UpTo { n, .. }
        | SpecKind::Fixed(n)
        | SpecKind::Range(n)
        | SpecKind::OneEach(n) => n,
        SpecKind::PerPlayer(rs, _) => rs.len() as i64,
        SpecKind::Var { places, .. } => places,
    }
}

#[derive(Clone, Copy)]
pub(in crate::lower) struct Allow {
    pub(in crate::lower) per_player: bool,
    pub(in crate::lower) fixed: bool,
    pub(in crate::lower) var: bool,
    /// Only "any number of": a trigger's X is not one its controller announces.
    pub(in crate::lower) any_only: bool,
    /// An "any number of" word may carry a total cap ([`total_of`]), kept as a
    /// `Body::totals` row: only where the lowering keeps the row.
    pub(in crate::lower) totals: bool,
}

/// The variable count of `t` this site lowers.
pub(in crate::lower) fn var_of(t: &Value, allow: Allow) -> Option<Var> {
    variable_with(t, allow.totals.then_some(allow.any_only))
        .filter(|v| allow.var && (!allow.any_only || *v == Var::Any))
}

/// How many targets spec `s` of `specs` spreads to when it is no variable word.
pub(in crate::lower) fn fixed_places(specs: &[Value], s: usize, allow: Allow) -> usize {
    classify(specs, s, allow, 0).map_or(1, |k| places(&k) as usize)
}

fn classify(specs: &[Value], s: usize, allow: Allow, rest: i64) -> Option<SpecKind> {
    let (allow_per_player, allow_fixed) = (allow.per_player, allow.fixed);
    let t = &specs[s];
    if let Some(var) = var_of(t, allow) {
        return Some(SpecKind::Var { places: rest, var });
    }
    if allow_per_player && let Some((rs, must)) = per_player(t) {
        return Some(SpecKind::PerPlayer(rs, must));
    }
    if allow_fixed && let Some(n) = fixed_multi(t) {
        return Some(SpecKind::Fixed(n));
    }
    if allow_fixed && let Some(n) = range(t) {
        return Some(SpecKind::Range(n));
    }
    if let Some(of) = one_each(t) {
        return Some(SpecKind::OneEach(of.len() as i64));
    }
    if allow_fixed && let Some(j) = other_one(specs, s) {
        return Some(SpecKind::Another(j));
    }
    if let Some((n, total)) = up_to_with(t, allow.totals.then_some(allow.any_only)) {
        return Some(SpecKind::UpTo {
            n,
            first: if total { 0 } else { first_place(specs, s)? },
            total,
        });
    }
    Some(SpecKind::Plain)
}

/// Turns the constraint of spec `t`, at `slot`, into the filter of `c`, its place `p` ([`share`]).
fn join(c: &mut Value, t: &Value, kind: &SpecKind, (p, slot): (i64, usize)) {
    let how = match *kind {
        SpecKind::Another(j) => Some((j as usize, Shared::Another)),
        SpecKind::PerPlayer(..) if apart(t) => None,
        _ => match shared(t) {
            Some(how) => Some((slot, how)),
            None => return,
        },
    };
    clear(c, "constraints", Value::Arr(vec![]));
    let Some((first, how)) = how.filter(|&(first, _)| p > 0 || first < slot) else {
        return;
    };
    // Scoped wrong lowerings (CR 601.2c, 115.3): the cards may stand in any graveyards, or the
    // targets be of one player or the same one.
    let dropped = match how {
        Shared::Apart | Shared::Another => "targets-apart-dropped",
        _ => "one-graveyard-dropped",
    };
    if !crate::toggle::on(dropped) {
        share(c, first, how);
    }
}

fn push_spec(out: &mut SpreadSpecs, t: &Value, kind: SpecKind) {
    let n = places(&kind);
    let clear_count = !matches!(kind, SpecKind::Plain);
    let clear_other = matches!(kind, SpecKind::UpTo { first: 1, .. });
    let start = out.places.len();
    out.map.start.push(start as i64);
    out.map.count.push(n);
    // A word of five or more object targets is read as one set (`big_word`).
    let is_obj = t.get("kind").and_then(|k| k.get("Object")).is_some();
    out.map.whole.push(match kind {
        SpecKind::Var { .. } => is_obj,
        SpecKind::UpTo { .. } | SpecKind::OneEach(_) => is_obj && n > MAX_WORD,
        _ => false,
    });
    for p in 0..n {
        let idx = out.places.len();
        let mut c = t.clone();
        if let Some(slot) = field_mut(&mut c, "slot") {
            *slot = Value::Int(idx as i64);
        }
        if clear_count {
            clear(&mut c, "count", Value::Null);
        }
        if clear_other
            || matches!(
                kind,
                SpecKind::Var { .. } | SpecKind::UpTo { total: true, .. }
            )
        {
            clear(&mut c, "constraints", Value::Arr(vec![]));
        }
        let slot = out.map.start.len() - 1;
        join(&mut c, t, &kind, (p, slot));
        if let Some(of) = one_each(t) {
            clear(&mut c, "constraints", Value::Arr(vec![]));
            nth_quality(&mut c, slot, (of, p as usize));
        }
        let (place, opp, excl) = match kind {
            SpecKind::Plain | SpecKind::Another(_) => (None, None, (0, 0)),
            SpecKind::UpTo { first, .. } => (Some(first + p as u8), None, (0, 0)),
            SpecKind::Fixed(_) => (
                None,
                None,
                if p > 0 {
                    (start as u8, idx as u8)
                } else {
                    (0, 0)
                },
            ),
            // Each place is a word of its own: one left out does not end the others.
            SpecKind::OneEach(_) => (Some(0), None, (0, 0)),
            SpecKind::Range(_) => {
                let (at, excl) = place(p, start as u8);
                (at, None, excl)
            }
            SpecKind::PerPlayer(rs, must) => {
                let apart = !(apart(t) && crate::toggle::on("targets-apart-dropped"));
                // Scoped wrong lowering (CR 601.2c, 603.3d): a player with nothing legal is passed over.
                let must = must && !crate::toggle::on("each-player-target-optional");
                let place = (!must).then_some(0);
                (place, apart.then_some(rs[p as usize]), (0, 0))
            }
            SpecKind::Var { .. } => (Some(p as u8), None, (0, 0)),
        };
        out.places.push(place);
        out.opps.push(opp);
        out.distinct.push(excl);
        out.specs.push(c);
    }
}

/// Whether spec `t` is a word of more than one place, or of an optional one.
fn spreads(t: &Value, allow: Allow) -> bool {
    up_to_with(t, allow.totals.then_some(allow.any_only)).is_some()
        || (allow.per_player && per_player(t).is_some())
        || (allow.fixed && (fixed_multi(t).is_some() || range(t).is_some()))
        || one_each(t).is_some()
        || var_of(t, allow).is_some()
}

/// The target specs `specs` with each "up to", fixed multi-target, or
/// per-opponent word spread one spec per target, where each original slot's
/// targets landed, each spread target's place in its word (`None` for a
/// required target), its opponent seat index (`Some(k)` for per-opponent
/// targets), and any earlier slots in the same fixed word it must differ from.
/// `None`: no word this lane lowers, or more than eight targets.
pub(in crate::lower) fn spread_specs(
    specs: &[Value],
    allow: Allow,
    room: usize,
) -> Option<SpreadSpecs> {
    // CR 601.2d: a divided word is `m1_t5`'s, whatever stands beside it.
    if specs
        .iter()
        .any(|t| t.get("distribute").is_some_and(|d| !d.is_null()))
    {
        return None;
    }
    let another = |s| allow.fixed && other_one(specs, s).is_some();
    if !(0..specs.len()).any(|s| spreads(&specs[s], allow) || another(s)) {
        return None;
    }
    // One variable word takes the places the other targets leave (the
    // engine holds eight targets in all, `MAX_TARGETS`).
    // Several "any number of" words (no announced X) share those places.
    let vars: Vec<Var> = specs.iter().filter_map(|t| var_of(t, allow)).collect();
    let words = vars.len();
    if words > 1 && vars.iter().any(|v| *v != Var::Any) {
        return None;
    }
    let mut others = 0;
    for (s, t) in specs.iter().enumerate() {
        if var_of(t, allow).is_none() {
            others += places(&classify(specs, s, allow, 0)?);
        }
    }
    let rest = (room as i64 - others) / words.max(1) as i64;
    if words >= 1 && rest < 1 {
        return None;
    }
    let mut out = SpreadSpecs {
        specs: vec![],
        map: Map {
            start: vec![],
            count: vec![],
            whole: vec![],
        },
        places: vec![],
        opps: vec![],
        distinct: vec![],
        var: None,
        totals: vec![],
        cut: false,
    };
    for (s, t) in specs.iter().enumerate() {
        if t.get("slot").and_then(Value::int) != Some(s as i64) {
            return None;
        }
        let kind = classify(specs, s, allow, rest)?;
        record_word_meta(&mut out, t, &kind, allow);
        push_spec(&mut out, t, kind);
    }
    if out.places.len() > room {
        return None;
    }
    for c in &mut out.specs {
        if let Some(f) = field_mut(c, "filter") {
            rewrite_filter(f, &out.map);
        }
    }
    Some(out)
}

fn record_word_meta(out: &mut SpreadSpecs, t: &Value, kind: &SpecKind, allow: Allow) {
    let start = out.places.len() as u8;
    let total_places = match *kind {
        SpecKind::Var { places, var } => {
            out.var = Some((start, places as u8, var));
            out.cut |= t.get("kind").and_then(|k| k.get("Object")).is_some()
                && total_of(t, allow.any_only).is_none();
            allow.totals.then_some(places as u8)
        }
        SpecKind::UpTo { n, total: true, .. } if allow.totals => Some(n as u8),
        _ => None,
    };
    if let Some(places) = total_places
        && let Some((prop, cap)) = total_of(t, allow.any_only)
    {
        out.totals.push(TargetTotal {
            start,
            places,
            prop,
            cap,
        });
    }
}

/// Attaches per-player seat controller filters from `opps` (CR 115.1c).
pub fn apply_opps(ts: &mut [gx_ir::effect::Target], opps: &[Option<Relation>]) {
    for (t, rel) in ts.iter_mut().zip(opps) {
        if let Some(r) = rel {
            let ctl = Filter::Controller(*r);
            t.filter = if t.filter == Filter::Any {
                ctl
            } else {
                Filter::AllOf(vec![core::mem::replace(&mut t.filter, Filter::Any), ctl])
            };
        }
    }
}

/// Attaches pairwise `Not(WordPlace(base + k))` distinctness filters: one word (CR 115.3, 707.10c).
pub fn apply_distinct(ts: &mut [gx_ir::effect::Target], distinct: &[(u8, u8)], base: u8) {
    for (t, &(lo, hi)) in ts.iter_mut().zip(distinct) {
        for k in lo..hi {
            let prev = core::mem::replace(&mut t.filter, Filter::Any);
            let excl = Filter::Not(Box::new(Filter::WordPlace(base + k)));
            t.filter = super::filter::and(prev, excl);
        }
    }
}

/// Marks each target of `ts` with its place in its "up to" word, as the
/// spread of [`spread_specs`] left it (`None` places stay plain).
pub fn mark(ts: &mut [gx_ir::effect::Target], places: &[Option<u8>]) -> Result<(), String> {
    if ts.len() != places.len() {
        return Err(shape("up to target"));
    }
    for (t, p) in ts.iter_mut().zip(places) {
        if let Some(p) = p {
            if !matches!(
                t.kind,
                TargetKind::Player
                    | TargetKind::Object(_)
                    | TargetKind::Any
                    | TargetKind::Either(..)
            ) {
                return Err(shape("up to target"));
            }
            let b = super::gift::base(t.kind).ok_or_else(|| shape("up to target"))?;
            t.kind = TargetKind::UpTo(b, *p);
        }
    }
    Ok(())
}

struct SpreadAbility {
    ability: Value,
    map: Map,
    places: Vec<Option<u8>>,
    opps: Vec<Option<Relation>>,
    distinct: Vec<(u8, u8)>,
    var: Option<(u8, u8, Var)>,
    totals: Vec<TargetTotal>,
    cut: bool,
}

/// The ability with its "up to", fixed multi-target, and per-opponent words
/// spread one target each, each spread target's place in its word, its
/// opponent seat index, and any earlier slots in the same fixed word it must
/// differ from.
fn spread(a: &Value) -> Option<SpreadAbility> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let k = x.get("kind").and_then(Value::str).map(str::to_owned);
    let k = k.as_deref();
    if !matches!(k, Some("Spell" | "Activated" | "Triggered")) {
        return None;
    }
    let args = field_mut(x, "args")?;
    let ann = args.get("announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    let specs = ann.get("targets")?.arr()?.to_vec();
    let allow = Allow {
        per_player: true,
        fixed: true,
        var: true,
        any_only: k == Some("Triggered"),
        totals: true,
    };
    let mut spread = spread_specs(&specs, allow, MAX_TARGETS)?;
    let Value::Obj(fields) = args else {
        return None;
    };
    for (key, v) in fields.iter_mut() {
        if key == "announcement" {
            if let Some(ts) = field_mut(v, "targets") {
                *ts = Value::Arr(core::mem::take(&mut spread.specs));
            }
        } else {
            rewrite(v, &spread.map);
        }
    }
    Some(SpreadAbility {
        ability: out,
        map: spread.map,
        places: spread.places,
        opps: spread.opps,
        distinct: spread.distinct,
        var: spread.var,
        totals: spread.totals,
        cut: spread.cut,
    })
}

/// One ability with "up to", fixed multi-target, or per-opponent words (see
/// the module): the shared lowering of the spread ability, then each spread
/// target marked with its place, optional opponent-seat controller filter, and
/// pairwise distinctness exclusions.
pub(in crate::lower) fn ability(a: &Value) -> Answer<Ability> {
    if let Some(one) = super::lanes::m1p_implied::one_limit(a) {
        let since = crate::fields::mark();
        let lowered = ability(&one)?;
        if lowered.is_ok() {
            crate::fields::read_rewritten(since, a, &one);
        }
        return Some(lowered);
    }
    let Some(s) = spread(a) else {
        if names_other(a) {
            return Some(Err(OTHER.into()));
        }
        if trigger_x(a) {
            return Some(Err(shape("trigger target count X")));
        }
        return names_per_player(a).map(|why| Err(why.into()));
    };
    let since = crate::fields::mark();
    let lowered = super::ability::ability(&s.ability);
    // #3536: the spread copy lowered, so its renumbered references it read were read.
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, a, &s.ability);
        credit_spec_filters(since, a, &s.ability, &s.map);
    }
    Some(lowered.and_then(|mut ab| {
        let body = body_mut(&mut ab).ok_or_else(|| shape("up to target"))?;
        // Damage to those objects and by them is a row of the shield table twice for each, which a run would
        // overfill as the spell resolves: that word waits for one row about a set (#4344).
        let to = |e: &Effect| matches!(e, Effect::PreventToObject(_));
        if s.cut && !body.effects.iter().any(to) {
            return Err(shape(CUT));
        }
        mark(&mut body.targets, &s.places)?;
        apply_opps(&mut body.targets, &s.opps);
        apply_distinct(&mut body.targets, &s.distinct, 0);
        if !crate::toggle::on("total-dropped") {
            body.totals.extend(s.totals);
        }
        if let Some((start, places, var)) = s.var
            && var != Var::Any
        {
            // CR 601.2c, 107.3a: the number of targets is the announced X
            // ("up to X" has no minimum), read once as the word is announced.
            body.counts.push(TargetCount {
                start,
                places,
                min_x: var == Var::ExactX,
                max_x: true,
            });
        }
        Ok(ab)
    }))
}

/// The refusal of a target spec of `a` with a `PerPlayer` count, where [`ability`] does not
/// lower the shape; `None` with no such spec.
fn names_per_player(a: &Value) -> Option<&'static str> {
    let mut x = a;
    while x.get("kind").and_then(Value::str) == Some("WithPresentation") {
        x = x.get("args")?.get("ability")?;
    }
    let specs = x.get("args")?.get("announcement")?.get("targets")?.arr()?;
    let each = |t: &Value| t.get("count").is_some_and(|c| c.get("PerPlayer").is_some());
    specs.iter().any(each).then_some(PER_PLAYER)
}

/// Whether a target spec of `a` carries a `DifferentFromTarget` constraint
/// (any count): [`ability`] keeps that kind as the refusal.
fn names_other(a: &Value) -> bool {
    let mut x = a;
    while x.get("kind").and_then(Value::str) == Some("WithPresentation") {
        match x.get("args").and_then(|g| g.get("ability")) {
            Some(i) => x = i,
            None => return false,
        }
    }
    let specs = x
        .get("args")
        .and_then(|g| g.get("announcement")?.get("targets")?.arr());
    specs.is_some_and(|ts| {
        ts.iter().any(|t| {
            t.get("constraints")
                .and_then(Value::arr)
                .is_some_and(|cs| cs.iter().any(|c| c.get("DifferentFromTarget").is_some()))
        })
    })
}

pub(in crate::lower) fn body_mut(a: &mut Ability) -> Option<&mut Body> {
    match a {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => Some(b),
        _ => None,
    }
}

/// Whether `v` is the union this lane wrote for a variable-count word: read
/// as one set, never as an arm each (`gx_compile::routine::word`).
pub fn big_word(v: &Value) -> bool {
    v.get(WHOLE).is_some()
}

/// The union this lane wrote for an "up to" word of `n > 1` targets.
pub(in crate::lower) fn set(v: &Value) -> Answer<ObjSet> {
    v.get(MARK)?;
    let arms = v.get("args")?.arr()?;
    let refs = arms.iter().map(|a| {
        let s = a.get("args")?.int()?;
        Some(ObjSet::One(ObjRef::Target(u8::try_from(s).ok()?)))
    });
    Some(
        refs.collect::<Option<Vec<_>>>()
            .map(ObjSet::Union)
            .ok_or_else(|| shape("up to targets")),
    )
}

const OPPONENTS: [Relation; 7] = [
    Relation::OpponentSeat(0),
    Relation::OpponentSeat(1),
    Relation::OpponentSeat(2),
    Relation::OpponentSeat(3),
    Relation::OpponentSeat(4),
    Relation::OpponentSeat(5),
    Relation::OpponentSeat(6),
];

const ALL_SEATS: [Relation; 8] = [
    Relation::You,
    Relation::OpponentSeat(0),
    Relation::OpponentSeat(1),
    Relation::OpponentSeat(2),
    Relation::OpponentSeat(3),
    Relation::OpponentSeat(4),
    Relation::OpponentSeat(5),
    Relation::OpponentSeat(6),
];

/// Whether member `k` of spec `t` is absent, null or empty.
fn plain(t: &Value, k: &str) -> bool {
    t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]))
}

/// The count `n` of a fixed multi-target spec (`Exactly(Constant(n))`,
/// `2 <= n <= MAX_TARGETS`, plain chooser, constraints and distribute, CR 115.1,
/// 115.3, 601.2c) that [`spread_specs`] spreads into `n` required distinct slots.
fn fixed_multi(t: &Value) -> Option<i64> {
    let n = constant(t.get("count")?.get("Exactly")?)?;
    ((2..=MAX_TARGETS as i64).contains(&n) && word_kind(t) && plain_word(t)).then_some(n)
}

/// The seat controller relations of a per-player "up to one target" object spec
/// (`Count::PerPlayer { each: UpTo(1), players }`, CR 115.1c, 101.4) that [`spread_specs`] lowers.
/// With each, whether the target must be chosen (`each: Exactly(1)`): then a player with nothing legal
/// keeps the spell from being cast and the ability off the stack (CR 601.2c, 603.3d).
pub(in crate::lower) fn per_player(t: &Value) -> Option<(&'static [Relation], bool)> {
    let buried = || {
        let zones = t.get("kind")?.get("Object")?.get("zones")?.arr()?;
        Some(matches!(zones, [z] if z.str() == Some("Graveyard")))
    };
    if t.get("count")?.str() == Some("AnyNumber") && apart(t) && buried()? && plain(t, "chooser") {
        // One of each graveyard at most: a card there never changes its owner. A permanent's
        // controller may change, and one of a player's place would be illegal for it (CR 608.2b).
        return plain(t, "distribute").then_some((&ALL_SEATS, false));
    }
    let pp = t.get("count")?.get("PerPlayer")?;
    let each = pp.get("each")?;
    let one = |k: &str| each.get(k).and_then(constant) == Some(1);
    let must = one("Exactly");
    let zones = t
        .get("kind")
        .and_then(|k| k.get("Object")?.get("zones")?.arr());
    let battlefield = matches!(zones, Some([z]) if z.str() == Some("Battlefield"));
    if !(must || one("UpTo")) || !battlefield || !plain_word(t) {
        return None;
    }
    let p = pp.get("players")?;
    match p.get("kind").and_then(Value::str) {
        Some("OpponentsOf" | "OthersThan")
            if p.get("args")
                .and_then(|a| a.get("kind"))
                .and_then(Value::str)
                == Some("AbilityController") =>
        {
            Some((&OPPONENTS, must))
        }
        Some("All") if plain(p, "args") => Some((&ALL_SEATS, must)),
        _ => None,
    }
}

fn word_kind(t: &Value) -> bool {
    t.get("kind").is_some_and(|k| {
        k.get("Object").is_some() || matches!(k.str(), Some("Player" | "DamageRecipient"))
    })
}

/// No chooser, division or constraint but one [`shared`] reads.
fn plain_word(t: &Value) -> bool {
    let free = plain(t, "constraints") || shared(t).is_some();
    plain(t, "chooser") && free && plain(t, "distribute")
}

/// The most targets of a plain range word this lane lowers (module table).
fn range(t: &Value) -> Option<i64> {
    let b = t.get("count")?.get("Between")?;
    let (min, max) = (constant(b.get("minimum")?)?, constant(b.get("maximum")?)?);
    (min == 1 && (2..=MAX_WORD).contains(&max) && word_kind(t) && plain_word(t)).then_some(max)
}

/// The place of target `p` of a range word whose first target is `start`: its place in the
/// word when it may be left unchosen (CR 601.2c), and the earlier targets a required one
/// must differ from (CR 115.3).
fn place(p: i64, start: u8) -> (Option<u8>, (u8, u8)) {
    // Scoped wrong lowerings (CR 601.2c, 115.3).
    if crate::toggle::on("range-exact-at-its-maximum") {
        return (
            None,
            if p > 0 {
                (start, start + p as u8)
            } else {
                (0, 0)
            },
        );
    }
    if crate::toggle::on("range-place-may-repeat") && p > 0 {
        return (Some(0), (0, 0));
    }
    let required = p == 0 && !crate::toggle::on("range-minimum-zero");
    ((!required).then_some(p as u8), (0, 0))
}

/// How a variable-count word's number of targets is fixed (CR 601.2c, 107.3a).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::lower) enum Var {
    /// "X target ...".
    ExactX,
    /// "up to X target ...".
    UpToX,
    /// "any number of target ...".
    Any,
}

/// The variable count of target spec `t` (a plain object word: no chooser,
/// constraint or division) that this lane lowers in a spell.
pub(in crate::lower) fn variable(t: &Value) -> Option<Var> {
    variable_with(t, None)
}

/// The "total mana value or power N or less" constraint of target spec `t`
/// (CR 601.2c): its property and cap, the one constraint it has. N is a
/// number or the cast X of the source; an announced X only off a trigger
/// (`triggered`: its X is not announced, CR 603.3d). Or the constraint that compares each target of
/// the word with each ([`compared`]).
pub(in crate::lower) fn total_of(t: &Value, triggered: bool) -> Option<(TotalProp, TotalCap)> {
    let [c] = t.get("constraints")?.arr()? else {
        return None;
    };
    if let Some(row) = compared(t, c) {
        return Some(row);
    }
    let tp = c.get("TotalProperty")?;
    if tp.get("comparison")?.str()? != "LessOrEqual" {
        return None;
    }
    Some((
        prop_of(tp.get("property")?.str()?)?,
        cap_of(tp.get("amount")?, triggered)?,
    ))
}

/// The constraint `c` of a word of cards or permanents `t` by which its targets have different names
/// (CR 201.2b) or mana values, are controlled by different players or have equal toughness: the property and how it
/// compares. Two targets of different players are the filter of the second ([`shared`]).
fn compared(t: &Value, c: &Value) -> Option<(TotalProp, TotalCap)> {
    let same = |p: &Value| p.str() == Some("Toughness");
    let single_yard = || {
        let z = t.get("kind")?.get("Object")?.get("zones")?.arr()?;
        let fixed = t
            .get("count")
            .and_then(|c| c.get("Exactly").or_else(|| c.get("UpTo")))
            .and_then(constant)
            .is_some();
        (!fixed && matches!(z, [z] if z.str() == Some("Graveyard"))).then_some(())
    };
    match c.str() {
        Some("DifferentNames") => Some((TotalProp::Name, TotalCap::Apart)),
        Some("DifferentControllers") if apart(t) && shared(t).is_none() => {
            Some((TotalProp::Controller, TotalCap::Apart))
        }
        None if c.get("CommonProperty").is_some_and(same) => {
            Some((TotalProp::Toughness, TotalCap::Alike))
        }
        None if c.get("CommonProperty").and_then(Value::str) == Some("Owners")
            && single_yard().is_some() =>
        {
            Some((TotalProp::Controller, TotalCap::Alike))
        }
        None if c.get("DifferentProperty")?.str() == Some("ManaValue") => {
            Some((TotalProp::ManaValue, TotalCap::Apart))
        }
        _ => None,
    }
}

/// The characteristic a total sums (CR 202.3, 208.1); a wrong one is swapped.
fn prop_of(name: &str) -> Option<TotalProp> {
    let swapped = crate::toggle::on("total-prop-swapped"); // wrong, CR 601.2c
    match (name, swapped) {
        ("ManaValue", false) | ("Power", true) => Some(TotalProp::ManaValue),
        ("Power", false) | ("ManaValue", true) => Some(TotalProp::Power),
        _ => None,
    }
}

/// The cap of a total: a number, the cast X of the source, or off a spell or
/// ability the X it announces (CR 107.3a, 107.3m).
fn cap_of(a: &Value, triggered: bool) -> Option<TotalCap> {
    match a.get("kind")?.str()? {
        "Constant" => {
            let n = u16::try_from(a.get("args")?.int()?).ok()?;
            let plus = crate::toggle::on("total-cap-plus-one"); // wrong, CR 601.2c
            Some(TotalCap::Fixed(n + u16::from(plus)))
        }
        x @ ("CastX" | "AnnouncedX") if x == "CastX" || !triggered => {
            let src = x == "AnnouncedX" || a.get("args")?.get("kind")?.str()? == "Source";
            let zero = crate::toggle::on("total-cap-x-zero"); // wrong, CR 107.3m
            src.then_some(if zero {
                TotalCap::Fixed(0)
            } else {
                TotalCap::X
            })
        }
        // CR 603.12, 706.4: a reflexive trigger's carried amount (die roll) rides in `event_n`.
        "Performed" if triggered && a.get("effect").and_then(Value::int) == Some(255) => {
            Some(TotalCap::X)
        }
        _ => None,
    }
}

/// What the targets of one word have in common, by its one constraint (CR 601.2c). Each later
/// target compares with the first ([`share`]), which says it for all of an owner, and for two
/// targets of anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::lower) enum Shared {
    /// "From a single graveyard" (CR 400.3): their owner.
    Owner,
    /// "Two target ... controlled by different players".
    Apart,
    /// "Any other target": a target of its own beside an earlier one (CR 115.3).
    Another,
    /// "Two target ... that share" a property of this name, or that share none (`false`).
    Property(&'static str, bool),
}

/// The [`Shared`] of target spec `t`; `None` for no constraint or any other.
pub(in crate::lower) fn shared(t: &Value) -> Option<Shared> {
    let Some([one]) = t.get("constraints").and_then(Value::arr) else {
        return None;
    };
    let zones = (t.get("kind").and_then(|k| k.get("Object"))).and_then(|o| o.get("zones"));
    if one.str().is_some() {
        let n = |k| t.get("count")?.get(k)?.get("args")?.int();
        let two = n("Exactly").or_else(|| n("UpTo")) == Some(2);
        return (two && apart(t)).then_some(Shared::Apart);
    }
    let (name, some) = match one.get("CommonProperty") {
        Some(p) => (p.str()?, true),
        None => (one.get("NoCommonProperty")?.str()?, false),
    };
    let two = || {
        let n = t.get("count")?.get("Exactly")?;
        (n.get("kind")?.str()? == "Constant").then(|| n.get("args")?.int())?
    };
    match (name, some, zones.and_then(Value::arr)?) {
        ("Owners", true, [z]) if z.str() == Some("Graveyard") => Some(Shared::Owner),
        ("Controllers", true, [z]) if z.str() == Some("Battlefield") && two() == Some(2) => {
            Some(Shared::Owner)
        }
        ("CardTypes", true, _) if two() == Some(2) => Some(Shared::Property("CardTypes", true)),
        ("CreatureTypes", _, _) if two() == Some(2) => {
            Some(Shared::Property("CreatureTypes", some))
        }
        _ => None,
    }
}

/// Whether the targets of spec `t` have different controllers, or lie in different players'
/// graveyards (CR 108.4a), by its one constraint.
pub(in crate::lower) fn apart(t: &Value) -> bool {
    let of = || {
        let [one] = t.get("constraints")?.arr()? else {
            return None;
        };
        let [zone] = t.get("kind")?.get("Object")?.get("zones")?.arr()? else {
            return None;
        };
        Some((one.str()?, zone.str()?))
    };
    matches!(
        of(),
        Some(("DifferentControllers", "Battlefield") | ("DifferentOwners", "Graveyard"))
    )
}

/// The qualities of "for each [quality], up to one target ... of that quality" over colours: one
/// optional target for each, no object twice (CR 115.3, 601.2c), by the one constraint of spec `t`.
pub(in crate::lower) fn one_each(t: &Value) -> Option<&[Value]> {
    let [one] = t.get("constraints")?.arr()? else {
        return None;
    };
    let of = one.get("OneForEach")?.arr()?;
    let plain = |k: &str| t.get(k).is_none_or(Value::is_null);
    let colour = |v: &Value| v.get("kind").and_then(Value::str) == Some("Color");
    let n = crate::lower::constant(t.get("count")?.get("UpTo")?)?;
    (t.get("kind")?.get("Object").is_some()
        && plain("chooser")
        && plain("distribute")
        && of.iter().all(colour)
        && usize::try_from(n) == Ok(of.len()))
    .then_some(of)
}

/// Makes `t`, a copy of the spec at slot `slot` with the qualities `of` ([`one_each`]), its place `p`: a
/// target of quality `p` other than those before it.
pub(in crate::lower) fn nth_quality(t: &mut Value, slot: usize, (of, p): (&[Value], usize)) {
    let quality = of.get(p).cloned();
    if !crate::toggle::on("one-for-each-any-quality") {
        also(t, quality);
    }
    also(
        t,
        (0..p).map(|j| node("Not", node("SameObject", target(slot, j)))),
    );
}

/// Adds the filters `more` to the filter of target spec `t`.
fn also(t: &mut Value, more: impl IntoIterator<Item = Value>) {
    if let Value::Obj(fields) = t
        && let Some((_, v)) = fields.iter_mut().find(|(k, _)| k == "filter")
    {
        let own = core::mem::replace(v, Value::Null);
        *v = node(
            "AllOf",
            Value::Arr(core::iter::once(own).chain(more).collect()),
        );
    }
}

fn obj(kv: Vec<(&str, Value)>) -> Value {
    Value::Obj(kv.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

/// A `{"kind": k, "args": a}` node.
pub(in crate::lower) fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

/// Target `index` of the word at slot `slot`.
fn target(slot: usize, index: usize) -> Value {
    let place = vec![
        ("slot", Value::Int(slot as i64)),
        ("index", Value::Int(index as i64)),
    ];
    node("Target", obj(place))
}

/// Adds to target spec `t`, a later target of the word at slot `slot`, what it has in common
/// with the first target of the word: its controller (a card in a graveyard: its owner, CR
/// 108.4a) or the property, as the filter `Alike` ([`super::shares::ALIKE`]).
pub(in crate::lower) fn share(t: &mut Value, slot: usize, how: Shared) {
    let first = target(slot, 0);
    let same = match how {
        Shared::Owner => node("ControlledBy", node("One", node("ControllerOf", first))),
        Shared::Apart => {
            let same = node("ControlledBy", node("One", node("ControllerOf", first)));
            node("Not", same)
        }
        Shared::Another => node("Not", node("SameObject", first)),
        Shared::Property(p, some) => {
            let args = vec![
                ("property", Value::Str(p.into())),
                ("with", first),
                ("some", Value::Bool(some)),
            ];
            node(super::shares::ALIKE, obj(args))
        }
    };
    also(t, [same]);
}

/// [`variable`], and with `Some(triggered)` an "any number of target" object
/// word that carries one [`total_of`] constraint.
pub(in crate::lower) fn variable_with(t: &Value, totals: Option<bool>) -> Option<Var> {
    let c = t.get("count")?;
    let x = |v: &Value| v.get("kind").and_then(Value::str) == Some("AnnouncedX");
    let var = if c.str() == Some("AnyNumber") {
        Var::Any
    } else if c.get("Exactly").is_some_and(x) {
        Var::ExactX
    } else if c.get("UpTo").is_some_and(x) {
        Var::UpToX
    } else {
        return None;
    };
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let object = t.get("kind")?.get("Object").is_some();
    let kind_ok = object
        || t.get("kind")?.str() == Some("DamageRecipient")
        || (var == Var::Any && t.get("kind")?.str() == Some("Player"));
    let totaled = object && totals.is_some_and(|tr| total_of(t, tr).is_some());
    (kind_ok && plain("chooser") && (plain("constraints") || totaled) && plain("distribute"))
        .then_some(var)
}
