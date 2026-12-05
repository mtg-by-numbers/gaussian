//! `gx-scenario::run::engine::mutant::core_link`: the wrong engines of the
//! CORE-2 lane. Seam stub (CORE-1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::store::ObjRef;
use gx_state::zone;
use std::any::Any;

group! {
    CoreLink;
    /// `LINKED_SET` ignores the value tag (CR 607.2a broken): every row of
    /// the link answers every source, so one exiler returns another's cards.
    ExiledWithAnySource,
    /// The tag ignores the incarnation (CR 400.7 broken): a row whose source
    /// is a new object is re-aimed at it, so the returned exiler still finds
    /// the cards the old object exiled.
    ExiledWithKeepsOldTag,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExiledWithAnySource,
        &["607.1", "607.2a", "406.6"],
        &["each-exiler-returns-only-what-it-exiled"],
    ),
    (
        M::ExiledWithKeepsOldTag,
        &["607.2a", "400.7"],
        &["a-returned-exiler-is-a-new-object-with-no-exiles"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExiledWithAnySource, "gx-core::exec::linked"),
    (M::ExiledWithKeepsOldTag, "gx-core::exec::linked"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook only, and no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

/// The tag `LINK` writes: the slot and the low four incarnation bits.
fn tag(o: ObjRef) -> u16 {
    (o.slot & 0x0FFF) | ((o.incarnation & 0x000F) << 12)
}

/// The used rows of the card-ability link range: `LINK` and `HIDEAWAY`
/// write ids below `0x0100` (CR 607.1).
fn link_rows<G: Layout>(g: &mut Game<G>) -> Vec<usize> {
    let r = g.g.regions();
    gx_core::marks::used_rows(r.links_free, r.links.len())
        .filter(|&i| r.links.get(i).is_some_and(|rec| rec.link <= 0x00FF))
        .collect()
}

impl Hooks for M {
    /// CR 607.2a broken: the value tag is ignored, so every row of the link
    /// reads as every source's (all of them collapsed onto one tag).
    /// CR 400.7 broken: a row whose tag names a slot that has moved on is
    /// re-aimed at the object there now, so it outlives its source.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let rows = link_rows(g);
        let r = g.g.regions();
        match self {
            M::ExiledWithAnySource => {
                let Some(value) = rows.first().and_then(|&i| r.links.get(i)).map(|x| x.value)
                else {
                    return Ok(());
                };
                for &i in &rows {
                    if let Some(rec) = r.links.get_mut(i) {
                        rec.value = value;
                    }
                }
            }
            M::ExiledWithKeepsOldTag => {
                for &i in &rows {
                    let Some(rec) = r.links.get_mut(i) else {
                        continue;
                    };
                    if rec.value == 0 {
                        continue;
                    }
                    let slot = usize::from(rec.value & 0x0FFF);
                    let Some(s) = r.slots.get(slot) else {
                        continue;
                    };
                    let now = ObjRef {
                        slot: slot as u16,
                        incarnation: s.incarnation,
                    };
                    if s.zone != zone::NONE && tag(now) != rec.value {
                        rec.value = tag(now);
                    }
                }
            }
        }
        Ok(())
    }
}
