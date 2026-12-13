//! `gx-compile::routine::put_change`: "put target card onto the battlefield.
//! It is an enchantment in addition to its other types" (CR 611.2e, 614.12).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Library(Put { Set(One(Target(k))), Battlefield \| BattlefieldUnderOwner })`, then one or more `Continuous` on `TargetBecame(k)` | `BATCH_OPEN`; `PUT_ONTO_BATTLEFIELD rk, ...`; one `ADD_EFFECT #p, rk, #dur` each; `BATCH_CLOSE` | 611.2e, 614.12 |
//!
//! The put and the effects it is followed by are one batch, so the effect is
//! on the permanent when its entry is seen: a watcher of enchantments
//! entering sees an enchantment, and an entry that is not of a type the
//! effect takes away does not match it (`gx-core::exec::effect`,
//! `entering_in_batch`). Anything else leaves the lines as they were.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, reflexive};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::library::{Chosen, Dest, Library};

/// The target `k` whose object, as the put left it, `e` is a continuous effect on.
fn changed(e: Option<&Effect>) -> Option<u8> {
    match e {
        Some(Effect::Continuous(x)) => match &x.on {
            Recipient::Objects(ObjSet::One(ObjRef::TargetBecame(k))) => Some(*k),
            _ => None,
        },
        _ => None,
    }
}

/// The target `k` that `e` puts onto the battlefield.
fn put(e: Option<&Effect>) -> Option<u8> {
    let Some(Effect::Library(x)) = e else {
        return None;
    };
    match &**x {
        Library::Put {
            from: Chosen::Set(ObjSet::One(ObjRef::Target(k))),
            to: Dest::Battlefield | Dest::BattlefieldUnderOwner,
            ..
        } => Some(*k),
        _ => None,
    }
}

/// Compiles effect `i` of `list` through [`reflexive::step`], opening a batch
/// before a put that effects on its target follow and closing it after the last.
pub(super) fn step(
    list: &[Effect],
    i: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let at = |j: usize| list.get(j);
    // The put this effect belongs to: itself, or the one before the effects on its target.
    let (start, k) = match (put(at(i)), changed(at(i))) {
        (Some(k), _) => (Some(i), k),
        (None, Some(k)) => {
            let mut j = i;
            while j > 0 && changed(at(j - 1)) == Some(k) {
                j -= 1;
            }
            (j.checked_sub(1).filter(|&p| put(at(p)) == Some(k)), k)
        }
        _ => (None, 0),
    };
    let held = !t.batched && t.copy(k) == k && start.is_some();
    let first = held && start == Some(i);
    let last = held && changed(at(i + 1)) != Some(k);
    // A put with nothing to change on it stays as it was.
    if first && changed(at(i + 1)) != Some(k) {
        return reflexive::step(list, i, c, t);
    }
    if first {
        t.lines.push("BATCH_OPEN".into());
    }
    reflexive::step(list, i, c, t)?;
    if last {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}
