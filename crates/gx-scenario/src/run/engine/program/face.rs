//! `gx-scenario::run::engine::program::face`: `keywords`, `colour`,
//! `protection` and `landwalk` on the def's layer-0 face, as the mutation
//! reads them (02 "Keyword bits"; CR 105.1, 702.16a, 702.14a).

use super::super::mutant::Mutation;
use crate::dsl::FaceWords;
use gx_view::ce::part::Face;

/// Writes the face's keywords, colours, protection and landwalk.
pub(super) fn build(face: &mut Face, w: &FaceWords, mutation: Mutation) {
    face.keywords = w.keywords & !mutation.dropped_keywords();
    // Devoid is a characteristic-defining ability: colourless (CR 702.114a, 604.3).
    face.colours = if face.keywords & gx_view::chars::kw::DEVOID != 0 {
        0
    } else {
        w.colours
    };
    face.protection = if mutation == Mutation::ProtectionEverythingIgnored {
        w.protection & !gx_view::chars::PROTECTION_EVERYTHING
    } else {
        w.protection
    };
    face.landwalk = if mutation == Mutation::LandwalkIgnored {
        0
    } else {
        w.landwalk
    };
    if mutation == Mutation::NoProtection {
        face.protection = 0;
        face.keywords &= !gx_view::chars::kw::PROTECTION;
    }
}
