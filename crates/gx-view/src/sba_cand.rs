//! `gx-view::sba_cand`: objects and seats that may need a state-based action.
//!
//! Design: [09-sba.md](../../../docs/hld/09-sba.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The region is 09's part table in order (01 ledger row `sba_cand`):
//! the u32 summary word, 23 object slot sets of S bits, 6 seat masks of one
//! byte, then S/8 legend groups of 4 bytes. All little-endian bytes.
//!
//! Built today: the seat SBA checks that read no characteristics (CR 704.5a,
//! 704.5b, 704.5c, 704.6c). Each is a pure function of the store, re-tested
//! on a refresh only for seats whose dirty facets meet its read-set (09
//! "Refresh"). The object checks, 704.6a, 704.6b and the legend groups are
//! not built: their sets stay empty.

use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Refresh, Source, ViewId, Work, seat_bit,
};
use gx_state::event::facet::{self, FacetSet};
use gx_state::zone::DREW_EMPTY;

/// Object SBA checks (09 "Data"), in 09's order; summary bits 0 to 22.
pub const OBJ_CHECKS: usize = 23;
/// Seat SBA checks (09 "Data"); summary bits 23 to 28.
pub const SEAT_CHECKS: usize = 6;

/// A seat SBA check: its index among the seat masks, in 09's order.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SeatCheck {
    /// CR 704.5a: life 0 or less.
    Life = 0,
    /// CR 704.5b: drew from an empty library since the last check.
    DrewEmpty = 1,
    /// CR 704.5c: ten or more poison counters.
    Poison = 2,
    /// CR 704.6a: not built (team life, two-headed giant).
    TeamLife = 3,
    /// CR 704.6b: not built (team poison, two-headed giant).
    TeamPoison = 4,
    /// CR 704.6c, 903.10a: 21 or more combat damage from one commander.
    CommanderDamage = 5,
}

impl SeatCheck {
    /// Every seat check, in mask order.
    pub const ALL: [SeatCheck; SEAT_CHECKS] = [
        SeatCheck::Life,
        SeatCheck::DrewEmpty,
        SeatCheck::Poison,
        SeatCheck::TeamLife,
        SeatCheck::TeamPoison,
        SeatCheck::CommanderDamage,
    ];

    /// Its bit in the summary word.
    pub const fn summary_bit(self) -> u32 {
        1 << (OBJ_CHECKS as u32 + self as u32)
    }

    /// Its read-set (09 "Read-sets and write-sets"). Every check also reads
    /// `SEAT_STATUS`: a seat that has left the game takes no action.
    pub const fn reads(self) -> FacetSet {
        facet::SEAT_STATUS
            | match self {
                SeatCheck::Life => facet::LIFE,
                SeatCheck::DrewEmpty => 0,
                SeatCheck::Poison => facet::SEAT_COUNTERS,
                SeatCheck::CommanderDamage => facet::CMDR_DAMAGE,
                SeatCheck::TeamLife | SeatCheck::TeamPoison => 0,
            }
    }

    /// Whether the check is built.
    pub const fn built(self) -> bool {
        !matches!(self, SeatCheck::TeamLife | SeatCheck::TeamPoison)
    }
}

/// Every seat facet the built seat checks read.
pub const SEAT_INPUTS: FacetSet =
    facet::LIFE | facet::SEAT_COUNTERS | facet::SEAT_STATUS | facet::CMDR_DAMAGE;

/// Poison counters at which a player loses (CR 704.5c).
pub const POISON_LOSS: u16 = 10;
/// Combat damage from one commander at which a player loses (CR 704.6c,
/// 903.10a). The format table (`gx-prog::format`, 13) will own this number.
pub const COMMANDER_DAMAGE_LOSS: u8 = 21;

/// Byte offsets of the parts, from the region's length (09 part table).
#[derive(Clone, Copy)]
struct Layout {
    set_bytes: usize,
}

impl Layout {
    /// From the region length `4 + 23 x S/8 + 6 + 4 x S/8` (01 ledger).
    const fn of(len: usize) -> Option<Self> {
        if len < 10 || !(len - 10).is_multiple_of(27) {
            return None;
        }
        Some(Self {
            set_bytes: (len - 10) / 27,
        })
    }
    const fn obj(self, check: usize) -> usize {
        4 + check * self.set_bytes
    }
    const fn seat(self, check: usize) -> usize {
        4 + OBJ_CHECKS * self.set_bytes + check
    }
}

const _: () = {
    assert!(Layout::of(gx_state::store::n4::SBA_CAND).is_some());
    assert!(Layout::of(gx_state::store::n8::SBA_CAND).is_some());
    assert!(match Layout::of(gx_state::store::n4::SBA_CAND) {
        Some(l) => l.set_bytes == gx_state::store::n4::S / 8,
        None => false,
    });
    assert!(match Layout::of(gx_state::store::n8::SBA_CAND) {
        Some(l) => l.set_bytes == gx_state::store::n8::S / 8,
        None => false,
    });
};

/// The seat checks of one seat that hold now, as a bit per [`SeatCheck`]
/// (09 "Refresh": the predicate, a pure function of the store).
pub fn seat_bits(f: &Facts<'_>, seat: usize) -> u8 {
    if seat >= f.n || seat >= f.seats.len() || seat >= 8 || f.left & seat_bit(seat) != 0 {
        return 0;
    }
    let s = &f.seats[seat];
    let mut b = 0u8;
    if s.life <= 0 {
        b |= 1 << SeatCheck::Life as u8;
    }
    if s.flags & DREW_EMPTY != 0 {
        b |= 1 << SeatCheck::DrewEmpty as u8;
    }
    if s.poison >= POISON_LOSS {
        b |= 1 << SeatCheck::Poison as u8;
    }
    let row = 2 * f.n;
    if let Some(cells) = f.cmd_damage.get(seat * row..seat * row + row)
        && cells.iter().any(|&c| c >= COMMANDER_DAMAGE_LOSS)
    {
        b |= 1 << SeatCheck::CommanderDamage as u8;
    }
    b
}

/// The seat masks and summary of a full recompute from the store alone
/// (09 "Invariants and verify"): no `derived` read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SeatSets {
    /// One seat mask per [`SeatCheck`].
    pub masks: [u8; SEAT_CHECKS],
    /// The seat bits of the summary word.
    pub summary: u32,
}

impl SeatSets {
    /// The sets whose summary bits come from the masks.
    const fn with_summary(masks: [u8; SEAT_CHECKS]) -> Self {
        let mut summary = 0;
        let mut c = 0;
        while c < SEAT_CHECKS {
            if masks[c] != 0 {
                summary |= SeatCheck::ALL[c].summary_bit();
            }
            c += 1;
        }
        Self { masks, summary }
    }
}

/// Recomputes every seat check from the store (`verify`'s full recompute).
pub fn recompute<G: Source + ?Sized>(g: &G) -> SeatSets {
    let f = g.facts();
    let mut masks = [0u8; SEAT_CHECKS];
    for seat in 0..f.n {
        let b = seat_bits(&f, seat);
        for (c, m) in masks.iter_mut().enumerate() {
            if b & (1 << c) != 0 {
                *m |= seat_bit(seat);
            }
        }
    }
    SeatSets::with_summary(masks)
}

/// The refresh `derive` runs (09 "Refresh"): per seat whose dirty facets
/// meet a check's read-set, re-test that check; then take the dirty bits it
/// may. Returns the seats re-tested. A full refresh rebuilds from zero (F5);
/// a region of the wrong length is [`DeriveError::Mismatch`] (F4).
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let lay = Layout::of(r.parts.sba_cand.len())
        .filter(|l| l.set_bytes * 8 == r.parts.dr.s)
        .ok_or(DeriveError::Mismatch)?;
    let n = r.facts.n.min(8);
    let mut masks = [0u8; SEAT_CHECKS];
    if !r.full {
        for (c, m) in masks.iter_mut().enumerate() {
            *m = r.parts.sba_cand.get(lay.seat(c)).copied().unwrap_or(0);
        }
    }
    let mut entries = 0;
    for seat in 0..n {
        let dirty = if r.full {
            SEAT_INPUTS
        } else {
            r.parts.dr.dirty_seat(seat) & SEAT_INPUTS
        };
        if dirty == 0 {
            continue;
        }
        let bits = seat_bits(r.facts, seat);
        for chk in SeatCheck::ALL {
            if chk.built() && chk.reads() & dirty != 0 {
                let c = chk as usize;
                if bits & (1 << c) != 0 {
                    masks[c] |= seat_bit(seat);
                } else {
                    masks[c] &= !seat_bit(seat);
                }
            }
        }
        if r.full {
            r.parts.dr.take_seat(seat, r.take_seat);
        } else {
            r.parts.dr.take_seat(seat, dirty & r.take_seat);
        }
        entries += 1;
    }
    if r.full {
        r.parts.sba_cand.fill(0);
    }
    let mut summary = read_summary(r.parts.sba_cand);
    for chk in SeatCheck::ALL {
        let c = chk as usize;
        if let Some(b) = r.parts.sba_cand.get_mut(lay.seat(c)) {
            *b = masks[c];
        }
        if masks[c] != 0 {
            summary |= chk.summary_bit();
        } else {
            summary &= !chk.summary_bit();
        }
    }
    if let Some(b) = r.parts.sba_cand.get_mut(0..4) {
        b.copy_from_slice(&summary.to_le_bytes());
    }
    Ok(entries)
}

/// Whether a region of `len` bytes is `sba_cand`'s at S = `s` (F4).
pub(crate) fn region_fits(len: usize, s: usize) -> bool {
    Layout::of(len).is_some_and(|l| l.set_bytes * 8 == s)
}

fn read_summary(b: &[u8]) -> u32 {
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
        read_summary(self.bytes)
    }
    /// The seats that meet `check`, a bit per seat.
    pub fn seats(&self, check: SeatCheck) -> u8 {
        self.bytes[self.lay.seat(check as usize)]
    }
    /// Every seat mask, in [`SeatCheck`] order, with the seat summary bits.
    pub fn seat_sets(&self) -> SeatSets {
        let mut masks = [0u8; SEAT_CHECKS];
        for (c, m) in masks.iter_mut().enumerate() {
            *m = self.bytes[self.lay.seat(c)];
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
        &self.bytes[at..at + self.lay.set_bytes]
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
