//! `gx-scenario::run::engine::mutant::core_link`: the wrong engines of the
//! CORE-2 lane. Seam stub (CORE-1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use std::any::Any;

group! {
    CoreLink;
    /// `LINKED_SET` ignores the value tag (CR 607.2a broken): every row of
    /// the link answers every source, so one exiler returns another's cards.
    ExiledWithAnySource,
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
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExiledWithAnySource, "gx-core::exec::linked"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook only, and no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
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
        }
        Ok(())
    }
}
