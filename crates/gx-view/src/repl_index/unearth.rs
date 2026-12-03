//! The CR 702.84a unearth rules entries of `repl_index` (07 "Data"): one
//! mandatory `class::OTHER` leave-the-battlefield exile redirect per unearthed
//! permanent on the battlefield, ordered with every other replacement effect
//! via CR 616.1e and tracked in `rows.applied` per CR 614.5.
//!
//! Cost: one zone compare, then one free-mask check when no link row is live.

use super::{Build, NIL, ReplDef, class, entry_of, filter, flags, qual, routine};
use crate::derive::{DeriveError, Facts};
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneClass};

/// `LinkedAbilityRecord.link` code for an unearthed permanent (matches
/// `gx_core::control::activate::UNEARTHED_LINK`).
pub const UNEARTHED_LINK: u16 = 0x7F44;

/// Exec zone code for exile (matches `gx_core::exec::zone_code::EXILE`).
const ZONE_EXILE: u16 = 5;

/// The zone-move classes of unearth's leave-the-battlefield redirect: every
/// battlefield departure except `LeaveExile`, `Cease`, and `Enter`
/// (CR 702.84a: "exile it instead of putting it anywhere else").
pub const UNEARTH_ZQ: u16 = 1 << ZoneClass::Die as u16
    | 1 << ZoneClass::LeaveHand as u16
    | 1 << ZoneClass::LeaveLibrary as u16
    | 1 << ZoneClass::LeaveOther as u16;

/// The CR 702.84a unearth rules entry of one unearthed permanent: a mandatory
/// `class::OTHER` redirect to exile for any non-exile departure from the
/// battlefield.
pub const fn unearth_def() -> ReplDef {
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: UNEARTH_ZQ,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: flags::RULES,
        routine: routine::code(routine::REDIRECT, ZONE_EXILE),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// Fast path: whether any row of `links` is live (its bit in `links_free` is
/// clear). Handles partial tail words whose padding bits are 0.
#[inline]
pub fn has_live_links(links_free: &[u32], len: usize) -> bool {
    let Some((whole, rest)) = links_free.split_at_checked(len / 32) else {
        return links_free.iter().fold(u32::MAX, |a, &w| a & w) != u32::MAX;
    };
    let part = (1u32 << (len % 32)) - 1;
    whole.iter().fold(u32::MAX, |a, &w| a & w) != u32::MAX
        || rest.first().is_some_and(|&w| w & part != part)
}

/// Whether `slot` (at index `si`) is a live unearthed permanent on the
/// battlefield (CR 702.84a, 614.1a). Not gated on layer-6 ability loss or
/// face-down status.
#[inline]
pub fn unearth_here(facts: &Facts<'_>, slot: &Slot, si: usize) -> bool {
    if slot.zone != zone::battlefield(facts.n)
        || !has_live_links(facts.links_free, facts.links.len())
    {
        return false;
    }
    unearth_here_slow(facts, slot, si)
}

/// Same as [`unearth_here`] when the caller has already verified
/// [`has_live_links`] once for the pass.
#[inline]
pub(super) fn unearth_here_live(facts: &Facts<'_>, slot: &Slot, si: usize) -> bool {
    slot.zone == zone::battlefield(facts.n) && unearth_here_slow(facts, slot, si)
}

#[cold]
#[inline(never)]
fn unearth_here_slow(facts: &Facts<'_>, slot: &Slot, si: usize) -> bool {
    let owner = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let len = facts.links.len();
    for (w_idx, &word) in facts.links_free.iter().enumerate() {
        let base = w_idx * 32;
        if base >= len {
            break;
        }
        let mut live = !word;
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let i = base + b;
            if i >= len {
                break;
            }
            if facts
                .links
                .get(i)
                .is_some_and(|l| l.owner == owner && l.link == UNEARTHED_LINK)
            {
                return true;
            }
        }
    }
    false
}

/// Adds the CR 702.84a unearth entry of the permanent in slot `si`.
pub(super) fn add(b: &mut Build<'_>, slot: &Slot, si: usize) -> Result<(), DeriveError> {
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let def = unearth_def();
    b.add(&entry_of(&def, src, NIL), def.zq, Some(si))
}
