//! `gx-front::lower::lanes::entered_ref`: the objects a move put onto the
//! battlefield, named by a continuous effect that follows it ("they're black
//! Zombies in addition to their other colors and types").
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `Transition { phase: After, result: r }` over a `Move` of a zone set onto the battlefield, the affected set of a `CreateContinuousEffect` | `ObjSet::Created(i)`, `i` the mover's effect index: the objects it put onto the battlefield | 608.2c, 611.2c, 400.7 |
//! | the same `Transition`, the `Move` returning the cards an earlier exile left in exile (`InZone { zone: Exile, objects: Transition { phase: After, result: r } }`; "exile it, then return that card ... it gains first strike") | `ObjSet::Created(i)`, the exile read as `MovedWhere(j, Zone(Exile))` | 400.7, 406.1, 608.2c |
//!
//! `m1_thisway` asks [`run`] while it resolves a node and [`moved`] when it
//! reads one back; any other read of such a move keeps its refusal.
//!
//! An effect with no end that changes the types or colours of what a zone set's
//! move put there ("they are artifacts ...") is on the group as it enters
//! ([`says_is`], CR 611.2e): `ObjSet::Entering(i)`. The release has no verb, but
//! what a text says a permanent "becomes" sets its power and toughness too; that
//! shape refuses `shape:group enters with other types`. A keyword or an ability alone is
//! gained once the group is there. `tests/arrival_changes_target.rs` lists
//! every card of the release this reads so.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_thisway::{EFFECT, Swap, index, with};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{args, kind, shape, Refusal};
use gx_ir::filter::{Filter, ObjSet};

/// The parser kinds this lane lowers: none, it only marks nodes for `m1_thisway`.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none.
pub const HOOKS: Hooks = Hooks::NONE;

/// The member of a resolved `Transition` whose mover put its objects onto the
/// battlefield: the set is the objects that arrived, read as `ObjSet::Created`.
const ENTERED: &str = "entered";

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
/// `CreateContinuousEffect` and `r` names an earlier `Move` of a zone set onto
/// the battlefield that lowers to one effect: the node marked with that
/// effect's index and [`ENTERED`] (CR 608.2c, 611.2c, 400.7). Any other read of
/// such a move keeps its refusal.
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

fn transition(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let op_j = args(&ins[j]).get("operation").unwrap_or(&Value::Null);
    if kind(n) != Some("Transition")
        || n.get(EFFECT).is_some()
        || kind(op_j) != Some("CreateContinuousEffect")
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
    // A look chain whose take enters with counters is one effect that
    // answers for its `Move`'s result (CR 122.6, 701.20a).
    if kind(op) == Some("GxLookArrange") && o.get("counter").is_some() {
        let idx = i64::try_from(instructions(&ins[..i])?.len()).map_err(|_| shape("this way source"))?;
        return Ok(Some(with(&with(n, EFFECT, Value::Int(idx)), ENTERED, Value::Bool(true))));
    }
    if kind(op) != Some("Move")
        || !zone_set(o.get("objects").unwrap_or(&Value::Null))
        || o.get("destination").and_then(|d| d.get("Battlefield")).is_none()
    {
        return Ok(None);
    }
    let before = instructions(&ins[..i])?.len();
    // A return of an earlier exile's cards reads that exile: the prefix is
    // counted with the read marked, as the body lowers it (CR 400.7, 406.1).
    let mut upto = ins[..=i].to_vec();
    let objects = o.get("objects").unwrap_or(&Value::Null);
    if let Some(marked) = super::m1_earlier::prefix(ins, i)? {
        upto = marked;
    } else if kind(objects) == Some("InZone") {
        let Some(read) = crate::lower::exile_read::exiled_in_zone(&ins[..i], i, objects, None)?
        else {
            return Ok(None);
        };
        let op = with(op, "args", with(o, "objects", read));
        upto[i] = with(&ins[i], "args", with(args(&ins[i]), "operation", op));
    }
    if instructions(&upto)?.len() != before + 1 {
        return Ok(None);
    }
    let idx = i64::try_from(before).map_err(|_| shape("this way source"))?;
    let made = with(&with(n, EFFECT, Value::Int(idx)), ENTERED, Value::Bool(true));
    Ok(Some(if says_is(args(op_j))? {
        with(&made, ENTERS, Value::Bool(true))
    } else {
        made
    }))
}

/// Whether the effect `a` says what the objects are, so that they enter so (CR 611.2e): it has no end
/// and changes their types or colours. Refuses one that sets their size as well.
fn says_is(a: &Value) -> Result<bool, Refusal> {
    const KINDS: [&str; 6] =
        ["SetCardTypes", "ReplaceCardTypes", "AddCardType", "RemoveCardType", "Subtypes", "Colors"];
    let has = |ks: &[&str]| {
        a.get("changes")
            .and_then(Value::arr)
            .is_some_and(|cs| cs.iter().any(|c| kind(c).is_some_and(|k| ks.contains(&k))))
    };
    if !has(&KINDS) {
        return Ok(false);
    }
    if has(&["SetBasePowerToughness"]) || a.get("duration").and_then(Value::str) != Some("Indefinite") {
        return Err(shape("group enters with other types"));
    }
    Ok(true)
}

/// Whether a `Move`'s objects are a zone set, or the cards an earlier exile
/// left in exile ("exile target creature you control, then return that card to
/// the battlefield": the return reads the exile's result; CR 400.7, 406.1).
/// The exile itself is checked when the move's own read resolves.
fn zone_set(objects: &Value) -> bool {
    let a = args(objects);
    kind(objects) == Some("Zone")
        // The cards of an earlier mill that pass a test ("each creature card milled this way").
        || super::m1_earlier::matching(objects)
        || (kind(objects) == Some("InZone")
            && a.get("zone").and_then(Value::str) == Some("Exile")
            && a.get("objects").is_some_and(|t| {
                kind(t) == Some("Transition")
                    && args(t).get("phase").and_then(Value::str) == Some("After")
            }))
}
