//! The faces whose abilities an object has, one for an ordinary permanent and
//! every component's for a merged one (CR 702.140e, 731.2; `docs/hld/` "Data"
//! 11 patch). Its other characteristics come from the top component alone
//! (CR 731.2a). The lower ones stand in the patch chain of its copiable value,
//! so whatever copies the permanent has them too (CR 707.2).
//!
//! Cost: an object whose copiable value has no patch costs one test of it;
//! any other reads its chain once.

use super::copy::{ability_face, copies, copy_value, printed_face};
use crate::ce::part::{Program, copy_val};
use crate::derive::{Facts, View};
use gx_state::event::emit::patch::{self, Chain};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone;

/// The faces of [`ability_faces`], top first.
#[derive(Clone)]
pub struct AbilityFaces<'a> {
    prog: &'a dyn Program,
    /// The face [`ability_face`] names: the top component's, or a copy's.
    top: Option<(u16, u8)>,
    /// The patches of the copiable value it is of, the lower components among them.
    lower: Chain<'a>,
}

/// The faces whose abilities the object in `slot` has (CR 702.140e): what
/// [`ability_face`] names, then each component under the top of the merged
/// permanent that it is or copies. A face-down permanent has none (CR 708.2a).
#[inline]
pub fn ability_faces<'a>(
    prog: &'a dyn Program,
    (copies, patches): (bool, &'a [Patch]),
    slot: &Slot,
    chars: &[u8],
    si: usize,
) -> AbilityFaces<'a> {
    let top = ability_face(prog, copies, slot, chars, si);
    let shown = if copies {
        copy_value(chars, si)
    } else {
        slot.base
    };
    let id = if top.is_some() {
        copy_val::patch(shown)
    } else {
        0
    };
    AbilityFaces {
        prog,
        top,
        lower: patch::chain(patches, id),
    }
}

/// [`ability_faces`] past the first: what a merged permanent, or a copy of one, has of the components under
/// its top. The loops over every permanent read [`ability_face`] as if none were merged, and these faces apart.
#[cold]
pub fn lower_ability_faces<'a>(
    prog: &'a dyn Program,
    copies_patches: (bool, &'a [Patch]),
    slot: &Slot,
    chars: &[u8],
    si: usize,
) -> impl Iterator<Item = (u16, u8)> + use<'a> {
    let mut faces = ability_faces(prog, copies_patches, slot, chars, si);
    faces.top = None;
    faces
}

/// Each face whose abilities a permanent on the battlefield has ([`ability_faces`]), with the
/// permanent and its slot: who asks what the permanents do walks this.
#[inline]
pub fn field_faces<'a>(
    f: &Facts<'a>,
    v: &View<'a>,
    prog: &'a dyn Program,
) -> impl Iterator<Item = (u16, &'a Slot, (u16, u8))> + 'a {
    let (slots, with, chars) = (f.slots, (copies(v.ce_orders), f.patches), v.chars);
    let field = zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n));
    let of = move |&si: &u16| Some((si, slots.get(usize::from(si))?));
    field.iter().filter_map(of).flat_map(move |(si, s)| {
        ability_faces(prog, with, s, chars, si.into()).map(move |face| (si, s, face))
    })
}

/// The faces under the top of the merged permanent whose copiable value names patch `id` (CR 702.140e);
/// none for any other object. The top is whatever face the value names.
#[inline]
pub fn lower_faces<'a>(prog: &'a dyn Program, patches: &'a [Patch], id: u8) -> AbilityFaces<'a> {
    AbilityFaces {
        prog,
        top: None,
        lower: patch::chain(patches, id),
    }
}

/// Every face that the copiable value `v` gives the abilities of, the one it shows first (CR 707.2, 702.140e);
/// none for a face-down profile (CR 708.2a). For what a reader keeps by face: the number of a keyword, its quality.
#[inline]
pub fn value_faces<'a>(prog: &'a dyn Program, patches: &'a [Patch], v: u32) -> AbilityFaces<'a> {
    let (card, face) = (copy_val::card(v), copy_val::face(v));
    let shown = face & copy_val::PROFILE == 0;
    AbilityFaces {
        prog,
        top: shown.then(|| (card, printed_face(prog, card, face))),
        lower: patch::chain(patches, if shown { copy_val::patch(v) } else { 0 }),
    }
}

impl AbilityFaces<'_> {
    /// Names `card` and `face` as the top whatever the slot hides (a wrong
    /// engine's face-down source that still triggers).
    pub fn show(&mut self, card: u16, face: u8) {
        self.top = Some((card, face));
    }
}

impl Iterator for AbilityFaces<'_> {
    type Item = (u16, u8);

    #[inline]
    fn next(&mut self) -> Option<(u16, u8)> {
        if let Some(t) = self.top.take() {
            return Some(t);
        }
        // Engine point (CR 702.140e): wrong, what the lower cards print is not read.
        if gx_state::mutant::on("merged-lower-texts-unread") {
            return None;
        }
        let (card, face) = self.lower.find_map(patch::part_of)?;
        Some((card, printed_face(self.prog, card, face)))
    }
}
