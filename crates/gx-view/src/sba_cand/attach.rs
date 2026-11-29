//! The attachment checks of `sba_cand` (CR 704.5m, 704.5n, 704.5p; 09
//! "Read-sets and write-sets": `ATTACH`, `CHARS_TYPES`, `CHARS_ABILITIES`).
//!
//! An attachment's legality reads its host, so a change of the host
//! re-tests the host's attach chain (the slot's `attach_head`, 01): the
//! cost is the host's attachments, zero for a host with none. What kind of
//! attachment an object is (Aura, Equipment, Fortification) comes from its
//! face (`Face::attach`), as `chars` holds no subtypes yet.

use super::{Facts, View, obj, on_battlefield, ty};
use crate::ce::part::{Program, attach};
use crate::chars;
use gx_state::store::ObjRef;

/// Battle, in `chars::types` (02-signature order).
const BATTLE: u16 = 1 << 1;
/// Enchantment.
const ENCHANTMENT: u16 = 1 << 5;
/// Land.
const LAND: u16 = 1 << 8;
/// The colours byte's W U B R G bits (02-signature).
const COLOURS: u8 = 0x1f;

/// The bit an illegal attachment of kind `kind` sets: an Aura goes to the
/// graveyard (704.5m); Equipment and Fortifications become unattached
/// (704.5n); anything else attached becomes unattached (704.5p).
const fn illegal(kind: u8) -> u32 {
    match kind {
        attach::AURA => 1 << obj::AURA,
        attach::EQUIPMENT | attach::FORTIFICATION => 1 << obj::EQUIPMENT,
        _ => 1 << obj::UNATTACHABLE,
    }
}

/// The attachment checks slot `si` (a permanent the checks see, with
/// `chars` entry `e`) meets now.
pub(super) fn bits(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    si: usize,
    e: &gx_state::store::d06_layers::ChEntry,
) -> u32 {
    let Some(s) = f.slots.get(si) else {
        return 0;
    };
    let types = chars::types(e);
    let unattached = s.attached == ObjRef::NONE.to_u32();
    // Only an enchantment can be an Aura: every other unattached object
    // needs no face read (the common case costs one compare).
    if unattached && types & ENCHANTMENT == 0 {
        return 0;
    }
    let kind = prog.face(s.card, s.face).attach;
    if unattached {
        return if kind == attach::AURA {
            1 << obj::AURA
        } else {
            0
        };
    }
    // CR 704.5p: a battle or creature attached to anything, or an object
    // that is no attachment, becomes unattached.
    if types & (ty::CREATURE | BATTLE) != 0 || kind == attach::NONE {
        return 1 << obj::UNATTACHABLE;
    }
    let host = f
        .resolve(s.attached)
        .filter(|&h| f.slots.get(h).is_some_and(|x| on_battlefield(f, x)));
    let Some(he) = host.and_then(|h| chars::get(v, h)) else {
        return illegal(kind);
    };
    let ht = chars::types(&he);
    let protected = chars::protection(&he) & chars::colours(e) & COLOURS != 0;
    let fits = match kind {
        attach::AURA => {
            let want = prog.face(s.card, s.face).enchant;
            ht & if want == 0 { ty::PERMANENT } else { want } != 0
        }
        attach::EQUIPMENT => ht & ty::CREATURE != 0,
        _ => ht & LAND != 0,
    };
    // CR 702.16c, 702.16d: protection from a quality the attachment has.
    if fits && !protected { 0 } else { illegal(kind) }
}
