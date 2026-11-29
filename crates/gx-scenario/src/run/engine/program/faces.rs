//! `gx-scenario::run::engine::program::faces`: `back`, `half` and `layout`
//! compiled: a row's layout and its other faces' rows (11 "Choosing a
//! face"; CR 709, 712, 715, 716). Under `FacesIgnored` every card has one
//! face of the normal layout.

use super::super::mutant::Mutation;
use super::ScenarioProgram;
use crate::dsl::{Def, FaceNames, LAYOUTS};

/// The row's layout (gx-view `ce::part::layout`).
pub(super) fn layout(w: &FaceNames, mutation: Mutation) -> u8 {
    w.layout
        .as_deref()
        .filter(|_| mutation != Mutation::FacesIgnored)
        .map_or(0, |w| {
            LAYOUTS.iter().find(|(n, _)| *n == w).map_or(0, |(_, v)| *v)
        })
}

/// Faces name other defs: resolved once every def has a row.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        let mut faces = Vec::new();
        for n in &d.faces.names {
            faces.push(p.def_of(n).ok_or((i, format!("face {n:?} has no def")))?);
        }
        if let Some(r) = p
            .rows
            .get_mut(i)
            .filter(|_| mutation != Mutation::FacesIgnored)
        {
            r.faces = faces;
        }
    }
    p.faced = p.rows.iter().any(|r| r.layout != 0);
    Ok(())
}
