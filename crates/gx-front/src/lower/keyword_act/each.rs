//! `gx-front::lower::keyword_act::each`: the keyword actions done to objects (CR 701): one table row
//! per action, one reader for "this one" and for "each of these".
//!
//! `Keyword { action: { X: { object } }, actor }` names one object and `KeywordEach { action: "X",
//! actor, objects }` a set; both give the effect of X's row in [`TABLE`] per set of objects. The
//! object a trigger fired for is the one-member group of its event (CR 603.2). An actor other than
//! the ability's controller refuses `shape:keyword actor`, any other key `shape:keyword fields`.
//! "Is suspected" and "transformed" as a filter or a condition are `lower::transform::state`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::{obj_ref, set_list};
use super::super::{Refusal, kind, shape};
use super::{field, is_you};
use crate::json::Value;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::ObjSet;

/// An action's name in the data and what it does to a set of objects.
type Row = (&'static str, fn(ObjSet) -> Effect);

const TABLE: [Row; 12] = [
    ("Suspect", |s| act(KeywordAct::Suspect(s))),
    ("Unsuspect", |s| act(KeywordAct::Unsuspect(s))),
    ("Transform", Effect::Transform),
    ("Convert", Effect::Convert),
    ("Flip", Effect::Flip),
    // CR 723.3a, 723.3b.
    ("Prepare", Effect::Prepare),
    ("Unprepare", Effect::Unprepare),
    ("TurnFaceUp", |s| act(KeywordAct::TurnFaceUp(s))),
    // CR 709.5f, 709.5g.
    ("UnlockDoor", Effect::UnlockDoor),
    ("LockOrUnlockDoor", Effect::LockOrUnlockDoor),
    ("Unattach", |s| act(KeywordAct::Unattach(s))),
    ("BecomeBlocked", |s| match s {
        ObjSet::One(o) => Effect::BecomeBlocked(o),
        s => act(KeywordAct::BecomeBlocked(s)),
    }),
];

fn act(a: KeywordAct) -> Effect {
    Effect::KeywordAct(Box::new(a))
}

/// The effects of an action of [`TABLE`] in the arguments `a` of a `Keyword` (`is_each == false`)
/// or `KeywordEach` (`is_each == true`); `None` for another action.
pub(in crate::lower) fn lower(a: &Value, is_each: bool) -> Option<Result<Vec<Effect>, Refusal>> {
    let action = field(a, "action");
    // CR 702.99a: more than one instruction, and only of the spell itself.
    if is_each && action.str() == Some("Cipher") {
        return Some(sets(a, None).and_then(|s| super::cipher::lower(&s)));
    }
    let (name, make) = TABLE.iter().find(|(name, _)| {
        if is_each {
            action.str() == Some(*name)
        } else {
            action.get(name).is_some()
        }
    })?;
    Some(
        sets(a, if is_each { None } else { action.get(name) })
            .map(|v| v.into_iter().map(make).collect()),
    )
}

/// The objects acted on: `one`'s object, or the sets of `objects`.
fn sets(a: &Value, one: Option<&Value>) -> Result<Vec<ObjSet>, Refusal> {
    let keys = super::super::statics::check_keys;
    let known = match one {
        Some(x) => keys(a, &["action", "actor"]).and_then(|()| keys(x, &["object"])),
        None => keys(a, &["action", "actor", "objects"]),
    };
    if known.is_err() {
        return Err(shape("keyword fields"));
    }
    if !is_you(field(a, "actor")) {
        return Err(shape("keyword actor"));
    }
    let Some(x) = one else {
        let mut sets = Vec::new();
        set_list(field(a, "objects"), &mut sets)?;
        return Ok(sets);
    };
    let object = field(x, "object");
    Ok(vec![if kind(object) == Some("EventSubject") {
        ObjSet::EventGroup
    } else if kind(object) == Some(crate::lower::lanes::m1p_delayed::HELD_SET) {
        ObjSet::Held
    } else {
        ObjSet::One(obj_ref(object)?)
    }])
}
