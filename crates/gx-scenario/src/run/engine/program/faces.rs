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

/// The row's `split` bits: aftermath on a split def (CR 702.127a).
pub(super) fn split_flags(w: &FaceNames, layout: u8) -> u8 {
    if w.aftermath && layout == gx_view::ce::part::layout::SPLIT {
        gx_view::ce::part::split::AFTERMATH
    } else {
        0
    }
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
        let transforming =
            d.faces.layout.as_deref() == Some("transforming") && mutation != Mutation::FacesIgnored;
        let drop_back = mutation
            == Mutation::Cr2Pwbattle(super::mutant::cr2_pwbattle::M::SiegeBackFaceUncastable);
        if transforming && let Some(&back) = faces.first() {
            // CR 712.8a, 310.12b: a transforming back face has no mana cost
            // (`no_cost` stays true), but non-land back faces still have a
            // spell row so they can be cast transformed without paying mana.
            const LAND: u16 = 1 << 8;
            if let Some(br) = p.rows.get_mut(back)
                && br.face.types & LAND == 0
            {
                br.spell = !drop_back;
            }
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
    p.aftermath = p.rows.iter().any(|r| r.split != 0);
    Ok(())
}
