//! Whether a change can move a counted size or a static condition (CR 604.3,
//! 611.3a), and the changed slots neither reads: a counted board is not
//! walked again for them (06 "Incremental behaviour").

use crate::ce::part::{COUNT_HAND, COUNT_YARDS, Op, zone_bit};
use crate::ce::{self, flag, head};
use crate::chars::{entry_at, field, sig, sig_of};
use crate::derive::{self, Facts, Parts, Program, dynamic};
use gx_state::event::emit::commander;
use gx_state::zone;

/// The zones every counted size and condition is taken to read ([`unread`]):
/// the battlefield, and exile for the cards a source exiled (CR 607.2a).
pub(crate) const ALWAYS: u8 = zone_bit::BATTLEFIELD | zone_bit::EXILE;

/// The zones ([`zone_bit`]) the counted sizes and conditions of the board read:
/// [`ALWAYS`], what the recorded conditions add ([`dynamic::zones`]), a hand
/// whose length is counted and the graveyards whose cards are (CR 604.3). A
/// full-walk entry that is neither a condition's nor one of the counts named
/// here reads every zone.
fn zones(prog: &dyn Program, orders: &[u8], ents: &[u8]) -> u8 {
    let mut z = dynamic::zones(orders, ents);
    for i in 0..ce::count_raw(orders) {
        if ce::scope_flags_at(ents, i).1 & flag::FULL_WALK == 0 {
            continue;
        }
        let e = ce::entry_from_bytes(ents.get(super::CeEntry::SIZE * i..).unwrap_or(&[]));
        let Some(p) = ce::part_of(prog, e.routine, e.part) else {
            return zone_bit::ALL;
        };
        match p.op {
            Op::SetPtCount | Op::ModPtCount => z |= count_zones(p.arg),
            op if op.is_pt_count() || ce::cond_at(ents, i) == 0 => return zone_bit::ALL,
            _ => {}
        }
    }
    z
}

/// Sets [`head::special::READS_HAND_STACK`] in `orders` when the entries `ents`
/// read cards in a hand or on the stack (CR 604.3, 611.3a): a counted size of a
/// hand, or a condition that reads either zone. `ce`'s build calls it once the
/// entries and the header's dynamic codes are written.
pub(crate) fn record_reads(prog: &dyn Program, orders: &mut [u8], ents: &[u8]) {
    if zones(prog, orders, ents) & (zone_bit::HAND | zone_bit::STACK) != 0 {
        let at = head::SPECIAL;
        let word = ce::special(orders) | head::special::READS_HAND_STACK;
        if let Some(b) = orders.get_mut(at..at + 4) {
            b.copy_from_slice(&word.to_le_bytes());
        }
    }
}

/// Whether the committed board reads a hand or the stack: one bit of the
/// header, kept by `ce`'s build. A card that leaves a hand for the stack changes
/// only what is read there, so a listing that judges a cast with its card on
/// the stack (CR 601.2c) asks it before it puts the card there. `v` is the
/// `chars` view after a pull.
pub fn board_reads_hand_or_stack(v: &derive::View<'_>) -> bool {
    ce::special(v.ce_orders) & head::special::READS_HAND_STACK != 0
}

/// The zones beside [`ALWAYS`] whose cards the count word `arg` reads (CR 604.3).
/// Every other flag narrows the permanents counted or reads a commander, whose
/// slot is always read ([`unread`]). The test
/// `every_count_follows_a_card_through_every_zone` tries each flag.
const fn count_zones(arg: u64) -> u8 {
    let mut z = 0;
    if arg & COUNT_HAND != 0 {
        z |= zone_bit::HAND;
    }
    if arg & COUNT_YARDS != 0 {
        z |= zone_bit::GRAVEYARD;
    }
    z
}

/// Whether slot `si` is outside everything a counted size or a condition
/// reads, both now and when `chars`, the committed entries, last walked it: in
/// no zone of `zones` ([`zone_bit`]), or free, each time.
///
/// A card drawn or cast moves no count of the battlefield. A card that left a
/// hand shortened it, so it moves one that reads a hand. A commander is read in
/// every zone (its mana value, CR 903.3), so its slot never qualifies. A slot
/// used for something else between two walks is judged by its two ends, as
/// the walks are.
pub(crate) fn unread(f: &Facts<'_>, chars: &[u8], zones: u8, si: usize) -> bool {
    let Some(slot) = f.slots.get(si) else {
        return false;
    };
    if commander::index_of(slot.cmdr).is_some() {
        return false;
    }
    let now = if slot.zone == zone::NONE {
        0
    } else {
        ce::zone_bit_of(slot.zone, f.n)
    };
    let was = field(sig_of(&entry_at(chars, si)), sig::ZONE, 8) as u8;
    (now | was) & zones == 0
}

/// Whether something a counted size or a full-walk condition reads may have
/// moved. A counted size (CR 604.3) reads the battlefield's zones, walked
/// types, controllers, subtypes, keywords and phasing, hand and graveyard
/// sizes and the departed seats; a condition (CR 611.3a) reads life,
/// commanders and control. Neither reads a status-only facet (tapped, combat,
/// control-since, stack; [`super::COUNT_READS`]) unless the count counts
/// untapped objects, which sets `STATUS_SCOPE` and puts the slot in `set`. So
/// with every slot of `set` [`unread`], no `added` entry, the departed seats as
/// `chars` last walked with them (CR 800.4a; `ce::walked_left`: a draw writes the
/// facet of a departure too) and no dirty dynamic-condition facet, nothing a full
/// walk reads moved. A dependency among layer-2 control entries (#1622) is decided over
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
    let (orders, ents, chars) = (&*parts.ce_orders, &*parts.ce_entries, &*parts.chars);
    let control = ce::special(orders) & head::special::CONTROL_REACHED != 0;
    let seen = || {
        let zones = zones(prog, orders, ents);
        derive::members(set).any(|si| !unread(f, chars, zones, si))
    };
    added
        || (nonempty && (control || seen()))
        || ce::walked_left(orders) != f.left
        || dynamic::dirty(&parts.dr, (orders, ents, chars), f, prog)
}
