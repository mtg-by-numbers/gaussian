//! `gx-front::lower::each_object`: an instruction or per-object damage operation done for each object of a set (CR 120.2, 120.3, 608.2c, 608.2f).
//!
//! | Parser shape | IR |
//! |---|---|
//! | `ForEachObject { binding, objects, body }` over the targets of one word | the body once per target, `ObjectRef::Bound(binding)` read as that target, all passes one simultaneous batch (`ability::acts`) |
//! | the same over any other set (a zone's, what an earlier step moved, the picks of an "X target" word) | [`Effect::ForEachObject`] with [`ObjRef::Bound`] |
//! | `Operation::DealDamageFromEach { sources, recipients, amount }` | the same per-object expansion (`for_each_set`) with each object dealing `amount` to `recipients` (`Effect::DamageFrom`), reading `ObjectRef::Affected` as that object |
//!
//! A target keeps its own reads (CR 608.2h: its controller as it last existed once an earlier
//! step destroyed it), and one that is illegal is passed over (CR 608.2b), so the targets need
//! no loop. An `ObjectRef::Bound` outside the loop that binds it refuses by its kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::each::ForEachObj;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet};
use std::cell::RefCell;

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "each_object/4";

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Instruction::ForEachObject",
    "ObjectRef::Bound",
    "Operation::DealDamageFromEach",
];

thread_local! {
    /// The object each binding in scope names, innermost last.
    static BOUND: RefCell<Vec<(u8, ObjRef)>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with binding `k` naming `o`.
pub(super) fn with<R>(k: u8, o: ObjRef, f: impl FnOnce() -> R) -> R {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            BOUND.with(|b| b.borrow_mut().truncate(self.0));
        }
    }
    let _restore = Restore(BOUND.with(|b| b.borrow().len()));
    BOUND.with(|b| b.borrow_mut().push((k, o)));
    f()
}

/// One fresh object binding not shadowed by any enclosing `ForEachObject`.
pub(super) fn fresh_binding() -> Result<u8, Refusal> {
    let next = BOUND.with(|b| {
        b.borrow()
            .iter()
            .map(|x| x.0)
            .max()
            .map(|m| m.checked_add(1))
    });
    match next {
        None => Ok(0),
        Some(Some(k)) => Ok(k),
        Some(None) => Err(shape("for each binding")),
    }
}

/// The object `ObjectRef::Bound` `v` names, `None` for another reference or outside its loop.
pub(super) fn bound(v: &Value) -> Option<ObjRef> {
    if kind(v) != Some("Bound") {
        return None;
    }
    let k = u8::try_from(args(v).int()?).ok()?;
    BOUND.with(|b| b.borrow().iter().rev().find(|x| x.0 == k).map(|x| x.1))
}

/// The host of the object `ObjectRef::Bound` `v` names (CR 301.5, 303.4).
pub(super) fn host(v: &Value) -> Option<ObjRef> {
    match bound(v)? {
        ObjRef::Target(i) => Some(ObjRef::HostOfTarget(i)),
        ObjRef::Bound(k) => Some(ObjRef::HostOfBound(k)),
        _ => None,
    }
}

/// The effect a body instruction `i` of kind `ForEachObject` lowers to, `None` for any other.
pub(super) fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    (kind(i) == Some("ForEachObject")).then(|| lower(args(i)))
}

/// The effect a body operation `op` of kind `DealDamageFromEach` lowers to, `None` for any other.
pub(super) fn effect(op: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    (op == "DealDamageFromEach").then(|| deal_damage_from_each(a))
}

/// Shared per-object lowering for `ForEachObject` and `DealDamageFromEach`:
/// a set of targets expands into one simultaneous batch (`ability::acts`),
/// and any other set becomes [`Effect::ForEachObject`] with `ObjRef::Bound(k)`; so do two targets or
/// more when the word is read `whole`.
pub(super) fn for_each_set(
    k: u8,
    objects: &Value,
    whole: bool,
    mut body_for: impl FnMut(ObjRef) -> Result<Vec<Effect>, Refusal>,
) -> Result<Effect, Refusal> {
    let mut sets = Vec::new();
    super::filter::set_list(objects, &mut sets)?;
    let targets: Option<Vec<ObjRef>> = sets
        .iter()
        .map(|s| match s {
            ObjSet::One(o @ ObjRef::Target(_)) => Some(*o),
            _ => None,
        })
        .collect();
    if let Some(targets) = targets.filter(|t| !whole || t.len() == 1) {
        // Wrong lowering (scenario mutant, CR 608.2c): the body runs for the first one only.
        let n = if crate::toggle::on("each-object-runs-once") {
            1
        } else {
            targets.len()
        };
        let mut passes: Vec<Vec<Effect>> = targets
            .into_iter()
            .take(n)
            .map(|o| with(k, o, || body_for(o)))
            .collect::<Result<_, _>>()?;
        // The one act of the one target stands by itself.
        let mut one = match passes.as_slice() {
            [act] if whole && act.len() == 1 => passes.remove(0),
            _ => super::ability::acts(passes),
        };
        return Ok(one.remove(0));
    }
    let set = match <[ObjSet; 1]>::try_from(sets) {
        Ok([s]) => s,
        Err(v) => ObjSet::Union(v),
    };
    Ok(Effect::ForEachObject(Box::new(ForEachObj {
        binding: k,
        set,
        body: with(k, ObjRef::Bound(k), || body_for(ObjRef::Bound(k)))?,
    })))
}

fn lower(a: &Value) -> Result<Effect, Refusal> {
    let k = a.get("binding").and_then(Value::int);
    let k = k.and_then(|n| u8::try_from(n).ok());
    let k = k.ok_or_else(|| shape("for each binding"))?;
    for_each_set(k, a.get("objects").unwrap_or(&Value::Null), false, |_| {
        super::ability::body(a.get("body"), Vec::new()).map(|b| b.effects)
    })
}

/// Keys of `Operation::DealDamageFromEach`; any other non-inert key refuses.
const DMG_EACH_KEYS: [&str; 3] = ["amount", "recipients", "sources"];

/// Whether `v` is the bare `{"kind": "Affected"}` object reference.
pub(super) fn is_affected_ref(v: &Value) -> bool {
    kind(v) == Some("Affected") && v.obj().is_some_and(|p| p.len() == 1)
}

/// The reference `ObjectRef::Bound` to binding `k`.
pub(super) fn bound_ref(k: u8) -> Value {
    Value::Obj(vec![
        ("kind".into(), Value::Str("Bound".into())),
        ("args".into(), Value::Int(i64::from(k))),
    ])
}

/// Whether `v` contains an `ObjectRef::Affected` outside nested filter/condition scopes.
fn has_affected(v: &Value) -> bool {
    if is_affected_ref(v) {
        return true;
    }
    match v {
        Value::Arr(xs) => xs.iter().any(has_affected),
        Value::Obj(pairs) => pairs
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "filter" | "condition"))
            .any(|(_, x)| has_affected(x)),
        _ => false,
    }
}

/// Rewrites `{"kind": "Affected"}` outside nested filter/condition scopes to `{"kind": "Bound", "args": k}`.
fn replace_affected(v: &mut Value, k: u8) {
    if is_affected_ref(v) {
        *v = bound_ref(k);
        return;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(|x| replace_affected(x, k)),
        Value::Obj(pairs) => {
            for (name, x) in pairs {
                if !matches!(name.as_str(), "filter" | "condition") {
                    replace_affected(x, k);
                }
            }
        }
        _ => {}
    }
}

/// Runs `f` on `v`, rewriting any `ObjectRef::Affected` to `ObjectRef::Bound(k)` and
/// crediting the original node's fields in the unread-field ledger.
fn with_affected<R>(
    v: &Value,
    k: u8,
    f: impl FnOnce(&Value) -> Result<R, Refusal>,
) -> Result<R, Refusal> {
    if !has_affected(v) {
        return f(v);
    }
    let mut copy = v.clone();
    replace_affected(&mut copy, k);
    let since = crate::fields::mark();
    let res = f(&copy)?;
    crate::fields::read_rewritten(since, v, &copy);
    Ok(res)
}

/// Lowers `Operation::DealDamageFromEach { sources, recipients, amount }` (CR 120.2, 120.3, 608.2f).
fn deal_damage_from_each(a: &Value) -> Result<Effect, Refusal> {
    let Some(pairs) = a.obj() else {
        return Err(shape("deal damage from each"));
    };
    for (k, x) in pairs {
        if !DMG_EACH_KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err(shape("deal damage from each"));
        }
    }
    let sources = a.get("sources").unwrap_or(&Value::Null);
    let recipients = a.get("recipients").unwrap_or(&Value::Null);
    let amount = a.get("amount").unwrap_or(&Value::Null);
    let k = fresh_binding()?;
    for_each_set(k, sources, false, |source| {
        let tos = with_affected(recipients, k, super::ability::expand_recipients)?;
        let n = with_affected(amount, k, super::filter::number)?;
        let arms = tos
            .into_iter()
            .map(|to| Effect::DamageFrom {
                source,
                to,
                amount: n.clone(),
            })
            .collect();
        Ok(super::ability::batch(arms))
    })
}
