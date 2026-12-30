//! Whether a change can move a counted size or a static condition (CR 604.3,
//! 611.3a), and the changed slots neither reads: a counted board is not
//! walked again for them (06 "Incremental behaviour").

use crate::ce::part::{COUNT_HAND, COUNT_YARDS, Op, static_cond, zone_bit};
use crate::ce::{self, flag, head};
use crate::chars::{entry_at, field, sig, sig_of};
use crate::derive::{self, Facts, Parts, Program, dynamic};
use gx_prog::count::{
    AGG_MAX_POWER, COUNT_CMDR_MV, COUNT_DISTINCT_SHIFT, COUNT_HAND_ALL, COUNT_HAND_HOST, amount,
    amount_linked, amount_of, of_chosen_player,
};
use gx_state::event::chars_field as cf;
use gx_state::event::emit::{ce_scope, commander};
use gx_state::zone;

/// The zones every counted size and condition is taken to read ([`unread`]):
/// the battlefield, and exile for the cards a source exiled (CR 607.2a).
pub(crate) const ALWAYS: u8 = zone_bit::BATTLEFIELD | zone_bit::EXILE;

/// The zones ([`zone_bit`]) the counted sizes and conditions of the board read:
/// [`ALWAYS`], what the recorded conditions add ([`dynamic::zones`]), a hand
/// whose length is counted and the graveyards whose cards are (CR 604.3). A
/// full-walk entry that is neither a condition's nor one of the counts named
/// here reads every zone.
fn zones(f: &Facts<'_>, prog: &dyn Program, orders: &[u8], ents: &[u8]) -> u8 {
    let mut z = dynamic::zones(f, prog, orders, ents);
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
            Op::GrantActivatedOf => {
                z |= count_zones(p.arg);
                if p.arg & gx_prog::count::SET_TOP_LIBRARY != 0 {
                    z |= zone_bit::LIBRARY;
                }
            }
            Op::GrantStatic | Op::GrantKeywordsOf => return zone_bit::ALL,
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
pub(crate) fn record_reads(f: &Facts<'_>, prog: &dyn Program, orders: &mut [u8], ents: &[u8]) {
    if zones(f, prog, orders, ents) & (zone_bit::HAND | zone_bit::STACK) != 0 {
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

/// Whether a counted size or a condition of the committed board reads the cards of `zone`, by a walk of the entries:
/// the question [`board_reads_hand_or_stack`] answers for a hand by one bit. A board whose entries count nothing reads
/// none, exile among them. `v` is the `chars` view after a pull.
pub fn board_reads_zone(f: &Facts<'_>, prog: &dyn Program, v: &derive::View<'_>, zone: u8) -> bool {
    let (orders, ents) = (v.ce_orders, v.ce_entries);
    (0..ce::count_raw(orders)).any(|i| ce::scope_flags_at(ents, i).1 & flag::FULL_WALK != 0)
        && zones(f, prog, orders, ents) & ce::zone_bit_of(zone, f.n) != 0
}

/// Whether an entry's condition or filter may read power or toughness: a host's
/// filter (CR 611.3a) or a part's filter, so a change of either is no change of
/// power or toughness alone.
fn reads_pt(prog: &dyn Program, e: &super::CeEntry, cond: u8) -> bool {
    matches!(
        cond,
        static_cond::HOST_MATCHES | static_cond::SOURCE_MATCHES | static_cond::COMPOUND
    ) || (prog.has_part_filters()
        && ce::scope_filter(prog, e).is_some_and(|f| f.chars_reads & cf::CHARS_PT != 0))
}

/// The characteristics fields a card's move from the hand of `seat` to the stack can
/// change on the committed board (CR 601.2a, 604.3, 611.3a): none when the board
/// reads neither zone, [`cf::CHARS_PT`] when every entry that reads them is a
/// counted power or toughness of a hand and no entry's condition or filter reads
/// power or toughness (so no other field follows from it), and every field
/// otherwise. `v` is the `chars` view after a pull. A listing whose target
/// filters read none of these fields has the same candidates with the card in
/// the hand, so it skips the trial move ([`board_reads_hand_or_stack`]).
///
/// For a counted power or toughness, `each` is given the slot of every object
/// it sets (a characteristic-defining or self-only part sets its source alone),
/// or [`WIDE`] for a part that reaches others, so the caller can ask whether
/// one of them could be a target.
pub fn hand_stack_writes(
    f: &Facts<'_>,
    prog: &dyn Program,
    v: &derive::View<'_>,
    seat: u8,
    each: &mut dyn FnMut(u16),
) -> cf::FieldMask {
    const ALL: cf::FieldMask = cf::FieldMask::MAX;
    let (orders, ents) = (v.ce_orders, v.ce_entries);
    if !board_reads_hand_or_stack(v) {
        return 0;
    }
    if dynamic::zones(f, prog, orders, ents) & MOVED != 0 {
        return ALL;
    }
    // The counts first: where they count another player's hand no filter is read.
    let (mut reads, mut others) = (false, false);
    for i in 0..ce::count_raw(orders) {
        if ce::scope_flags_at(ents, i).1 & flag::FULL_WALK == 0 {
            continue;
        }
        let Some((ours, theirs)) = counts_a_hand(f, prog, v, seat, i, each) else {
            return ALL;
        };
        reads |= ours;
        others |= theirs;
    }
    if !reads {
        return if others { 0 } else { ALL };
    }
    if (0..ce::count_raw(orders)).any(|i| reads_pt(prog, &entry(ents, i), ce::cond_at(ents, i))) {
        return ALL;
    }
    cf::CHARS_PT
}

/// The zones that a card leaves and enters as its cast begins (CR 601.2a).
const MOVED: u8 = zone_bit::HAND | zone_bit::STACK;

/// Entry `i` of the committed effects.
fn entry(ents: &[u8], i: usize) -> super::CeEntry {
    ce::entry_from_bytes(ents.get(super::CeEntry::SIZE * i..).unwrap_or(&[]))
}

/// Of the full-walk entry `i` for [`hand_stack_writes`]: whether it is a counted size that a card leaving the
/// hand of `seat` can change, and whether one that counts another player's hand alone; `None` when the
/// move can change more than a size. `each` is given what a size that the move can change sets.
fn counts_a_hand(
    f: &Facts<'_>,
    prog: &dyn Program,
    v: &derive::View<'_>,
    seat: u8,
    i: usize,
    each: &mut dyn FnMut(u16),
) -> Option<(bool, bool)> {
    let e = entry(v.ce_entries, i);
    let p = ce::part_of(prog, e.routine, e.part)?;
    let hand = count_zones(p.arg) & MOVED != 0;
    match p.op {
        Op::SetPtCount | Op::ModPtCount => {}
        Op::GrantActivatedOf if hand => return None,
        _ => return (ce::cond_at(v.ce_entries, i) != 0).then_some((false, false)),
    }
    let of = |s: usize| crate::chars::get(v, s).map_or(0, |x| x.controller());
    let theirs =
        hand && counts_own_hand(p.arg, p.ext) && crate::chars::controller_of(f, &e, of) != seat;
    let ours = hand && !theirs;
    if ours || of_sizes(p.arg) {
        let own = e.record == ce::NO_RECORD
            && e.scope == ce_scope::NONE
            && !p.filter.attached
            && (p.filter.self_only || p.cda);
        each(if own { e.src as u16 } else { WIDE });
    }
    Some((ours, theirs))
}

/// Whether the count `(arg, ext)` is of the hand of the player who controls the effect (CR 109.5).
const fn counts_own_hand(arg: u64, ext: u16) -> bool {
    arg & (COUNT_HAND | COUNT_HAND_HOST | COUNT_HAND_ALL | COUNT_CMDR_MV) == COUNT_HAND
        && !of_chosen_player(arg, ext)
}

/// Whether the count word `arg` is a number made of the sizes of objects (CR 208.1), one of which
/// can count a hand itself.
const fn of_sizes(arg: u64) -> bool {
    match amount_of(arg) {
        0 => arg >> COUNT_DISTINCT_SHIFT & 0x3F == AGG_MAX_POWER,
        n => amount_linked(n),
    }
}

/// The slot [`hand_stack_writes`] reports for a part that reaches objects
/// other than its source.
pub const WIDE: u16 = u16::MAX;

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
    match amount_of(arg) {
        amount::HAND_MOST | amount::HANDS => z | zone_bit::HAND,
        amount::YARDS => z | zone_bit::GRAVEYARD,
        _ => z,
    }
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

/// Whether a slot of `set` is in a zone off the battlefield that a static's filter names (CR 611.3a), or was.
/// No count reads it, but that static reaches it, and is judged by its source as the layers stand when it
/// applies: one that loses its abilities in layer 6 still applies in layers 4 and 5 (CR 613.6). The
/// source's committed entry holds only that they are lost, so the source is walked beside the card; and a
/// dependency pair is ordered over all that it reaches (CR 613.8a). A program with no such static asks no entry.
#[cold]
#[inline(never)]
pub(super) fn scoped(prog: &dyn Program, f: &Facts<'_>, parts: &Parts<'_>, set: &[u32]) -> bool {
    use gx_prog::side::{ZONE_SCOPE, flag};
    // Engine point (CR 613.6): wrong, the card is walked alone.
    if prog.side_flags() & flag(ZONE_SCOPE) == 0
        || gx_state::mutant::on("zone-scope-forgets-the-lost-source")
    {
        return false;
    }
    let ents = &*parts.ce_entries;
    let zones = (0..ce::count_raw(&*parts.ce_orders)).fold(0, |z, i| {
        z | crate::chars::scope::widens_off_field(prog, ents, i)
    });
    zones != 0 && derive::members(set).any(|si| !unread(f, &*parts.chars, zones, si))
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
        let zones = zones(f, prog, orders, ents);
        derive::members(set).any(|si| !unread(f, chars, zones, si))
    };
    added
        || (nonempty && (control || seen()))
        || ce::walked_left(orders) != f.left
        || dynamic::dirty(&parts.dr, (orders, ents, chars), f, prog)
}
