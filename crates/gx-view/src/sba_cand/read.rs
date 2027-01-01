//! Read handle and pull helper for a current `sba_cand` region (09 "Flow").

use super::{BANS, Layout, OBJ_CHECKS, SEAT_CHECKS, SeatCheck, SeatSets};
use crate::derive::{self, Buffer, DeriveError, Program, Source, ViewId, Work};

pub(super) fn read_summary(b: &[u8]) -> u32 {
    let mut w = [0u8; 4];
    if let Some(s) = b.get(0..4) {
        w.copy_from_slice(s);
    }
    u32::from_le_bytes(w)
}

/// A read of a current `sba_cand` (what the `Sba` frame gathers from).
#[derive(Clone, Copy)]
pub struct SbaCand<'a> {
    bytes: &'a [u8],
    lay: Layout,
}

impl SbaCand<'_> {
    /// The summary word: a bit per non-empty SBA check; zero means no action (09).
    pub fn summary(&self) -> u32 {
        read_summary(self.bytes) & !BANS
    }
    /// Whether a check may have a candidate: the summary is not zero, or [`Self::has_bans`].
    pub fn marked(&self) -> bool {
        read_summary(self.bytes) != 0
    }
    /// Whether the program has a ban and an Aura for a player, so who has protection must be asked too
    /// (CR 702.16c).
    pub fn has_bans(&self) -> bool {
        read_summary(self.bytes) & BANS != 0
    }
    /// The seats that meet `check`, a bit per seat.
    pub fn seats(&self, check: SeatCheck) -> u8 {
        self.bytes
            .get(self.lay.seat(check as usize))
            .copied()
            .unwrap_or(0)
    }
    /// Every seat mask, in [`SeatCheck`] order, with the seat summary bits.
    pub fn seat_sets(&self) -> SeatSets {
        let mut masks = [0u8; SEAT_CHECKS];
        let at = self.lay.seat(0);
        if let Some(src) = self.bytes.get(at..at + SEAT_CHECKS) {
            masks.copy_from_slice(src);
        }
        SeatSets {
            masks,
            summary: self.summary() & seat_summary_mask(),
        }
    }
    /// Object SBA check `check`'s slot set (S bits, little-endian bytes); empty until built.
    pub fn slots(&self, check: usize) -> &[u8] {
        if check >= OBJ_CHECKS {
            return &[];
        }
        let at = self.lay.obj(check);
        self.bytes.get(at..at + self.lay.set_bytes).unwrap_or(&[])
    }
}

/// Summary bits of the seat checks.
pub const fn seat_summary_mask() -> u32 {
    ((1 << SEAT_CHECKS) - 1) << OBJ_CHECKS
}

/// Pulls `sba_cand` current (refreshing it if stale) and reads it: the
/// `Sba` frame's one call (09 "Flow": pull, then one compare on the summary).
pub fn pull<'d, G, D, P, W>(
    g: &G,
    d: &'d mut D,
    p: &P,
    w: &mut W,
) -> Result<SbaCand<'d>, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ViewId::SbaCand)?;
    let bytes = d.view().sba_cand;
    let lay = Layout::of(bytes.len()).ok_or(DeriveError::Mismatch)?;
    Ok(SbaCand { bytes, lay })
}
