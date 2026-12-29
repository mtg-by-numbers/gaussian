//! `gx-front::lower::lanes::m1_t4`: "up to N target ..." (CR 115.1, 601.2c).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a `TargetSpec` with `count: UpTo(Constant n)`, `1 <= n <= 8`, no chooser, constraints or division, in a spell, activated or triggered ability with no modes | `n` targets, each `TargetKind::UpTo(base, k)` at its place `k` in the word; a word of `n >= 5` is read as one set ([`big_word`]) | 115.1, 601.2c |
//! | a plain `TargetSpec` with `count: Exactly(Constant n)`, `2 <= n <= 8`, no chooser, constraints or division, in a spell, activated, triggered, or modal ability | `n` required targets, each later target `start + p` filtered with `Not(SameObject(Target(k)))` for `start <= k < start + p` | 115.1, 115.3, 601.2c |
//! | a plain word with `count: Between { 1, m }` | [`super::m1_t4_range`] | 601.2c |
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

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::shape;
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Effect, TargetCount, TargetKind, TargetTotal};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};

/// The refusal of an "other" target this lane does not lower (module table).
const OTHER: &str = "SelectionConstraint::DifferentFromTarget";
/// The refusal of a per-player target count this lane does not lower.
const PER_PLAYER: &str = "Count::PerPlayer";

/// The refusal of a required target for each player (CR 601.2c, 603.3d): where one of them has nothing
/// legal, the published notes disagree whether nothing is chosen at all or that player is passed over.
const EACH_REQUIRED: &str = "shape:a target for each player where one has none";

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(crate::lower::xrun::hook),
    set: Some(crate::lower::xrun::set),
    ..Hooks::NONE
};

/// The most targets of one word whose arms are read one each (the engine reads
/// up to four earlier targets back, `gx_prog::filter::MAX_TARGET_REFS`); a
/// longer "up to" word is read as one set.
pub(super) const MAX_WORD: i64 = 4;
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
        && (plain("constraints") || other(t).is_some() || totaled || matches!(shared(t), Some(Shared::Owner | Shared::Apart)))
        && plain("distribute"))
    .then_some((n, totaled))
}

/// The count `n` of an "up to `n` target" spec without a total cap.
fn up_to(t: &Value) -> Option<i64> {
    up_to_with(t, None).map(|(n, _)| n)
}

use super::m1_t4_range::{fixed_multi, per_player, place, range};
pub(in crate::lower) use crate::lower::total_word::{
    Shared, Var, apart, nth_quality, one_each, share, shared, total_of, variable, variable_with,
};

/// The target specs of `a` when it is a spell or ability with no modes.
pub(super) fn spell_specs(a: &Value) -> Option<(&str, &[Value])> {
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
    super::m1_t4_read::monstrous_x(a).is_none()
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
    let one = super::super::ability::count_one(t.get("count")?) == Ok(1);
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
        .is_some_and(|c| super::super::ability::count_one(c) == Ok(1));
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

/// A `{"kind": k, "args": a}` node.
pub(in crate::lower) fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("kind".into(), Value::Str(k.into())),
        ("args".into(), a),
    ])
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
    pub(super) fn first_of(n: i64, others: usize) -> Self {
        let after = (0..others as i64).map(|i| n + i);
        Self {
            start: core::iter::once(0).chain(after).collect(),
            count: core::iter::once(n).chain((0..others).map(|_| 1)).collect(),
            whole: vec![n > MAX_WORD],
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
            node("AllOf", Value::Arr((start..start + n).map(not_same).collect()))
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
fn not_in_set_targets(v: &Value) -> Option<i64> {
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
    PerPlayer(&'static [Relation]),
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
        SpecKind::UpTo { n, .. } | SpecKind::Fixed(n) | SpecKind::Range(n) | SpecKind::OneEach(n) => n,
        SpecKind::PerPlayer(rs) => rs.len() as i64,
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
    if allow_per_player && let Some(rs) = per_player(t) {
        return Some(SpecKind::PerPlayer(rs));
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
        SpecKind::PerPlayer(_) if apart(t) => None,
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
        if clear_other || matches!(kind, SpecKind::Var { .. } | SpecKind::UpTo { total: true, .. })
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
            SpecKind::PerPlayer(rs) => {
                let apart = !(apart(t) && crate::toggle::on("targets-apart-dropped"));
                (Some(0), apart.then_some(rs[p as usize]), (0, 0))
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
    if specs.iter().any(|t| t.get("distribute").is_some_and(|d| !d.is_null())) {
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
            t.filter = super::super::filter::and(prev, excl);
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
                TargetKind::Player | TargetKind::Object(_) | TargetKind::Any | TargetKind::Either(..)
            ) {
                return Err(shape("up to target"));
            }
            let b = super::super::gift::base(t.kind).ok_or_else(|| shape("up to target"))?;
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
    if let Some(one) = super::m1p_implied::one_limit(a) {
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
    let lowered = super::super::ability::ability(&s.ability);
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
    let mut each = specs.iter().filter_map(|t| t.get("count")?.get("PerPlayer"));
    let first = each.next()?;
    let required = core::iter::once(first)
        .chain(each)
        .any(|p| p.get("each").is_some_and(|e| e.get("Exactly").is_some()));
    Some(if required { EACH_REQUIRED } else { PER_PLAYER })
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
