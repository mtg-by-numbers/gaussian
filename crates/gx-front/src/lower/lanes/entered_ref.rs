//! `gx-front::lower::lanes::entered_ref`: the objects a move put onto the
//! battlefield, named by a continuous effect that follows it ("they're black
//! Zombies in addition to their other colors and types").
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `Transition { phase: After, result: r }` over a `Move` of a zone set onto the battlefield, the affected set of a `CreateContinuousEffect` | `ObjSet::Created(i)`, `i` the mover's effect index: the objects it put onto the battlefield | 608.2c, 611.2c, 400.7 |
//! | the same `Transition`, the `Move` returning the cards an earlier exile left in exile (`InZone { zone: Exile, objects: Transition { phase: After, result: r } }`; "exile it, then return that card ... it gains first strike") | `ObjSet::Created(i)`, the exile read as `MovedWhere(j, Zone(Exile))` | 400.7, 406.1, 608.2c |
//! | `Transition { phase: After, result: r }` (or `One(Result { phase: After, result: r, index: 0 })`, also inside a creature-type guard on `EventSubject` when adding creature subtypes) over a `Move` of one object, or of the targets, onto the battlefield, the affected set of an indefinite type- or colour-changing `CreateContinuousEffect` | `ObjSet::Entering(i)` | 611.2e, 614.12 |
//!
//! `m1_thisway` asks [`run`] while it resolves a node and [`moved`] when it
//! reads one back; any other read of such a move keeps its refusal. The
//! `ability` hook rewrites a one-object `Move` onto the battlefield followed
//! by an indefinite type- or colour-changing effect over
//! `One(Result { phase: After, index: 0 })` before `m1_z13` runs.
//!
//! An effect with no end that changes the types or colours of what a move put
//! there ("they are artifacts ...", "it's a Zombie ...") is on the object(s)
//! as they enter ([`says_is`], CR 611.2e): `ObjSet::Entering(i)`. The release
//! has no verb, but what a text says a permanent "becomes" sets its power and
//! toughness too; for a group that shape refuses `shape:group enters with other types`,
//! and for one object it stays after the entry. A keyword or an ability alone
//! is gained once the object is there. `tests/arrival_changes_target.rs` lists
//! every card of the release this reads so.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1_thisway::{EFFECT, Swap, body_map_with, index, lowered_copy, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, results, shape};
use gx_ir::ability::Ability;
use gx_ir::filter::{Filter, ObjSet};

/// This lane's hooks: rewrites one-object entering-change pairs over `Result`.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

/// The member of a resolved `Transition` whose mover put its objects onto the
/// battlefield: the set is the objects that arrived, read as `ObjSet::Created`.
pub(in crate::lower) const ENTERED: &str = "entered";

/// The member beside [`ENTERED`] when the effect is on the objects as they
/// enter: the set is read as `ObjSet::Entering` (CR 611.2e).
const ENTERS: &str = "enters";

/// The member `look_read::taken_mark` puts on a bare `Transition` it resolved:
/// the cards a look took (CR 608.2c, 701.20a).
pub(in crate::lower) const TAKEN: &str = "taken";

/// The set a resolved `Transition` names: the arrivals when [`run`] marked it,
/// the cards a look took when `look_read::taken_mark` did.
pub(super) fn moved(v: &Value) -> Result<ObjSet, Refusal> {
    let i = index(v)?;
    Ok(if v.get(ENTERS).is_some() {
        ObjSet::Entering(i)
    } else if v.get(ENTERED).is_some() {
        ObjSet::Created(i)
    } else if v.get(TAKEN).is_some() {
        ObjSet::MovedWhere(i, Box::new(Filter::Any))
    } else {
        match crate::lower::arrived::arrived(v, Filter::Any) {
            Filter::Any => ObjSet::Moved(i),
            f => ObjSet::MovedWhere(i, Box::new(f)),
        }
    })
}

/// `n` when it is `Transition { phase: After, result: r }` read by a
/// `CreateContinuousEffect` and `r` names an earlier `Move` of a zone set (or
/// one object or the targets, whose effect says what they are) onto the battlefield that lowers
/// to one effect: the node marked with that effect's index and [`ENTERED`]
/// (CR 608.2c, 611.2c, 611.2e, 400.7). Any other read of such a move keeps its
/// refusal.
pub(super) fn run(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    // The arrivals still on the battlefield: the same objects, read where they
    // are (CR 400.7).
    if kind(n) == Some("InZone") && args(n).get("zone").and_then(Value::str) == Some("Battlefield") {
        let t = args(n).get("objects").unwrap_or(&Value::Null);
        return Ok(transition(ins, j, t)?
            .map(|m| with(n, "args", with(args(n), "objects", m))));
    }
    transition(ins, j, n)
}

/// Whether `v` is `InZone { zone: Battlefield, objects }` over a `Transition`
/// [`run`] marked.
pub(super) fn marked_in_zone(v: &Value) -> bool {
    let a = args(v);
    a.get("zone").and_then(Value::str) == Some("Battlefield")
        && a.get("objects").is_some_and(|t| t.get(ENTERED).is_some() && t.get(EFFECT).is_some())
}

fn is_manifest_op(op: &Value) -> bool {
    kind(op) == Some("Manifest")
        || (kind(op) == Some("Keyword")
            && args(op)
                .get("action")
                .is_some_and(|a| a.get("ManifestDread").is_some()))
}

fn has_created_of_manifest(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            if let Some(ins) = m.iter().find(|(k, _)| k == "instructions").and_then(|(_, x)| x.arr()) {
                for (i, inst) in ins.iter().enumerate() {
                    if kind(inst) == Some("Effect")
                        && args(inst).get("operation").is_some_and(is_manifest_op)
                        && let Some(r) = args(inst).get("result").and_then(Value::int)
                        && ins
                            .get(i + 1..)
                            .is_some_and(|rest| rest.iter().any(|later| mentions_created(later, r)))
                    {
                        return true;
                    }
                }
            }
            m.iter().any(|(_, x)| has_created_of_manifest(x))
        }
        Value::Arr(xs) => xs.iter().any(has_created_of_manifest),
        _ => false,
    }
}

fn mentions_created(v: &Value, r: i64) -> bool {
    if kind(v) == Some("Created") && args(v).int() == Some(r) {
        return true;
    }
    match v {
        Value::Obj(m) => m.iter().any(|(_, x)| mentions_created(x, r)),
        Value::Arr(xs) => xs.iter().any(|x| mentions_created(x, r)),
        _ => false,
    }
}

fn transition(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let op_j = args(&ins[j]).get("operation").unwrap_or(&Value::Null);
    if kind(n) != Some("Transition")
        || n.get(EFFECT).is_some()
        || !matches!(
            kind(op_j),
            Some("CreateContinuousEffect" | "NoteObjects" | "PutCounters")
        )
        || args(n).get("phase").and_then(Value::str) != Some("After")
    {
        return Ok(None);
    }
    let Some(r) = args(n).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some(i) = ins[..j].iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    }) else {
        return Ok(None);
    };
    let op = args(&ins[i]).get("operation").unwrap_or(&Value::Null);
    let o = args(op);
    // Manifest / manifest dread puts one or more cards onto the battlefield face down
    // (CR 701.40a, 701.62a, 608.2c): a later instruction reads those creatures as `Created(i)`.
    if is_manifest_op(op) {
        let idx = i64::try_from(results::start(&ins[..i])?).map_err(|_| shape("this way source"))?;
        return Ok(Some(with(&with(n, EFFECT, Value::Int(idx)), ENTERED, Value::Bool(true))));
    }
    if kind(op_j) == Some("PutCounters") {
        return Ok(None);
    }
    // A look chain whose take enters with counters is one effect that
    // answers for its `Move`'s result (CR 122.6, 701.20a).
    if kind(op) == Some("GxLookArrange") && o.get("counter").is_some() {
        let idx = i64::try_from(results::start(&ins[..i])?).map_err(|_| shape("this way source"))?;
        return Ok(Some(with(&with(n, EFFECT, Value::Int(idx)), ENTERED, Value::Bool(true))));
    }
    let objects = o.get("objects").unwrap_or(&Value::Null);
    let named = named(objects);
    if kind(op) != Some("Move")
        || (!zone_set(objects) && !(named && i + 1 == j))
        || o.get("destination").and_then(|d| d.get("Battlefield")).is_none()
    {
        return Ok(None);
    }
    let enters = kind(op_j) == Some("CreateContinuousEffect") && says_is(args(op_j), named)?;
    if named && !enters {
        return Ok(None);
    }
    let before = results::start(&ins[..i])?;
    let Some(upto) = prefix_upto(ins, i, op, o, objects)? else {
        return Ok(None);
    };
    if results::start(&upto)? != before + 1 {
        return Ok(None);
    }
    let idx = i64::try_from(before).map_err(|_| shape("this way source"))?;
    let made = with(&with(n, EFFECT, Value::Int(idx)), ENTERED, Value::Bool(true));
    Ok(Some(if enters { with(&made, ENTERS, Value::Bool(true)) } else { made }))
}

/// Whether a `Move`'s objects are one object, or the ability's targets, each in a place of its own
/// once their word is spread ("return each of them ... They're artifacts").
fn named(objects: &Value) -> bool {
    let one = |x: &Value| matches!(kind(x), Some("One" | "Targets"));
    let all = || args(objects).arr().is_some_and(|xs| xs.iter().all(one));
    one(objects) || kind(objects) == Some("Union") && all()
}

/// The prefix `ins[..=i]` with any earlier-mill or exile read on `objects` marked.
fn prefix_upto(
    ins: &[Value],
    i: usize,
    op: &Value,
    o: &Value,
    objects: &Value,
) -> Swap<Vec<Value>> {
    // A return of an earlier exile's cards reads that exile: the prefix is
    // counted with the read marked, as the body lowers it (CR 400.7, 406.1).
    let mut upto = ins[..=i].to_vec();
    if let Some(marked) = crate::lower::results::prefix(ins, i)? {
        upto = marked;
    } else if kind(objects) == Some("InZone") {
        let Some(read) = crate::lower::exile_read::exiled_in_zone(&ins[..i], i, objects)?
        else {
            return Ok(None);
        };
        let op = with(op, "args", with(o, "objects", read));
        upto[i] = with(&ins[i], "args", with(args(&ins[i]), "operation", op));
    }
    Ok(Some(upto))
}

/// Whether the effect `a` says what the object(s) are, so that they enter so (CR 611.2e): it has
/// no end and changes their types or colours. When `single` is false, refuses one that sets size or
/// has an end (`shape:group enters with other types`); when `single` is true, those stay after the
/// entry (`Ok(false)`).
fn says_is(a: &Value, single: bool) -> Result<bool, Refusal> {
    let changes = || a.get("changes").and_then(Value::arr).unwrap_or(&[]).iter().map(kind);
    let is = |k| {
        let types = matches!(
            k,
            Some("SetCardTypes" | "ReplaceCardTypes" | "AddCardType" | "RemoveCardType")
        );
        types || matches!(k, Some("Subtypes" | "Colors"))
    };
    if !changes().any(is) {
        return Ok(false);
    }
    if changes().any(|k| k == Some("SetBasePowerToughness")) || a.get("duration").and_then(Value::str) != Some("Indefinite") {
        return if single { Ok(false) } else { Err(shape("group enters with other types")) };
    }
    Ok(true)
}

/// Rewrites an ability whose body (or nested `If`/`Optional` arm) has a one-object `Move` onto the
/// battlefield followed by an indefinite type- or colour-changing effect over
/// `One(Result { phase: After, index: 0 })` (CR 611.2e, 614.12).
fn ability(a: &Value) -> Answer<Ability> {
    if has_created_of_manifest(a) {
        return Some(Err(shape("created of manifest")));
    }
    if !has_one_pair(a) {
        return None;
    }
    match body_map_with(a, &|ins, lead| rewrite_list(ins, lead)) {
        Ok(Some(copy)) => Some(lowered_copy(a, &copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// Fast check: whether `v` contains any `CreateContinuousEffect` over `One(Result { After, 0 })`.
fn has_one_pair(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("CreateContinuousEffect")
                && args(v).get("affected").is_some_and(|x| reads_after(x, None)))
                || m.iter().any(|(_, x)| has_one_pair(x))
        }
        Value::Arr(xs) => xs.iter().any(has_one_pair),
        _ => false,
    }
}

/// Rewrites any `(Move(One -> Battlefield), entering CCE)` pair in `ins` and in nested `If` arms.
fn rewrite_list(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut changed = false;
    for j in 0..ins.len() {
        if j > 0
            && let Some(new) = one_after(ins, j, lead)?
        {
            out[j] = new;
            changed = true;
            continue;
        }
        if kind(&ins[j]) == Some("If")
            && let Some(new) = rewrite_if(&ins[j])?
        {
            out[j] = new;
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// Rewrites the `then` and `otherwise` arms of an `If` instruction (each arm starts at effect 0).
fn rewrite_if(inst: &Value) -> Swap<Value> {
    let mut a = args(inst).clone();
    let mut changed = false;
    for arm in ["then", "otherwise"] {
        let body = a.get(arm).unwrap_or(&Value::Null);
        let Some(nested) = body.get("instructions").and_then(Value::arr) else {
            continue;
        };
        if let Some(new) = rewrite_list(nested, 0)? {
            a = with(&a, arm, with(body, "instructions", Value::Arr(new)));
            changed = true;
        }
    }
    Ok(changed.then(|| with(inst, "args", a)))
}

/// When `ins[j - 1]` is a plain one-object `Move` onto the battlefield and `ins[j]` is an entering
/// continuous effect over its `One(Result { After, r, 0 })`, returns `ins[j]` rewritten as a bare
/// `CreateContinuousEffect` over a marked `Transition` (`ObjSet::Entering`).
fn one_after(ins: &[Value], j: usize, lead: usize) -> Swap<Value> {
    let prev = &ins[j - 1];
    if kind(prev) != Some("Effect") {
        return Ok(None);
    }
    let Some(r) = args(prev).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let move_op = args(prev).get("operation").unwrap_or(&Value::Null);
    let ma = args(move_op);
    let Some(b) = ma.get("destination").and_then(|d| d.get("Battlefield")) else {
        return Ok(None);
    };
    let states = b.get("arrival").and_then(|x| x.get("states")).and_then(Value::arr);
    if kind(move_op) != Some("Move")
        || kind(ma.get("objects").unwrap_or(&Value::Null)) != Some("One")
        || !states.is_some_and(<[Value]>::is_empty)
    {
        return Ok(None);
    }
    let Some((cce, if_creature)) = entering_cce(&ins[j], r) else {
        return Ok(None);
    };
    let Some(before) = results::index(&ins[..j - 1], &ins[..j])? else {
        return Ok(None);
    };
    let idx = before + i64::try_from(lead).map_err(|_| shape("this way source"))?;
    let t = Value::Obj(vec![
        ("kind".into(), Value::Str("Transition".into())),
        ("args".into(), Value::Obj(vec![("phase".into(), Value::Str("After".into())), ("result".into(), Value::Int(r))])),
        (EFFECT.into(), Value::Int(idx)),
        (ENTERED.into(), Value::Bool(true)),
        (ENTERS.into(), Value::Bool(true)),
    ]);
    let cce_new = with(cce, "affected", Value::Obj(vec![("Objects".into(), t)]));
    let op = Value::Obj(vec![
        ("kind".into(), Value::Str("CreateContinuousEffect".into())),
        ("args".into(), cce_new),
    ]);
    let eff = Value::Obj(vec![
        ("kind".into(), Value::Str("Effect".into())),
        ("args".into(), Value::Obj(vec![("operation".into(), op), ("result".into(), Value::Int(4294967295))])),
    ]);
    if !if_creature {
        return Ok(Some(eff));
    }
    // CR 608.2c, 611.2e, 205.3d: ask "if it's a creature" of the returned permanent as it enters,
    // not of the dead object that triggered the ability.
    let res_after = Value::Obj(vec![
        ("kind".into(), Value::Str("Result".into())),
        (
            "args".into(),
            Value::Obj(vec![
                ("phase".into(), Value::Str("After".into())),
                ("result".into(), Value::Int(r)),
                ("index".into(), Value::Int(0)),
            ]),
        ),
    ]);
    let ia = args(&ins[j]);
    let cond = ia.get("condition").unwrap_or(&Value::Null);
    let cond_new = with(cond, "args", with(args(cond), "object", res_after));
    let then = ia.get("then").unwrap_or(&Value::Null);
    let then_new = with(then, "instructions", Value::Arr(vec![eff]));
    let ia_new = with(&with(ia, "condition", cond_new), "then", then_new);
    Ok(Some(with(&ins[j], "args", ia_new)))
}

/// The `CreateContinuousEffect` arguments of `inst` when it applies to `One(Result { After, r, 0 })`
/// as the object enters (CR 611.2e, 205.3d), and whether it is guarded by "if it's a creature".
fn entering_cce(inst: &Value, r: i64) -> Option<(&Value, bool)> {
    if kind(inst) == Some("Effect") {
        let op = args(inst).get("operation")?;
        let a = args(op);
        return (kind(op) == Some("CreateContinuousEffect")
            && reads_after(a.get("affected")?, Some(r))
            && says_is(a, true).ok() == Some(true))
        .then_some((a, false));
    }
    if kind(inst) != Some("If") {
        return None;
    }
    let ia = args(inst);
    let cond = ia.get("condition")?;
    let ca = args(cond);
    let empty_else = ia.get("otherwise").and_then(|o| o.get("instructions")).and_then(Value::arr);
    let [only] = ia.get("then").and_then(|t| t.get("instructions")).and_then(Value::arr)? else {
        return None;
    };
    let op = args(only).get("operation")?;
    let a = args(op);
    let subj = ca.get("object")?;
    let ok = kind(cond) == Some("ObjectMatches")
        && (kind(subj) == Some("EventSubject") || is_result_after(subj, Some(r)))
        && kind(ca.get("filter")?) == Some("CardType")
        && args(ca.get("filter")?).str() == Some("Creature")
        && empty_else.is_some_and(<[Value]>::is_empty)
        && kind(only) == Some("Effect")
        && kind(op) == Some("CreateContinuousEffect")
        && reads_after(a.get("affected")?, Some(r))
        && a.get("duration").and_then(Value::str) == Some("Indefinite")
        && only_add_subtypes(a);
    ok.then_some((a, true))
}

/// Whether `res` is `Result { phase: After, result, index: 0 }`.
fn is_result_after(res: &Value, want: Option<i64>) -> bool {
    let ra = args(res);
    kind(res) == Some("Result")
        && ra.get("phase").and_then(Value::str) == Some("After")
        && ra.get("index").and_then(Value::int) == Some(0)
        && want.is_none_or(|r| ra.get("result").and_then(Value::int) == Some(r))
}

/// Whether `affected` is `Objects(One(Result { phase: After, result, index: 0 }))`.
fn reads_after(affected: &Value, want: Option<i64>) -> bool {
    let Some(one) = affected.get("Objects") else {
        return false;
    };
    kind(one) == Some("One") && is_result_after(args(one), want)
}

/// Whether `a.changes` is non-empty and every change adds subtypes (`Subtypes { Add }`).
fn only_add_subtypes(a: &Value) -> bool {
    let Some(cs) = a.get("changes").and_then(Value::arr) else {
        return false;
    };
    !cs.is_empty() && cs.iter().all(|c| kind(c) == Some("Subtypes") && args(c).get("Add").is_some())
}

/// Whether a `Move`'s objects are a zone set, or the cards an earlier exile
/// left in exile ("exile target creature you control, then return that card to
/// the battlefield": the return reads the exile's result; CR 400.7, 406.1).
/// The exile itself is checked when the move's own read resolves.
fn zone_set(objects: &Value) -> bool {
    let a = args(objects);
    kind(objects) == Some("Zone")
        // The cards of an earlier mill that pass a test ("each creature card milled this way").
        || crate::lower::results::matching(objects)
        || (kind(objects) == Some("InZone")
            && a.get("zone").and_then(Value::str) == Some("Exile")
            && a.get("objects").is_some_and(|t| {
                kind(t) == Some("Transition")
                    && args(t).get("phase").and_then(Value::str) == Some("After")
            }))
}
