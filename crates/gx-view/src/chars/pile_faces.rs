//! The faces whose abilities an object has, one for an ordinary permanent and
//! every component's for a merged one (CR 702.140e, 731.2; `docs/hld/` "Data"
//! 11 pile). Its other characteristics come from the top component alone
//! (CR 731.2a), as layer 0 reads them (`copy::pile_layer0`).
//!
//! Cost: an ordinary slot costs one test of `slot.pile`; a merged one reads its
//! pile row once and each lower component once.

use super::copy::{ability_face, copies, printed_face};
use crate::ce::part::Program;
use crate::derive::{Facts, View};
use gx_state::event::emit::pile::{self, PILE_MERGE};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d11_copy_faces::Pile;
use gx_state::zone;

/// The faces of [`ability_faces`], top first.
#[derive(Clone)]
pub struct AbilityFaces<'a> {
    prog: &'a dyn Program,
    /// The face [`ability_face`] names: the top component's, or a copy's.
    top: Option<(u16, u8)>,
    /// The pile of a merged permanent that shows its abilities.
    pile: Option<&'a Pile>,
    /// The next lower component to yield (1 is the one under the top).
    next: usize,
}

/// The faces whose abilities the object in `slot` has (CR 702.140e): what
/// [`ability_face`] names, then, for a merged permanent, each component under
/// the top in pile order. A face-down permanent has none (CR 708.2a).
#[inline]
pub fn ability_faces<'a>(
    prog: &'a dyn Program,
    (copies, piles): (bool, &'a [Pile]),
    slot: &Slot,
    chars: &[u8],
    si: usize,
) -> AbilityFaces<'a> {
    let top = ability_face(prog, copies, slot, chars, si);
    // CR 707.2, 731.2a: a copy effect that came later replaced what every component gives.
    let own = || (slot.card, printed_face(prog, slot.card, slot.face));
    let pile = if slot.pile == 0 || top.is_none_or(|t| copies && t != own()) {
        None
    } else {
        merged(piles, slot)
    };
    AbilityFaces {
        prog,
        top,
        pile,
        next: 1,
    }
}

/// [`ability_faces`] past the first: what a merged permanent has of the components under its top. The
/// loops over every permanent read [`ability_face`] as if none were merged, and these faces apart.
#[cold]
pub fn lower_ability_faces<'a>(
    prog: &'a dyn Program,
    copies_piles: (bool, &'a [Pile]),
    slot: &Slot,
    chars: &[u8],
    si: usize,
) -> impl Iterator<Item = (u16, u8)> + use<'a> {
    ability_faces(prog, copies_piles, slot, chars, si).skip(1)
}

/// Each face whose abilities a permanent on the battlefield has ([`ability_faces`]), with the
/// permanent and its slot: who asks what the permanents do walks this.
#[inline]
pub fn field_faces<'a>(
    f: &Facts<'a>,
    v: &View<'a>,
    prog: &'a dyn Program,
) -> impl Iterator<Item = (u16, &'a Slot, (u16, u8))> + 'a {
    let (slots, with, chars) = (f.slots, (copies(v.ce_orders), f.piles), v.chars);
    let field = zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n));
    let of = move |&si: &u16| Some((si, slots.get(usize::from(si))?));
    field.iter().filter_map(of).flat_map(move |(si, s)| {
        ability_faces(prog, with, s, chars, si.into()).map(move |face| (si, s, face))
    })
}

/// The live merge pile of `slot`, if it has one.
#[cold]
#[inline(never)]
fn merged<'a>(piles: &'a [Pile], slot: &Slot) -> Option<&'a Pile> {
    piles
        .get(usize::from(slot.pile.saturating_sub(1)))
        .filter(|p| p.refs != 0 && p.flags & PILE_MERGE != 0)
}

/// The faces under the top of a merged permanent, in pile order (CR 702.140e);
/// none for any other slot. For `ce`, which builds before `chars` and so names
/// its own top face.
#[inline]
pub fn lower_faces<'a>(prog: &'a dyn Program, piles: &'a [Pile], slot: &Slot) -> AbilityFaces<'a> {
    AbilityFaces {
        prog,
        top: None,
        pile: if slot.pile == 0 {
            None
        } else {
            merged(piles, slot)
        },
        next: 1,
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
        let p = self.pile?;
        while self.next < usize::from(p.len).min(pile::MAX_COMPONENTS) {
            let c = pile::pile_comp(p, self.next);
            self.next += 1;
            // CR 708.2, 731.2e: a component that lies face down has no abilities.
            if pile::comp_flags(c) & pile::COMP_FACE_DOWN == 0 {
                let card = pile::comp_card(c);
                return Some((card, printed_face(self.prog, card, pile::comp_face(c))));
            }
        }
        None
    }
}
