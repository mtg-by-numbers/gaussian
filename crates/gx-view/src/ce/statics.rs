//! `gx-view::ce`'s static-ability half of the build: every part of every
//! static ability whose source is in a zone it functions in (CR 604.5, 604.6,
//! 611.3), plus the CR 122.1j hone counter's built-in part.
//!
//! A static's entry goes with its source (CR 604.7, 611.3b: no LKI), so this
//! pass reads the slots below the high-water mark and nothing else. Entries
//! are numbered by `effect`, the builder's run counter over the records and
//! these statics together (613.7 tie-break).

use super::build::Builder;
use super::quiet::{cond_reserve, cond_state};
use super::{ID, head, hone, push_static_parts, zone_bit_of};
use crate::derive::{DeriveError, Facts, Program};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Whether the card in `slot` may have a static that functions there: it is
/// no free slot, phased out or face down, and a card in a seat's library, hand
/// or graveyard (the zones below the battlefield's, `zone::battlefield`) is one
/// `named` has a static for (`Program::statics_off_field`; `None` knows
/// nothing). Most slots of a game stop at the last test.
#[inline]
fn may_function(named: Option<&[u64]>, slot: &Slot, n: usize, hidden: u16) -> bool {
    let here = |w: &[u64]| {
        let word = w.get(usize::from(slot.card / 64)).copied().unwrap_or(0);
        word >> (slot.card % 64) & 1 != 0
    };
    slot.zone != gx_state::zone::NONE
        && slot.status & hidden == 0
        && (slot.zone >= gx_state::zone::battlefield(n) || named.is_none_or(here))
}

#[inline(never)]
pub(super) fn add(
    f: &Facts<'_>,
    prog: &dyn Program,
    b: &mut Builder<'_>,
    first: usize,
    effects: usize,
) -> Result<(), DeriveError> {
    // CR 702.136a: riot's haste, an effect its mark carries.
    let mut effect = super::riot::add(b, prog, f, first, effects)?;
    // A phased-out permanent's statics do not function (702.26b), and a
    // face-down one has none of its printed abilities (708.2a).
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let conds = prog.has_static_conds();
    let (monarch, blessing) = cond_state(f, conds);
    b.special |= (u32::from(monarch) * head::special::MONARCH)
        | (u32::from(blessing) << head::special::BLESSING_SHIFT);
    let mut bases = 0u8;
    // A program with no static ability answers no slot's statics: one flag
    // test, not one lookup per slot (`Program::has_statics`).
    let statics_on = prog.has_statics();
    let off_field = prog.statics_off_field();
    for (si, slot) in f.slots.iter().take(f.slot_high).enumerate() {
        // Cheapest tests first: most slots are free or hold a card with no
        // statics, and the zone bit is only needed for one that has some.
        // A store controller still away from its base (`ctl_base`) keeps
        // the control bit on after the last control effect ends, so the
        // store follows layer 2 back (CR 613.1b): one OR per slot. Only the
        // low nibble is the base; the high one is reserved (D8).
        bases |= slot.ctl_base;
        // CR 122.1j: a hone counter on an attached Equipment pumps the
        // creature it equips, a built-in layer-7c effect that is the
        // counter's, not a static ability of the slot (`hone::here` tests the
        // attach link first: one load for every slot that has none).
        if slot.zone != gx_state::zone::NONE && slot.status & hidden == 0 && hone::here(f, slot) {
            if effect >= effects {
                return Err(DeriveError::Capacity(ID));
            }
            hone::add(b, prog, f, slot, si, effect as u16)?;
            effect += 1;
        }
        if !statics_on || !may_function(off_field, slot, f.n, hidden) {
            continue;
        }
        let face = crate::chars::printed_face(prog, slot.card, slot.face);
        let statics = prog.statics(slot.card, face);
        if statics.is_empty() {
            continue;
        }
        let here = zone_bit_of(slot.zone, f.n);
        if here == 0 {
            continue;
        }
        let src = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        };
        let level = if prog.has_class_levels() {
            gx_state::event::emit::class_level(slot.ctl_base)
        } else {
            0
        };
        let cases = prog.has_cases();
        let solved = cases && gx_state::event::emit::is_solved(slot.ctl_base);
        for (idx, st) in statics.iter().enumerate() {
            if level != 0 && level < prog.static_min_level(slot.card, face, idx as u8) {
                continue;
            }
            if cases && !solved && prog.static_requires_solved(slot.card, face, idx as u8) {
                continue;
            }
            let zones = crate::emblem::static_zones(st.zones, slot, prog, f.n);
            if zones & here == 0 {
                continue;
            }
            let Some(reserve) = (!conds).then_some(0).or_else(|| {
                cond_reserve(
                    f,
                    prog,
                    (si, slot),
                    (face, idx as u8),
                    monarch,
                    &mut b.dyn_codes,
                )
            }) else {
                continue;
            };
            if effect >= effects {
                return Err(DeriveError::Capacity(ID));
            }
            push_static_parts(
                prog,
                b,
                st,
                (src.to_u32(), slot.timestamp, zones),
                (effect as u16, reserve),
            )?;
            effect += 1;
        }
    }
    b.special |= (u32::from(bases & 0xF != 0) * head::special::CONTROLS)
        | (u32::from(b.dyn_codes != 0) * head::special::DYNAMIC);
    Ok(())
}
