//! `gx-front::lower::each_object`: an instruction or per-object damage operation done for each object of a set (CR 120.2, 120.3, 608.2c, 608.2f).
//!
//! | Parser shape | IR |
//! |---|---|
//! | `ForEachObject { binding, objects, body }` over the targets of one word | the body once per target, `ObjectRef::Bound(binding)` read as that target, all passes one simultaneous batch (`ability::acts`) |
//! | the same over any other set (a zone's, what an earlier step moved, the picks of an "X target" word) | [`Effect::ForEachObject`] with [`ObjRef::Bound`] |
//! | a continuous effect on a set, by a number of what each one's defending player has (`DefendingPlayerOf(Affected)`, CR 508.5a) | the same expansion with the effect on one object ([`by_its_defender`]) |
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

/// Rewrites `{"kind": "Affected"}` outside nested filter/condition scopes to `to`.
fn replace_affected(v: &mut Value, to: &Value) {
    if is_affected_ref(v) {
        *v = to.clone();
        return;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(|x| replace_affected(x, to)),
        Value::Obj(pairs) => {
            for (name, x) in pairs {
                if !matches!(name.as_str(), "filter" | "condition") {
                    replace_affected(x, to);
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
    with_affected_as(v, &bound_ref(k), f)
}

/// Runs `f` on `v` with `to` for every `ObjectRef::Affected`, credited as [`with_affected`] does.
pub(super) fn with_affected_as<R>(
    v: &Value,
    to: &Value,
    f: impl FnOnce(&Value) -> Result<R, Refusal>,
) -> Result<R, Refusal> {
    if !has_affected(v) {
        return f(v);
    }
    let mut copy = v.clone();
    replace_affected(&mut copy, to);
    let since = crate::fields::mark();
    let res = f(&copy)?;
    crate::fields::read_rewritten(since, v, &copy);
    Ok(res)
}

/// Whether `v` names the defending player of each object that an effect affects (CR 508.5a).
fn names_its_defender(v: &Value) -> bool {
    kind(v) == Some("DefendingPlayerOf") && is_affected_ref(args(v))
        || match v {
            Value::Arr(xs) => xs.iter().any(names_its_defender),
            Value::Obj(pairs) => pairs.iter().any(|(_, x)| names_its_defender(x)),
            _ => false,
        }
}

/// `v` with the object `to` in place of the affected object whose defending player is named.
fn with_defender_of(v: &Value, to: &Value) -> Value {
    match v {
        _ if kind(v) == Some("DefendingPlayerOf") && is_affected_ref(args(v)) => {
            super::anyof::with(v, "args", to)
        }
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| with_defender_of(x, to)).collect()),
        Value::Obj(pairs) => Value::Obj(
            (pairs.iter())
                .map(|(k, x)| (k.clone(), with_defender_of(x, to)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// The continuous effect `a` on a set, whose number is of what the defending player of each of them has (CR
/// 508.5a, 608.2h): the effect on one object, done for each. `None` for any other effect.
pub(super) fn by_its_defender(a: &Value) -> Option<Result<Effect, Refusal>> {
    names_its_defender(a).then(|| {
        let set = a.get("affected").and_then(|x| x.get("Objects"));
        let set = set.ok_or_else(|| shape("defending player of what an effect affects"))?;
        let k = fresh_binding()?;
        let one = Value::Obj(vec![
            ("kind".into(), Value::Str("One".into())),
            ("args".into(), bound_ref(k)),
        ]);
        let on = Value::Obj(vec![("Objects".into(), one)]);
        let copy = super::anyof::with(&with_defender_of(a, &bound_ref(k)), "affected", &on);
        for_each_set(k, set, false, |_| {
            let since = crate::fields::mark();
            let e = super::effects::effect(&copy)?;
            crate::fields::read_rewritten(since, a, &copy);
            Ok(vec![e])
        })
    })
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
