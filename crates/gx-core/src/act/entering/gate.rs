//! The grant gate of `act::entering` (07 "Algorithms", CR 614.1c, 614.12):
//! whether any permanent on the battlefield carries entry grants at all.
//!
//! The entering pass ([`super::grant`]) is what costs: it pulls `chars`, walks
//! the battlefield and tests each grant against the object entering. A program
//! that merely *has* grant cards pays that pass for every entering move, even
//! when its only such card sits in a library. The gate answers the cheap
//! question first, off the slots and their copiable values, in one walk of the
//! battlefield segment and with no `chars` pull; it is a superset — phasing,
//! face-down status, lost abilities and control are `apply`'s to decide — so a
//! permanent it lets through that grants nothing still decides exactly.
//!
//! One case it must not miss: a layer-1a copy effect gives a permanent another
//! card's face inside `chars` alone (CR 613.2a, 707.2), so a piece that copies
//! a granter carries grants its own slot does not name. While the store holds
//! such an effect the gate opens for every battlefield move.
//!
//! Cost: a program with no grant pays nothing (the caller tests
//! `has_entry_grants()` first); otherwise one `ce` free-mask read, and when no
//! copy effect is in use one walk of the battlefield with two
//! `Program::entry_grants` reads per slot at worst, the second only for a
//! token or copy.

use gx_prog::enter::Grant;
use gx_state::event::emit::patch::any_part;
use gx_state::event::{EmitStore, Regions};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::ce::part::{Program, copy_val, layer, zone_bit};
use gx_view::chars;

/// Whether some battlefield slot's face carries entry grants (CR 614.1c,
/// 614.12): the gate on an entering move's grant pass. Out of line: it runs at
/// most once per batch, and inlining its walk into [`super::scan_move`]'s
/// early exit (the rows leaving the battlefield) costs more than it saves.
#[inline(never)]
pub(super) fn battlefield_grants<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program) -> bool {
    let r = g.regions();
    // A layer-1a copy gives a permanent another card's face inside `chars`
    // alone (CR 613.2a, 707.2), so while one is in effect any permanent may
    // be a granter: gate every battlefield move in.
    if copy_effects(&r, prog) {
        return true;
    }
    // Nor does a slot name the cards under the top of a merged permanent (CR 702.140e).
    if any_part(r.patches_free) {
        return true;
    }
    let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    if bf.iter().any(|&raw| {
        r.slots
            .get(usize::from(raw))
            .is_some_and(|s| slot_grants(prog, s))
    }) {
        return true;
    }
    prog.has_yard_entry_grants()
        && (0..r.n).any(|seat| {
            zone::segment(r.order, r.zones, r.index, zone::graveyard(seat))
                .iter()
                .any(|&raw| {
                    r.slots.get(usize::from(raw)).is_some_and(|s| {
                        s.zone == zone::graveyard(usize::from(s.owner()))
                            && slot_yard_grants(prog, s)
                    })
                })
        })
}

/// Whether the entry grants `grants` of `card` and `face` are graveyard-scoped:
/// an entry grant and a yard static row with no layer parts (CR 113.6b, 614.1c).
/// The one test both the gate and the entering pass use.
pub(super) fn is_yard_entry_grant(
    prog: &dyn Program,
    card: u16,
    face: u8,
    grants: &[Grant],
) -> bool {
    !grants.is_empty()
        && prog
            .statics(card, face)
            .iter()
            .any(|st| st.parts == 0 && st.zones & zone_bit::GRAVEYARD != 0)
}

/// Whether graveyard slot `s`'s card carries a graveyard-scoped entry grant.
fn slot_yard_grants(prog: &dyn Program, s: &Slot) -> bool {
    let face = chars::printed_face(prog, s.card, s.face);
    let grants = prog.entry_grants(s.card, face);
    is_yard_entry_grant(prog, s.card, face, grants)
}

/// The entry grants `card` and `face` apply from the battlefield (CR 614.1c,
/// 614.12): a graveyard-scoped grant is read from graveyards only, never from
/// the battlefield (CR 113.6b). The one test both the gate and the entering
/// pass use.
pub(super) fn battlefield_grants_of(prog: &dyn Program, card: u16, face: u8) -> &[Grant] {
    let face = chars::printed_face(prog, card, face);
    let grants = prog.entry_grants(card, face);
    if prog.has_yard_entry_grants()
        && is_yard_entry_grant(prog, card, face, grants)
        && !gx_state::mutant::on("yard-entry-grant-on-battlefield")
    {
        return &[];
    }
    grants
}

/// Whether the store holds a layer-1a copy effect (CR 613.2a, 707.2): an
/// in-use record whose first layer part is [`layer::L1A`], found off the
/// `ce` free mask. A permanent that entered as a copy (`BUILTIN_ENTRY_COPY_ROUTINE`) opens the
/// gate only when the card it copied carries entry grants, which its record's registers name.
#[inline(never)]
fn copy_effects<B: ?Sized>(r: &Regions<'_, B>, prog: &dyn Program) -> bool {
    let mut at = 0;
    for &word in &*r.ce_free {
        let mut used = !word;
        while used != 0 {
            let bit = used.trailing_zeros() as usize;
            used &= used - 1;
            if r.ce.get(at + bit).is_some_and(|rec| {
                gx_state::event::emit::record_layer(rec) == layer::L1A
                    && (rec.routine != gx_view::ce::BUILTIN_ENTRY_COPY_ROUTINE
                        || copied_grants(prog, copy_val::from_regs(rec.regs)))
            }) {
                return true;
            }
        }
        at += 32;
    }
    false
}

/// Whether the card and face the copy value `v` names carry entry grants (CR 614.1c, 707.2).
fn copied_grants(prog: &dyn Program, v: u32) -> bool {
    let (card, face) = (copy_val::card(v), copy_val::face(v));
    face & copy_val::PROFILE == 0 && !battlefield_grants_of(prog, card, face).is_empty()
}

/// Whether battlefield slot `s`'s face carries entry grants (CR 614.1c,
/// 614.12): its own card's printed face, and for a token or copy the copiable
/// values it carries (CR 111.4, 707.10) — a face-down profile names no card
/// and grants nothing (CR 708.2a).
#[inline(never)]
fn slot_grants(prog: &dyn Program, s: &Slot) -> bool {
    if !battlefield_grants_of(prog, s.card, s.face).is_empty() {
        return true;
    }
    if s.status & (zone::status::TOKEN | zone::status::COPY) == 0 || s.base == 0 {
        return false;
    }
    let (card, face) = (copy_val::card(s.base), copy_val::face(s.base));
    face & copy_val::PROFILE == 0 && !battlefield_grants_of(prog, card, face).is_empty()
}
