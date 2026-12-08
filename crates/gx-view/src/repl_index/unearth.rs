//! The CR 702.84a unearth rules entries of `repl_index` (07 "Data"): one
//! mandatory `class::OTHER` leave-the-battlefield exile redirect per unearthed
//! permanent on the battlefield, ordered with every other replacement effect
//! via CR 616.1e and tracked in `rows.applied` per CR 614.5.
//!
//! Cost: one zone compare and one facts-word load.

use super::{Build, NIL, ReplDef, class, entry_of, filter, flags, qual, routine};
use crate::derive::{DeriveError, Facts};
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneClass};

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

/// Whether `slot` (at index `si`) is a live unearthed permanent on the
/// battlefield (CR 702.84a, 614.1a): the battlefield test and one load of the
/// slot's facts word (D-ARCH1). Not gated on layer-6 ability loss or
/// face-down status.
#[inline]
pub fn unearth_here(facts: &Facts<'_>, slot: &Slot, si: usize) -> bool {
    slot.zone == zone::battlefield(facts.n)
        && facts
            .slot_facts
            .get(si)
            .is_some_and(|w| gx_state::facts::get(*w, gx_state::facts::UNEARTHED) != 0)
}

/// Whether any row of `links` is live (its bit in `links_free` is clear): the
/// fast path of the riot and chosen-mark reads. Handles partial tail words
/// whose padding bits are 0.
#[inline]
pub fn has_live_links(links_free: &[u32], len: usize) -> bool {
    let Some((whole, rest)) = links_free.split_at_checked(len / 32) else {
        return links_free.iter().fold(u32::MAX, |a, &w| a & w) != u32::MAX;
    };
    let part = (1u32 << (len % 32)) - 1;
    whole.iter().fold(u32::MAX, |a, &w| a & w) != u32::MAX
        || rest.first().is_some_and(|&w| w & part != part)
}

/// The indices of live rows of `links` (bits clear in `links_free`, below
/// `len`), lowest first: walks only set bits of `!word` instead of every row.
#[inline]
pub fn live_links(links_free: &[u32], len: usize) -> impl Iterator<Item = usize> + '_ {
    let words = len.div_ceil(32).min(links_free.len());
    links_free
        .get(..words)
        .into_iter()
        .flatten()
        .enumerate()
        .flat_map(move |(w, &word)| LiveLinks {
            live: !word,
            at: w * 32,
            len,
        })
}

struct LiveLinks {
    live: u32,
    at: usize,
    len: usize,
}

impl Iterator for LiveLinks {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        while self.live != 0 {
            let b = self.live.trailing_zeros() as usize;
            self.live &= self.live - 1;
            let i = self.at + b;
            if i < self.len {
                return Some(i);
            }
        }
        None
    }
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
