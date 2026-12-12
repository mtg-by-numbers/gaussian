//! Whether a change can move a counted size or a static condition (CR 604.3,
//! 611.3a), and the changed slots neither reads: a counted board is not
//! walked again for them (06 "Incremental behaviour").

use crate::ce::part::zone_bit;
use crate::ce::{self, head};
use crate::chars::{HEADER_INPUTS, entry_at, field, sig, sig_of};
use crate::derive::{self, Facts, Parts, Program, dynamic};
use gx_state::event::emit::commander;
use gx_state::zone;

/// Whether slot `si` is outside everything a counted size or a condition
/// reads, both now and when `chars`, the committed entries, last walked it:
/// on the stack (CR 405.1) or free each time.
///
/// What they read is the battlefield, the graveyards, the length of a hand
/// and the cards exiled with a source, so a slot that was in none of them and
/// is in none of them moves no count. Hand, library, command and exile do not
/// qualify: a card that left a hand shortened it. A commander is read in
/// every zone (its mana value, CR 903.3), so its slot never qualifies. A slot
/// used for something else between two walks is judged by its two ends, as
/// the walks are.
pub(crate) fn unread(f: &Facts<'_>, chars: &[u8], si: usize) -> bool {
    let Some(slot) = f.slots.get(si) else {
        return false;
    };
    if slot.zone != zone::NONE && slot.zone != zone::stack(f.n)
        || commander::index_of(slot.cmdr).is_some()
    {
        return false;
    }
    let was = field(sig_of(&entry_at(chars, si)), sig::ZONE, 8) as u8;
    was == 0 || was == zone_bit::STACK
}

/// Whether something a counted size or a full-walk condition reads may have
/// moved. A counted size (CR 604.3) reads the battlefield's zones, walked
/// types, controllers, subtypes, keywords and phasing, hand and graveyard
/// sizes and the departed seats; a condition (CR 611.3a) reads life,
/// commanders and control. Neither reads a status-only facet (tapped, combat,
/// control-since, stack; [`super::COUNT_READS`]) unless the count counts
/// untapped objects, which sets `STATUS_SCOPE` and puts the slot in `set`. So
/// with every slot of `set` [`unread`], no `added` entry, no departure (CR
/// 800.4a) and no dirty dynamic-condition facet, nothing a full walk reads
/// moved. A dependency among layer-2 control entries (#1622) is decided over
/// the battlefield by any walk, so it asks for it whatever slot changed.
#[cold]
#[inline(never)]
pub(super) fn counts_moved(
    prog: &dyn Program,
    f: &Facts<'_>,
    parts: &Parts<'_>,
    set: &[u32],
    (nonempty, added): (bool, bool),
) -> bool {
    let (orders, chars) = (&*parts.ce_orders, &*parts.chars);
    let control = ce::special(orders) & head::special::CONTROL_REACHED != 0;
    added
        || (nonempty && (control || derive::members(set).any(|si| !unread(f, chars, si))))
        || (0..f.n).any(|seat| parts.dr.dirty_seat(seat) & HEADER_INPUTS != 0)
        || dynamic::dirty(&parts.dr, (orders, chars), f, prog)
}
