//! `gx-front::lower::lanes::paid_reads`: a step that reads the object a payment
//! made as the ability resolves took (CR 118.12, 608.2c, 608.2h, 400.7j).
//!
//! The release names that object `CostObjects { payment: Resolution(r),
//! component: [0], phase, view: Performed }` (or `view: Inputs` before the
//! payment), `r` the result id of the `PayCost`. What was paid is what an
//! instruction moved, so the lane hands the shared lowering a copy of the
//! ability that reads it as the lanes for "this way" do
//! ([`super::m1_thisway`]):
//!
//! | The payment, by the ability's controller | In the copy |
//! |---|---|
//! | optional, one sacrifice | the payment stays ([`gx_ir::effect::Effect::Pay`], one pick list with a decline); each read is a `Transition` marked with its effect index: `ObjSet::Moved(i)`, a test `ObjSet::MovedBefore(i, f)` |
//! | mandatory, one sacrifice | a plain `Sacrifice` instruction with the payment's result id (CR 701.21a), the reads its `Transition`; a condition on the payment asks whether it moved one (CR 609.3) |
//! | optional, the ability's one target moved | the payment stays (`super::m1_movetarget` reads it as an `Optional`); each read is `Result { After, r, 0 }`, the object the move made (`super::m1_l19`), held by a delayed trigger too (CR 603.7c) |
//! | optional, a card of the controller's hand put onto the battlefield | the choice of up to one card and its put; each read is the object the put made ([`super::paid_reads_put`]) |
//! | either sacrifice; the card in its owner's graveyard that the sacrifice made | `Transition { After }`, the moved set (CR 400.7j) |
//!
//! Only an ability whose every such read is rewritten is taken: the two kinds
//! are exempted for it alone ([`exempt`]), so any other form keeps its refusal
//! by kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{EFFECT, Swap, body_map_with, lowered_copy, modal_map, with};
use super::pay_by_doing::field;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::thisway_lki::BEFORE;
use crate::lower::{args, kind};
use gx_ir::ability::Ability;

/// None: [`exempt`] passes the kinds of an ability this lane rewrites whole.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the rewrite, and the kinds it answers for.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn ability(a: &Value) -> Answer<Ability> {
    copy(a).map(|c| lowered_copy(a, &c))
}

/// Whether kind `k` is one of a resolution payment's reads and the lane
/// rewrites every one of them in `a`.
fn exempt(a: &Value, k: &str) -> bool {
    matches!(k, "CostObjectView::Performed" | "PaymentRef::Resolution") && copy(a).is_some()
}

/// `a` with each read of what a payment took rewritten; `None` when it has
/// none, or one the lane does not take.
fn copy(a: &Value) -> Option<Value> {
    if !reads(a) {
        return None;
    }
    if kind(a) == Some("Scoped") {
        let inner = copy(field(args(a), "ability"))?;
        return Some(with(a, "args", with(args(a), "ability", inner)));
    }
    let new = match body_map_with(a, &|ins, lead| rewrite(ins, lead)) {
        Ok(Some(new)) => new,
        _ => modal_map(a, |ins| rewrite(ins, 0)).ok()??,
    };
    (!reads(&new)).then_some(new)
}

/// Whether `v` holds a read of what a payment made as the ability resolves took.
pub(super) fn reads(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(reads),
        Value::Obj(m) => {
            (kind(v) == Some("CostObjects")
                && !field(field(args(v), "payment"), "Resolution").is_null())
                || m.iter().any(|(_, x)| reads(x))
        }
        _ => false,
    }
}

/// How the copy names what payment `r` took.
pub(super) struct Took {
    pub(super) r: i64,
    /// The payment's effect index, counted from the ability's first effect;
    /// `None` when the copy makes it an instruction a `Transition` finds.
    pub(super) idx: Option<i64>,
}

fn rewrite(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut hit = false;
    for i in 0..ins.len() {
        if let Some(r) = target_moved(&ins[i]) {
            // From the original, whose members the ledger knows by address.
            for (x, from) in out[i + 1..].iter_mut().zip(&ins[i + 1..]) {
                *x = object(from, r);
            }
            // The payment and its "if you do" are one optional body.
            return Ok(super::m1_movetarget::optional(&out));
        }
        if let Some(new) = super::paid_reads_put::rewrite(ins, i) {
            return Ok(Some(new));
        }
        let Some((r, new)) = sacrifice(&ins[i]) else {
            continue;
        };
        let rest = &ins[i + 1..];
        if !rest.iter().any(reads) {
            continue;
        }
        let took = match new {
            Some(new) => {
                out[i] = new;
                for x in &mut out[i + 1..] {
                    *x = made(x, r);
                }
                Took { r, idx: None }
            }
            None => {
                let before = instructions(&out[..i])?.len() + lead;
                Took {
                    r,
                    idx: i64::try_from(before).ok(),
                }
            }
        };
        for x in &mut out[i + 1..] {
            *x = marked(x, &took);
        }
        hit = true;
    }
    Ok(hit.then_some(out))
}

/// `v` with "if you did" of the mandatory payment `r` as "if a permanent was
/// sacrificed that way": the instruction it became does what it can (CR 609.3).
fn made(v: &Value, r: i64) -> Value {
    match v {
        Value::Obj(_) if kind(v) == Some("PaymentChosen") && args(v).int() == Some(r) => {
            let zero = node("Constant", Value::Int(0));
            let more = obj(vec![
                ("comparison", Value::Str("Greater".into())),
                ("value", zero),
            ]);
            let gone = obj(vec![
                ("phase", Value::Str("Before".into())),
                ("result", Value::Int(r)),
            ]);
            let count = node("CountObjects", node("Transition", gone));
            node(
                "Compare",
                obj(vec![("left", count), ("test", node("Compare", more))]),
            )
        }
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| made(x, r)).collect()),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), made(x, r))).collect()),
        _ => v.clone(),
    }
}

pub(super) fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

pub(super) fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

/// The result id of `inst` when it is the controller's payment of one
/// sacrifice of one object they choose, and the plain `Sacrifice` it is when
/// it is not optional.
fn sacrifice(inst: &Value) -> Option<(i64, Option<Value>)> {
    let op = field(args(inst), "operation");
    let a = args(op);
    if kind(inst) != Some("Effect")
        || kind(op) != Some("PayCost")
        || kind(field(a, "player")) != Some("AbilityController")
    {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let sac = part.get("Sacrifice")?;
    let one = field(sac, "choose").get("Exactly")?;
    if kind(one) != Some("Constant")
        || args(one).int() != Some(1)
        || kind(field(sac, "objects")) != Some("Zone")
    {
        return None;
    }
    let r = field(args(inst), "result").int()?;
    let Value::Bool(optional) = field(a, "optional") else {
        return None;
    };
    if *optional {
        return Some((r, None));
    }
    let players = node("One", field(a, "player").clone());
    let choose = obj(vec![("AsManyAsCan", one.clone())]);
    let new = node(
        "Sacrifice",
        with(&with(sac, "players", players), "choose", choose),
    );
    Some((
        r,
        Some(with(inst, "args", with(args(inst), "operation", new))),
    ))
}

/// The result id of `inst` when it is the controller's optional payment of
/// moving one target.
fn target_moved(inst: &Value) -> Option<i64> {
    let op = field(args(inst), "operation");
    if kind(inst) != Some("Effect") || kind(op) != Some("PayCost") {
        return None;
    }
    super::m1_movetarget::moved(args(op))?;
    field(args(inst), "result").int()
}

/// `v` with each read of the object payment `r` moved as the object that move
/// made (CR 400.7j): `Query { 0, .. }` is that object, the bare set or the part
/// of it still in exile the set of it alone (one that left is another object,
/// CR 400.7).
fn object(v: &Value, r: i64) -> Value {
    let made = |o: &Value| set(o, &Took { r, idx: None }, "After").is_some();
    let result = || {
        let named = [
            ("index", Value::Int(0)),
            ("phase", Value::Str("After".into())),
            ("result", Value::Int(r)),
        ];
        node(
            "Result",
            Value::Obj(named.map(|(k, x)| (k.to_owned(), x)).to_vec()),
        )
    };
    let a = args(v);
    let query = kind(v) == Some("Query") && field(a, "index").int() == Some(0);
    let exile = kind(v) == Some("InZone") && field(a, "zone").str() == Some("Exile");
    if query && made(field(a, "objects")) {
        return result();
    }
    if made(v) || (exile && made(field(a, "objects"))) {
        return node("One", result());
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| object(x, r)).collect()),
        Value::Obj(m) => {
            let each = |(k, x): &(String, Value)| {
                // The member holds a read rewritten here: the copy nests it in
                // an `Optional`, so its reader is not found by its place.
                if reads(x) {
                    crate::fields::read(x);
                }
                (k.clone(), object(x, r))
            };
            Value::Obj(m.iter().map(each).collect())
        }
        _ => v.clone(),
    }
}

/// `v` with each read of what `took` names as the set it moved, in the
/// instructions of an `If`'s arms too, but not in a body of its own (a delayed
/// or reflexive trigger, CR 603.7c), whose reads stay and refuse.
fn marked(v: &Value, took: &Took) -> Value {
    if let Some(new) = in_graveyard(v, took)
        .or_else(|| test(v, took))
        .or_else(|| set(v, took, "Before"))
    {
        return new;
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| marked(x, took)).collect()),
        Value::Obj(_) if matches!(kind(v), Some("CreateDelayedTrigger" | "ReflexiveTrigger")) => {
            v.clone()
        }
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), marked(x, took)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// `CostObjects` of `took` in `phase` as the `Transition` of its result.
pub(super) fn set(v: &Value, took: &Took, phase: &str) -> Option<Value> {
    let a = args(v);
    let [part] = field(a, "component").arr()? else {
        return None;
    };
    if kind(v) != Some("CostObjects")
        || part.int() != Some(0)
        || field(field(a, "payment"), "Resolution").int() != Some(took.r)
        || !(field(a, "view").str() == Some("Performed")
            || (phase == "Before" && field(a, "view").str() == Some("Inputs")))
        || field(a, "phase").str() != Some(phase)
    {
        return None;
    }
    for k in ["component", "payment", "view"] {
        crate::fields::read(field(a, k));
    }
    let named = Value::Obj(vec![
        ("phase".into(), field(a, "phase").clone()),
        ("result".into(), Value::Int(took.r)),
    ]);
    let mut t = vec![
        ("kind".into(), Value::Str("Transition".into())),
        ("args".into(), named),
    ];
    if let Some(i) = took.idx {
        t.push((EFFECT.into(), Value::Int(i)));
    }
    Some(Value::Obj(t))
}

/// A test of the object as it last existed (CR 608.2h): `Matching { f, .. }`.
fn test(v: &Value, took: &Took) -> Option<Value> {
    if kind(v) != Some("Matching") || took.idx.is_none() {
        return None;
    }
    let t = set(field(args(v), "objects"), took, "Before")?;
    let t = with(&t, BEFORE, Value::Bool(true));
    Some(with(v, "args", with(args(v), "objects", t)))
}

/// "That card": the card in a graveyard that the sacrifice made (CR 400.7j), a
/// card of any graveyard that is in the set the payment moved.
fn in_graveyard(v: &Value, took: &Took) -> Option<Value> {
    let a = args(v);
    let f = field(a, "filter");
    if kind(v) != Some("Zone") || kind(a) != Some("Card") || kind(f) != Some("InSet") {
        return None;
    }
    let scope = field(field(a, "scope"), "Players");
    if field(scope, "zone").str() != Some("Graveyard")
        || kind(field(scope, "players")) != Some("All")
    {
        return None;
    }
    let t = set(args(f), took, "After")?;
    crate::fields::read(field(a, "scope"));
    Some(t)
}
