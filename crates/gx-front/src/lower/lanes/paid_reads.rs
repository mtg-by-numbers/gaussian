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
use crate::lower::results;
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
        return changed.then(|| with(a, "args", out)).filter(|v| !reads(v));
    }
    let new = match body_map_with(a, &|ins, lead| rewrite(ins, lead, false)) {
        Ok(Some(new)) => new,
        _ => modal_map(a, |ins| rewrite(ins, 0, false)).ok()??,
    };
    (!reads(&new)).then_some(new)
}

/// [`copy`] for one arm of a `CostBranch` (e.g. Entwine, CR 702.42a): `m1_thisway`
/// does not walk `CostBranch`, so mandatory sacrifices mark their `Transition`
/// effect index directly here.
pub(in crate::lower) fn copy_branch(a: &Value) -> Option<Value> {
    if !reads(a) {
        return None;
    }
    let new = match body_map_with(a, &|ins, lead| rewrite(ins, lead, true)) {
        Ok(Some(new)) => new,
        _ => modal_map(a, |ins| rewrite(ins, 0, true)).ok()??,
    };
    (!reads(&new)).then_some(new)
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

/// How the copy names what payment `r` took.
struct Took {
    r: i64,
    /// The payment's effect index, counted from the ability's first effect;
    /// `None` when the copy makes it an instruction a `Transition` finds.
    idx: Option<i64>,
    /// Whether the payment stayed as a `PayCost` (so `Matching` becomes a
    /// pre-move `MovedBefore` test directly).
    optional: bool,
}

fn rewrite(ins: &[Value], lead: usize, mark_sac: bool) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut hit = false;
    let (mut i, mut orig_i) = (0, 0);
    while i < out.len() {
        if let Some(r) = target_moved(&out[i]) {
            // From the original, whose members the ledger knows by address.
            for (x, from) in out[i + 1..].iter_mut().zip(&ins[orig_i + 1..]) {
                *x = object(from, r);
            }
            return Ok(super::m1_movetarget::optional(&out));
        }
        if let Some(opt) = hand_to_bf_pair(ins, orig_i) {
            out.splice(i..=i + 1, [opt]);
            hit = true;
            i += 1;
            orig_i += 2;
            continue;
        }
        if rewrite_if_arms(&ins[orig_i], &mut out[i], mark_sac)? {
            hit = true;
        }
        if rewrite_sacrifice(&mut out, i, lead, mark_sac)? {
            hit = true;
        }
        i += 1;
        orig_i += 1;
    }
    Ok(hit.then_some(out))
}

/// Recurses [`rewrite`] into the `then` and `otherwise` arms of an `If`.
fn rewrite_if_arms(orig: &Value, inst: &mut Value, mark_sac: bool) -> Result<bool, crate::lower::Refusal> {
    if kind(orig) != Some("If") {
        return Ok(false);
    }
    let orig_ia = args(orig);
    let ia = args(inst);
    let mut new_ia = ia.clone();
    let mut hit = false;
    for arm in ["then", "otherwise"] {
        let orig_body = field(orig_ia, arm);
        let body = field(ia, arm);
        if let Some(nested) = orig_body.get("instructions").and_then(Value::arr)
            && let Some(rewritten) = rewrite(nested, 0, mark_sac)?
        {
            let updated = with(body, "instructions", Value::Arr(rewritten));
            new_ia = with(&new_ia, arm, updated);
            hit = true;
        }
    }
    if hit {
        *inst = with(inst, "args", new_ia);
    }
    Ok(hit)
}

/// Rewrites a single sacrifice payment at `out[i]` and its later reads.
fn rewrite_sacrifice(
    out: &mut [Value],
    i: usize,
    lead: usize,
    mark_sac: bool,
) -> Result<bool, crate::lower::Refusal> {
    let Some((r, new)) = sacrifice(&out[i]) else {
        return Ok(false);
    };
    if !out[i + 1..].iter().any(reads) {
        return Ok(false);
    }
    let idx = if new.is_none() || mark_sac {
        i64::try_from(results::start(&out[..i])? + lead).ok()
    } else {
        None
    };
    let optional = new.is_none();
    if let Some(new) = new {
        out[i] = new;
        for x in &mut out[i + 1..] {
            *x = made(x, r, idx);
        }
    }
    let took = Took { r, idx, optional };
    for x in &mut out[i + 1..] {
        *x = marked(x, &took);
    }
    Ok(true)
}

/// Whether `v` is `CostObjects { payment: Resolution(r), component: [0], phase: After, view: Performed }`.
fn is_after_performed(v: &Value, r: i64) -> bool {
    let a = args(v);
    kind(v) == Some("CostObjects")
        && field(a, "component").arr().is_some_and(|xs| xs.len() == 1 && xs[0].int() == Some(0))
        && field(field(a, "payment"), "Resolution").int() == Some(r)
        && field(a, "phase").str() == Some("After")
        && field(a, "view").str() == Some("Performed")
}

/// Whether `v` names the permanent payment `r` put onto the battlefield as a
/// set (`One(Query { index: 0, CostObjects })` or `InZone { Battlefield, CostObjects }`).
fn is_entered_set(v: &Value, r: i64) -> bool {
    let a = args(v);
    match kind(v) {
        Some("One") => {
            kind(a) == Some("Query")
                && field(args(a), "index").int() == Some(0)
                && is_after_performed(field(args(a), "objects"), r)
        }
        Some("InZone") => {
            field(a, "zone").str() == Some("Battlefield") && is_after_performed(field(a, "objects"), r)
        }
        _ => false,
    }
}

/// Whether `v` reads `CostObjects { payment: Resolution(r), .. }` anywhere.
fn reads_res(v: &Value, r: i64) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| reads_res(x, r)),
        Value::Obj(m) => {
            (kind(v) == Some("CostObjects")
                && field(field(args(v), "payment"), "Resolution").int() == Some(r))
                || m.iter().any(|(_, x)| reads_res(x, r))
        }
        _ => false,
    }
}

/// Rewrites every [`is_entered_set`] of `r` inside `v` to `Created(0)` (CR 400.7, 608.2c).
fn swap_entered(v: &Value, r: i64) -> Value {
    if is_entered_set(v, r) {
        crate::fields::read(v);
        return node("Created", Value::Int(0));
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| swap_entered(x, r)).collect()),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), swap_entered(x, r))).collect()),
        _ => v.clone(),
    }
}

/// Extracts `(result, player, one, objects, dest)` of an optional one-card
/// hand-to-battlefield `PayCost` instruction.
fn hand_to_bf_pay(inst: &Value) -> Option<(i64, &Value, &Value, &Value, &Value)> {
    let op = field(args(inst), "operation");
    let a = args(op);
    if kind(inst) != Some("Effect")
        || kind(op) != Some("PayCost")
        || kind(field(a, "player")) != Some("AbilityController")
        || field(a, "optional") != &Value::Bool(true)
    {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let mv = part.get("Move")?;
    let dest = field(mv, "destination");
    let [sel] = field(mv, "selections").arr()? else {
        return None;
    };
    let one = field(sel, "choose").get("Exactly")?;
    let objects = field(sel, "objects");
    let scope = field(field(args(objects), "scope"), "Players");
    let ok = dest.get("Battlefield").is_some()
        && kind(one) == Some("Constant")
        && args(one).int() == Some(1)
        && kind(objects) == Some("Zone")
        && kind(args(objects)) == Some("Card")
        && field(scope, "zone").str() == Some("Hand");
    ok.then(|| {
        let r = field(args(inst), "result").int()?;
        Some((r, field(a, "player"), one, objects, dest))
    })
    .flatten()
}

/// Rewrites one instruction inside the `then` of a hand-to-battlefield payment.
fn rewrite_entered_step(st: &Value, r: i64) -> Option<Value> {
    let st_op = field(args(st), "operation");
    let next = if kind(st) == Some("Effect")
        && kind(st_op) == Some("CreateDelayedTrigger")
        && super::m1p_delayed::can_hold(args(st_op))
    {
        let d = args(st_op);
        let mut seen = None;
        let body2 = super::m1p_delayed::swap_outer(d.get("body")?, &mut seen, &|v| {
            is_entered_set(v, r).then(|| {
                crate::fields::read(v);
                r
            })
        })?;
        if seen.is_some() {
            crate::fields::read(st);
            let d_body = field(d, "body");
            crate::fields::read(d_body);
            crate::fields::read(field(d_body, "instructions"));
            super::m1p_delayed::wrap_held(st, d, body2, 0, "created")
        } else {
            st.clone()
        }
    } else {
        swap_entered(st, r)
    };
    (!reads_res(&next, r)).then_some(next)
}

fn eff(op: Value, r: i64) -> Value {
    node("Effect", obj(vec![("operation", op), ("result", Value::Int(r))]))
}

/// An optional single-card hand-to-battlefield payment and its `If` at
/// `ins[i..=i + 1]`, rewritten into one `Optional` whose `ChooseObjects` +
/// `Move` lowers to `PutFromHand` / `PutAttacking` and whose reads of the
/// arrived permanent become `Created(0)` (and `OP_HELD` for delayed triggers;
/// CR 118.12, 608.2c, 608.2d, 603.7c).
fn hand_to_bf_pair(ins: &[Value], i: usize) -> Option<Value> {
    let inst = ins.get(i)?;
    let (r, player, one, objects, dest) = hand_to_bf_pay(inst)?;
    let iff = ins.get(i + 1)?;
    let ia = args(iff);
    let cond = field(ia, "condition");
    let no_else = field(field(ia, "otherwise"), "instructions")
        .arr()
        .is_some_and(<[Value]>::is_empty);
    if kind(iff) != Some("If")
        || kind(cond) != Some("PaymentChosen")
        || args(cond).int() != Some(r)
        || !no_else
    {
        return None;
    }
    let then = field(field(ia, "then"), "instructions").arr()?;
    if then.is_empty()
        || !then.iter().any(|x| reads_res(x, r))
        || ins[i + 2..].iter().any(|x| reads_res(x, r))
    {
        return None;
    }
    let rewritten: Vec<Value> = then
        .iter()
        .map(|st| rewrite_entered_step(st, r))
        .collect::<Option<_>>()?;
    crate::fields::read(inst);
    crate::fields::read(iff);
    let r_pick = r + 1000;
    let choose_args = obj(vec![
        ("constraints", Value::Arr(Vec::new())),
        ("count", obj(vec![("AsManyAsCan", one.clone())])),
        ("objects", objects.clone()),
        ("player", player.clone()),
    ]);
    let mv_args = obj(vec![
        ("destination", dest.clone()),
        ("objects", node("Selected", Value::Int(r_pick))),
        ("qualifiers", Value::Arr(Vec::new())),
    ]);
    let mut body = vec![eff(node("ChooseObjects", choose_args), r_pick), eff(node("Move", mv_args), r)];
    body.extend(rewritten);
    Some(node(
        "Optional",
        obj(vec![
            ("body", obj(vec![("instructions", Value::Arr(body))])),
            ("decider", player.clone()),
        ]),
    ))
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
    let made = |o: &Value| {
        set(
            o,
            &Took {
                r,
                idx: None,
                optional: false,
            },
            "After",
        )
        .is_some()
    };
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
fn set(v: &Value, took: &Took, phase: &str) -> Option<Value> {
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
    if kind(v) != Some("Matching") || !took.optional || took.idx.is_none() {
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
