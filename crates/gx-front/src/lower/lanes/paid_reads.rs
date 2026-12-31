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
//! | "you may blight N" | the payment stays, its part the blight (CR 701.68a); each read is a `Transition` marked with its effect index |
//! | optional, one sacrifice | the payment stays ([`gx_ir::effect::Effect::Pay`], one pick list with a decline); each read is a `Transition` marked with its effect index: `ObjSet::Moved(i)`, a test `ObjSet::MovedBefore(i, f)` |
//! | mandatory, one sacrifice | a plain `Sacrifice` instruction with the payment's result id (CR 701.21a), the reads its `Transition`; a condition on the payment asks whether it moved one (CR 609.3) |
//! | a move of one object | the move itself (`crate::lower::pay::moved`) |
//! | either sacrifice; the card in its owner's graveyard that the sacrifice made | `Transition { After }`, the moved set (CR 400.7j) |
//!
//! Only an ability whose every such read is rewritten is taken; any other form
//! keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{EFFECT, Swap, body_map_with, lowered_copy, modal_map, with};
use super::pay_by_doing::field;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::cost_objects;
use crate::lower::results;
use crate::lower::thisway_lki::BEFORE;
use crate::lower::{args, kind};
use gx_ir::ability::Ability;

/// This lane's hooks: the rewrite.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

fn ability(a: &Value) -> Answer<Ability> {
    copy(a).map(|c| lowered_copy(a, &c))
}

/// `a` with each read of what a payment took rewritten; `None` when it has
/// none, or one the lane does not take.
fn copy(a: &Value) -> Option<Value> {
    if let Some(new) = crate::lower::pay::moved::moves(a) {
        return if reads(&new) { copy(&new) } else { Some(new) };
    }
    if !reads(a) && !reads_recorded_pay(a) {
        return None;
    }
    if kind(a) == Some("WithPresentation") {
        let inner = copy(field(args(a), "ability"))?;
        return Some(with(a, "args", with(args(a), "ability", inner)));
    }
    if kind(a) == Some("Scoped") {
        let inner = copy(field(args(a), "ability"))?;
        return Some(with(a, "args", with(args(a), "ability", inner)));
    }
    if kind(a) == Some("CostBranch") {
        let x = args(a);
        let mut out = x.clone();
        let mut changed = false;
        for arm in ["paid", "unpaid"] {
            if let Some(new) = copy_branch(field(x, arm)) {
                out = with(&out, arm, new);
                changed = true;
            }
        }
        return changed.then(|| with(a, "args", out)).filter(all_taken);
    }
    let new = match body_map_with(a, &|ins, lead| rewrite(ins, lead, false)) {
        Ok(Some(new)) => new,
        _ => modal_map(a, |ins| rewrite(ins, 0, false)).ok()??,
    };
    all_taken(&new).then_some(new)
}

/// [`copy`] for one arm of a `CostBranch` (e.g. Entwine, CR 702.42a): `m1_thisway`
/// does not walk `CostBranch`, so mandatory sacrifices mark their `Transition`
/// effect index directly here.
pub(in crate::lower) fn copy_branch(a: &Value) -> Option<Value> {
    if !reads(a) && !reads_recorded_pay(a) {
        return None;
    }
    let new = match body_map_with(a, &|ins, lead| rewrite(ins, lead, true)) {
        Ok(Some(new)) => new,
        _ => modal_map(a, |ins| rewrite(ins, 0, true)).ok()??,
    };
    all_taken(&new).then_some(new)
}

/// Whether the rewrite left no read of what a payment took: a copy that keeps one would come back to this
/// lane when it is lowered, without end.
fn all_taken(v: &Value) -> bool {
    !reads(v) && !reads_recorded_pay(v)
}

/// Whether `v` holds a read of what a payment made as the ability resolves took.
fn reads(v: &Value) -> bool {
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

/// Whether `v` holds a `Recorded { by: null, result: r }` for an optional single-object
/// `PayCost` move to hand in `v`.
fn reads_recorded_pay(v: &Value) -> bool {
    let mut rs = Vec::new();
    collect_move_pays(v, &mut rs);
    !rs.is_empty() && rs.iter().any(|&r| has_recorded(v, r))
}

fn collect_move_pays(v: &Value, out: &mut Vec<i64>) {
    if let Some((r, None)) = payment(v)
        && has_move_part(v)
    {
        out.push(r);
    }
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| collect_move_pays(x, out)),
        Value::Obj(m) => m.iter().for_each(|(_, x)| collect_move_pays(x, out)),
        _ => {}
    }
}

fn has_move_part(inst: &Value) -> bool {
    let op = field(args(inst), "operation");
    matches!(
        field(field(args(op), "cost"), "parts").arr(),
        Some([part]) if part.get("Move").is_some()
    )
}

fn has_recorded(v: &Value, r: i64) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| has_recorded(x, r)),
        Value::Obj(m) => {
            (kind(v) == Some("Recorded")
                && field(args(v), "result").int() == Some(r)
                && field(args(v), "by").is_null())
                || m.iter().any(|(_, x)| has_recorded(x, r))
        }
        _ => false,
    }
}

/// How the copy names what payment `r` took.
struct Took {
    r: i64,
    /// The payment's effect index, counted from the ability's first effect;
    /// `None` when the copy makes it an instruction a `Transition` finds.
    idx: Option<i64>,
    /// Whether the payment stayed as a `PayCost` (so `Matching` becomes a
    /// pre-move `MovedBefore` test directly).
    optional: bool,
    /// Whether `Recorded(r)` is also rewritten to `Query(0, Transition(Before, r))`.
    recorded: bool,
    /// Whether the object stays on the battlefield, so that a token may be a copy of it.
    stays: bool,
}

fn rewrite(ins: &[Value], lead: usize, mark_sac: bool) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut hit = false;
    for i in 0..out.len() {
        if rewrite_sacrifice(&mut out, i, lead, mark_sac)? {
            hit = true;
        }
    }
    Ok(hit.then_some(out))
}

/// Rewrites a single sacrifice, discard, or return-to-hand payment at `out[i]` and its later reads.
fn rewrite_sacrifice(
    out: &mut [Value],
    i: usize,
    lead: usize,
    mark_sac: bool,
) -> Result<bool, crate::lower::Refusal> {
    // CR 701.68a: "you may blight N" keeps the creature picked, and the payment stays.
    let blight = as_blight(&out[i]);
    let Some((r, new)) = (match &blight {
        Some((r, _)) => Some((*r, None)),
        None => payment(&out[i]),
    }) else {
        return Ok(false);
    };
    let recorded = new.is_none() && has_move_part(&out[i]);
    if !out[i + 1..].iter().any(|x| reads(x) || (recorded && has_recorded(x, r))) {
        return Ok(false);
    }
    let idx = if new.is_none() || mark_sac {
        i64::try_from(results::start(&out[..i])? + lead).ok()
    } else {
        None
    };
    let optional = new.is_none();
    let stays = blight.is_some();
    if let Some((_, blight)) = blight {
        crate::fields::read(&out[i]);
        out[i] = blight;
    }
    if let Some(new) = new {
        out[i] = new;
        for x in &mut out[i + 1..] {
            *x = made(x, r, idx);
        }
    }
    let took = Took {
        r,
        idx,
        optional,
        recorded,
        stays,
    };
    for x in &mut out[i + 1..] {
        *x = marked(x, &took);
    }
    Ok(true)
}

/// `v` with "if you did" of the mandatory payment `r` as "if a permanent was
/// sacrificed that way": the instruction it became does what it can (CR 609.3).
fn made(v: &Value, r: i64, idx: Option<i64>) -> Value {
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
            let mut trans = node("Transition", gone);
            if let Some(i) = idx {
                trans = with(&trans, EFFECT, Value::Int(i));
            }
            let count = node("CountObjects", trans);
            node(
                "Compare",
                obj(vec![("left", count), ("test", node("Compare", more))]),
            )
        }
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| made(x, r, idx)).collect()),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), made(x, r, idx))).collect()),
        _ => v.clone(),
    }
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

/// The result id of `inst` when it is a single-object sacrifice, optional single-card
/// discard, or optional single-permanent return to hand, and the plain `Sacrifice` it
/// becomes when mandatory.
fn payment(inst: &Value) -> Option<(i64, Option<Value>)> {
    let op = field(args(inst), "operation");
    let a = args(op);
    if kind(inst) != Some("Effect") || kind(op) != Some("PayCost") {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let r = field(args(inst), "result").int()?;
    let Value::Bool(optional) = field(a, "optional") else {
        return None;
    };
    let you = kind(field(a, "player")) == Some("AbilityController");
    if let Some(sac) = part.get("Sacrifice") {
        let one = field(sac, "choose").get("Exactly")?;
        if kind(one) != Some("Constant")
            || args(one).int() != Some(1)
            || kind(field(sac, "objects")) != Some("Zone")
        {
            return None;
        }
        if *optional {
            return you.then_some((r, None));
        }
        crate::lower::filter::player_ref(field(a, "player")).ok()?;
        let players = node("One", field(a, "player").clone());
        let choose = obj(vec![("AsManyAsCan", one.clone())]);
        let new = node(
            "Sacrifice",
            with(&with(sac, "players", players), "choose", choose),
        );
        return Some((
            r,
            Some(with(inst, "args", with(args(inst), "operation", new))),
        ));
    }
    if !*optional || !you {
        return None;
    }
    if let Some(d) = part.get("Discard") {
        let count = field(d, "count");
        if kind(count) == Some("Constant")
            && args(count).int() == Some(1)
            && field(d, "random") == &Value::Bool(false)
        {
            return Some((r, None));
        }
    }
    if let Some(m) = part.get("Move")
        && field(m, "destination").get("OwnersHand").is_some()
        && let Some([sel]) = field(m, "selections").arr()
        && let Some(one) = field(sel, "choose").get("Exactly")
        && kind(one) == Some("Constant")
        && args(one).int() == Some(1)
        && kind(field(sel, "objects")) == Some("Zone")
    {
        return Some((r, None));
    }
    None
}

/// `inst`, a "you may blight N" spelled as an action of the controller, with the blight as the part of
/// a cost it is (CR 701.68a, 118.12): then the creature picked is what the payment took.
fn as_blight(inst: &Value) -> Option<(i64, Value)> {
    let op = field(args(inst), "operation");
    let a = args(op);
    if kind(op) != Some("PayCost") || field(a, "optional") != &Value::Bool(true) {
        return None;
    }
    let cost = field(a, "cost");
    let [part] = field(cost, "parts").arr()? else {
        return None;
    };
    let pa = part.get("PlayerAction")?;
    let [one] = field(field(pa, "body"), "instructions").arr()? else {
        return None;
    };
    let act = field(args(one), "operation");
    let you = |v| kind(v) == Some("AbilityController");
    let actor = field(args(act), "actor");
    let alone = kind(one) == Some("Effect") && kind(actor) == Some("One");
    if !alone || kind(act) != Some("Keyword") || !you(field(pa, "player")) || !you(args(actor)) {
        return None;
    }
    let amount = field(args(act), "action").get("Blight")?.get("amount")?;
    let keyword = obj(vec![("action", Value::Str("Blight".into())), ("amount", amount.clone())]);
    let parts = Value::Arr(vec![obj(vec![("Keyword", keyword)])]);
    let new = with(op, "args", with(a, "cost", with(cost, "parts", parts)));
    let r = field(args(inst), "result").int()?;
    Some((r, with(inst, "args", with(args(inst), "operation", new))))
}

/// `v` with each read of what `took` names as the set it moved, in the
/// instructions of an `If`'s arms too, but not in a body of its own (a delayed
/// or reflexive trigger, CR 603.7c), whose reads stay and refuse.
fn marked(v: &Value, took: &Took) -> Value {
    if took.recorded
        && kind(v) == Some("Recorded")
        && field(args(v), "result").int() == Some(took.r)
        && field(args(v), "by").is_null()
    {
        let named = obj(vec![
            ("phase", Value::Str("Before".into())),
            ("result", Value::Int(took.r)),
        ]);
        let mut trans = node("Transition", named);
        if let Some(i) = took.idx {
            trans = with(&trans, EFFECT, Value::Int(i));
        }
        return node(
            "Query",
            obj(vec![("index", Value::Int(0)), ("objects", trans)]),
        );
    }
    if let Some(new) = results::put_there(v, &|of| set(of, took, "After"))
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
                .map(|(k, x)| match copy_of_it(k, x, took) {
                    Some(each) => {
                        // The recipe's `Copy` is read here and lowered under its new name.
                        v.get(k).iter().for_each(|x| crate::fields::read(x));
                        ("CopyEach".to_owned(), each)
                    }
                    None => (k.clone(), marked(x, took)),
                })
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// A token copy of the one object a blight picked is a copy of each of that set of one (CR 707.2), with
/// the exceptions it names. The token is put onto the battlefield as the text says.
fn copy_of_it(k: &str, x: &Value, took: &Took) -> Option<Value> {
    let of = field(x, "object");
    if k != "Copy" || !took.stays || kind(of) != Some("Query") || field(args(of), "index").int() != Some(0) {
        return None;
    }
    let mut objects = set(field(args(of), "objects"), took, "Before")?;
    // Wrong lowering (scenario mutant, CR 701.68a): the token is a copy of the source, not of what was picked.
    if crate::toggle::on("paid-copy-is-of-source") {
        objects = node("One", node("Source", Value::Null));
    }
    crate::fields::read(of);
    Some(obj(vec![
        ("exceptions", marked(field(x, "exceptions"), took)),
        ("objects", objects),
    ]))
}

/// `CostObjects` of `took` in `phase` as the `Transition` of its result.
fn set(v: &Value, took: &Took, phase: &str) -> Option<Value> {
    let (pay, 0, ph, view) = cost_objects(v)? else {
        return None;
    };
    if field(pay, "Resolution").int() != Some(took.r)
        || !(view == "Performed" || (phase == "Before" && view == "Inputs"))
        || ph != phase
    {
        return None;
    }
    let a = args(v);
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
    if kind(v) != Some("Matching") || !took.optional || took.idx.is_none() {
        return None;
    }
    let t = set(field(args(v), "objects"), took, "Before")?;
    let t = with(&t, BEFORE, Value::Bool(true));
    Some(with(v, "args", with(args(v), "objects", t)))
}
