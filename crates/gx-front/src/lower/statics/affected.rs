//! `gx-front::lower::statics::affected`: a static size that reads the object it changes (CR 613.4c):
//! a set of permanents where the size of each one counts the others of the set, or its own counters.
//!
//! `ObjectRef::Affected` in the numbers of a pump or a base size is the source, or its host, for a static of that one
//! object. For a static of a set it is [`ObjRef::Bound`], which only the compile's per-object
//! amounts read; "each other [quality]" is every one less the object itself, where each object the
//! static changes has that quality, so that the count is one number for all of them.
//! A pump by the object's own size is `super::effects::pump_of_affected`'s.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::super::{Refusal, args, cda, each_object, effects, kind, shape};
use super::pump as numbers;
use crate::json::Value;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::statics::Scope;
use gx_ir::value::Value as Num;

/// The change of a pump or a base size `c` whose numbers read the object it changes, by the static's scope; `None`
/// for any other change.
pub(super) fn size(c: &Value, scope: &Scope) -> Option<Result<Change, Refusal>> {
    let sized = matches!(kind(c), Some("Pump" | "SetBasePowerToughness"));
    if !sized || !names_it(c, *scope == Scope::Attached) {
        return None;
    }
    let side = |k| args(c).get(k).unwrap_or(&Value::Null);
    let doubles = kind(c) == Some("Pump")
        && effects::pump_of_affected(side("power"), side("toughness")).is_some();
    (!doubles).then(|| of(c, scope))
}

/// Whether `v` is the number of one property of the object changed: of `ObjectRef::Affected`, or,
/// for a static of the source's host (`attached`), of that host ("equal to its mana value").
fn own_property(v: &Value, attached: bool) -> bool {
    kind(v) == Some("ObjectProperty")
        && args(v)
            .get("object")
            .is_some_and(|o| each_object::is_affected_ref(o) || attached && is_host(o))
}

/// Whether `o` is the object the source is attached to.
fn is_host(o: &Value) -> bool {
    kind(o) == Some("AttachedTo") && kind(args(o)) == Some("Source")
}

/// Whether the tests `v` ask for something in common with the source's host (CR 109.3): that host is
/// then the object changed in each of them.
fn shares_with_host(v: &Value) -> bool {
    let shares = |f: &Value| kind(f) == Some("Shares") && args(f).get("with").is_some_and(is_host);
    kind(v) == Some("AllOf") && matches!(args(v), Value::Arr(fs) if fs.iter().any(shares))
}

/// `v` with each reference to the source's host made binding `own`.
fn bind_host(v: &mut Value, own: u8) {
    if is_host(v) {
        *v = each_object::bound_ref(own);
        return;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(|x| bind_host(x, own)),
        Value::Obj(pairs) => pairs.iter_mut().for_each(|(_, x)| bind_host(x, own)),
        _ => {}
    }
}

/// Whether `v` holds the bare `ObjectRef::Affected` or an [`own_property`].
fn names_it(v: &Value, attached: bool) -> bool {
    own_property(v, attached)
        || attached && shares_with_host(v)
        || each_object::is_affected_ref(v)
        || match v {
            Value::Arr(xs) => xs.iter().any(|x| names_it(x, attached)),
            Value::Obj(pairs) => pairs.iter().any(|(_, x)| names_it(x, attached)),
            _ => false,
        }
}

/// `v` with each bare `ObjectRef::Affected` made binding `k`, and the object of each
/// [`own_property`] and of [`shares_with_host`] binding `own`.
fn bind(v: &mut Value, k: u8, own: u8, attached: bool) {
    if each_object::is_affected_ref(v) {
        *v = each_object::bound_ref(k);
        return;
    }
    if attached && shares_with_host(v) {
        bind_host(v, own);
    }
    let k = if own_property(v, attached) { own } else { k };
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(|x| bind(x, k, own, attached)),
        Value::Obj(pairs) => {
            for (name, x) in pairs {
                if k == own && attached && name == "object" {
                    *x = each_object::bound_ref(own);
                } else {
                    bind(x, k, own, attached);
                }
            }
        }
        _ => {}
    }
}

/// [`size`] once the numbers are known to read the object.
fn of(c: &Value, scope: &Scope) -> Result<Change, Refusal> {
    let k = each_object::fresh_binding()?;
    let (it, group) = match scope {
        Scope::This => (ObjRef::Source, None),
        Scope::Attached => (ObjRef::AttachedToSource, None),
        Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => (ObjRef::Bound(k), Some(filter)),
        _ => return Err(shape("pump of the affected object")),
    };
    let mut copy = c.clone();
    let own = k.checked_add(1).ok_or_else(|| shape("for each binding"))?;
    bind(&mut copy, k, own, *scope == Scope::Attached);
    let since = crate::fields::mark();
    let side = |s| args(&copy).get(s).unwrap_or(&Value::Null);
    // CR 105.2, 202.3: the walk reads a property of the object itself, whichever object that is.
    let made = each_object::with(k, it, || {
        each_object::with(own, ObjRef::Bound(own), || match kind(&copy) {
            Some("Pump") => numbers(side("power"), side("toughness")),
            _ => cda::counted_base(&copy).unwrap_or_else(|| Err(shape("variable cda"))),
        })
    })?;
    crate::fields::read_rewritten(since, c, &copy);
    Ok(match (made, group) {
        (Change::PumpExpr { power, toughness }, Some(g)) => Change::PumpExpr {
            power: less_itself(power, k, g),
            toughness: less_itself(toughness, k, g),
        },
        (c, _) => c,
    })
}

/// `n` with a count of each other object of a quality made the count of every one, less one for
/// each time it is added, when every object of `group` has that quality. Any other number is
/// itself.
fn less_itself(n: Num, k: u8, group: &Filter) -> Num {
    let (times, count) = match &n {
        Num::Expr(e) => match &**e {
            Expr::Mul(Num::Fixed(x), c) | Expr::Mul(c, Num::Fixed(x)) => (*x, c),
            _ => return n,
        },
        _ => (1, &n),
    };
    let Num::Count(s) = count else {
        return n;
    };
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = &**s
    else {
        return n;
    };
    let itself = Filter::Not(Box::new(Filter::SameObject(ObjRef::Bound(k))));
    let mut asked = atoms(filter);
    let all = asked.len();
    asked.retain(|f| **f != itself);
    let has = atoms(group);
    if asked.len() == all || !asked.iter().all(|f| has.contains(f)) {
        return n;
    }
    let every = Num::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(asked.into_iter().cloned().collect()),
    }));
    let sum = if times == 1 {
        every
    } else {
        Num::Expr(Box::new(Expr::Mul(Num::Fixed(times), every)))
    };
    // Wrong lowering (scenario mutant): the object counts itself.
    if crate::toggle::on("each-other-counts-itself") {
        return sum;
    }
    match times.checked_neg() {
        Some(own) => Num::Expr(Box::new(Expr::Add(Num::Fixed(own), sum))),
        None => n,
    }
}

/// The tests a filter asks, all of them.
fn atoms(f: &Filter) -> Vec<&Filter> {
    match f {
        Filter::AllOf(v) => v.iter().flat_map(atoms).collect(),
        Filter::Any => Vec::new(),
        f => vec![f],
    }
}
