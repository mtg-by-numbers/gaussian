//! `gx-view::chars::granted` the activated abilities of the lower components of a merged permanent
//! (CR 702.140e): it has them of its own, as those of its top component, which
//! [`ability_face`](crate::chars::ability_face) names.
//!
//! They stand first in the one list of what an object has past its top component's face
//! ([`crate::act_sets::ability_at`]), so whoever lists, offers or pays with an ability reads them with
//! no question of its own. They are copiable values (CR 731.2a), so they come before all that layer 6
//! gives and a removal there takes them too (CR 613.1f). The other abilities of the components are read
//! where those of any face are ([`crate::chars::ability_faces`]).
//!
//! A counted stall, never a wrong play: an ability linked to another one (CR 607.1), whose rows name the
//! object and not the component, and two components of one card with an ability that counts its uses.
//!
//! Cost: a program with no mutate card pays one test of a program flag.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Granted abilities").

use super::super::{ID, printed_face, trace};
use crate::act_sets::MAX_ABILITIES;
use crate::ce::part::{Op, Program, copy_val};
use crate::derive::{self, DeriveError, Facts};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;

/// Records on each merged permanent of `set` the activated abilities of its lower components that work
/// on the battlefield. `walk` holds the values after layer 1.
#[cold]
#[inline(never)]
pub(in crate::chars) fn components(
    (f, prog): (&Facts<'_>, &dyn Program),
    (walk, set): (&[ChEntry], &[u32]),
    grants: &mut [u32],
    mut visit: Option<&mut trace::Visit<'_>>,
) -> Result<(), DeriveError> {
    for si in derive::members(set) {
        let (Some(x), Some(slot)) = (walk.get(si), f.slots.get(si)) else {
            continue;
        };
        let Some(top) = own_top(prog, slot, x) else {
            continue;
        };
        let me = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        };
        let by = (me.to_u32(), slot.timestamp);
        let lower = || crate::chars::lower_faces(prog, f.piles, slot);
        for (nth, at) in lower().enumerate() {
            let twice = top == at || lower().take(nth).any(|o| o == at);
            let has = (0..MAX_ABILITIES).map_while(|i| prog.ability(at.0, at.1, i));
            for ab in has.filter(|ab| ab.zone == 0) {
                if ab.is_linked() || (twice && ab.costs.iter().any(counts_uses)) {
                    return Err(DeriveError::Capacity(ID));
                }
                super::grant(grants, si, ab.effect.routine)?;
                if let Some(trace::Visit::Layer6(target, visit)) = visit.as_deref_mut() {
                    let reaches = *target == si;
                    let step =
                        trace::L6Step::given(Op::GrantActivated, ab.effect.routine, reaches, by);
                    visit(trace::L6Step { own: true, ..step });
                }
            }
        }
    }
    Ok(())
}

/// The top component's face of a face-up merged permanent that shows it. `None` for any other: a copy
/// effect gave it another card's values in place of all its components' (CR 707.2).
fn own_top(prog: &dyn Program, slot: &Slot, x: &ChEntry) -> Option<(u16, u8)> {
    if slot.pile == 0 || slot.status & gx_state::zone::status::FACE_DOWN != 0 {
        return None;
    }
    let top = (slot.card, printed_face(prog, slot.card, slot.face));
    let shown = copy_val::card(x.copy);
    (top == (shown, printed_face(prog, shown, copy_val::face(x.copy)))).then_some(top)
}

/// Whether `leg` counts how often its ability was used: the mark names the ability and the object.
fn counts_uses(leg: &gx_prog::spell::Leg) -> bool {
    leg.part().does == gx_prog::part::Does::Mark
}
