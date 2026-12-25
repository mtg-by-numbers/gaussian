//! `gx-front::lower::each_object`: an instruction done for each object of a set (CR 608.2c, 608.2f).
//!
//! | Parser shape | IR |
//! |---|---|
//! | `ForEachObject { binding, objects, body }` over the targets of one word | the body once per target, `ObjectRef::Bound(binding)` read as that target, all passes one simultaneous batch (`ability::unions::acts`) |
//! | the same over any other set (a zone's, what an earlier step moved, the picks of an "X target" word) | [`Effect::ForEachObject`] with [`ObjRef::Bound`] |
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
pub const VERSION: &str = "each_object/1";

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Instruction::ForEachObject", "ObjectRef::Bound"];

thread_local! {
    /// The object each binding in scope names, innermost last.
    static BOUND: RefCell<Vec<(u8, ObjRef)>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with binding `k` naming `o`.
fn with<R>(k: u8, o: ObjRef, f: impl FnOnce() -> R) -> R {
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

fn lower(a: &Value) -> Result<Effect, Refusal> {
    let k = a.get("binding").and_then(Value::int);
    let k = k.and_then(|n| u8::try_from(n).ok());
    let k = k.ok_or_else(|| shape("for each binding"))?;
    let mut sets = Vec::new();
    super::filter::set_list(a.get("objects").unwrap_or(&Value::Null), &mut sets)?;
    let body = |o: ObjRef| {
        with(k, o, || {
            super::ability::body(a.get("body"), Vec::new()).map(|b| b.effects)
        })
    };
    let targets: Option<Vec<ObjRef>> = sets
        .iter()
        .map(|s| match s {
            ObjSet::One(o @ ObjRef::Target(_)) => Some(*o),
            _ => None,
        })
        .collect();
    if let Some(targets) = targets {
        // Wrong lowering (scenario mutant, CR 608.2c): the body runs for the first one only.
        let n = if crate::toggle::on("each-object-runs-once") {
            1
        } else {
            targets.len()
        };
        let passes: Vec<Vec<Effect>> = targets
            .into_iter()
            .take(n)
            .map(body)
            .collect::<Result<_, _>>()?;
        let mut one = super::ability::acts(passes);
        return Ok(one.remove(0));
    }
    let set = match <[ObjSet; 1]>::try_from(sets) {
        Ok([s]) => s,
        Err(v) => ObjSet::Union(v),
    };
    Ok(Effect::ForEachObject(Box::new(ForEachObj {
        binding: k,
        set,
        body: body(ObjRef::Bound(k))?,
    })))
}
