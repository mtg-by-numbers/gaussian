//! The seat SBA checks of `sba_cand`: [`SeatCheck`], its read-sets, the predicate
//! [`seat_bits`], the full recompute [`recompute`] and the per-seat re-test
//! [`seat_masks`].
//!
//! Design: [09-sba.md](../../../../docs/hld/09-sba.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Layout, OBJ_CHECKS, SEAT_CHECKS, attach, battle, obj, put_bit};
use crate::chars::{self, ch_flag};
use crate::derive::{Facts, Program, Refresh, Source, View, seat_bit};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, DREW_EMPTY, status};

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

    /// Its read-set (09 "Read-sets and write-sets"). Every check reads
    /// `SEAT_STATUS` (a seat that has left the game takes no action); every
    /// built check also reads `GAME` (`seat_bits` reads `n_seats`, and
    /// `CommanderDamage` also reads the format row's threshold, 903.12h; F15):
    /// `Life` reads `LIFE | GAME`, `DrewEmpty` reads `GAME | SEAT_MARKS`, `Poison` reads
    /// `SEAT_COUNTERS | GAME`, `CommanderDamage` reads `CMDR_DAMAGE | GAME`;
    /// `TeamLife` and `TeamPoison` are not built.
    pub const fn reads(self) -> FacetSet {
        facet::SEAT_STATUS
            | match self {
                SeatCheck::Life => facet::LIFE | facet::GAME,
                SeatCheck::DrewEmpty => facet::GAME | facet::SEAT_MARKS,
                SeatCheck::Poison => facet::SEAT_COUNTERS | facet::GAME,
                // The threshold is the format row's (903.12h; F15).
                SeatCheck::CommanderDamage => facet::CMDR_DAMAGE | facet::GAME,
                SeatCheck::TeamLife | SeatCheck::TeamPoison => 0,
            }
    }

    /// Whether the check is built.
    pub const fn built(self) -> bool {
        !matches!(self, SeatCheck::TeamLife | SeatCheck::TeamPoison)
    }
}

/// Every seat facet the built seat checks read.
/// `GAME` holds the format row the commander damage threshold reads (F37).
/// `DESIGNATION` holds the commander pending-return bits 704.6d reads (13).
pub const SEAT_INPUTS: FacetSet = facet::LIFE
    | facet::SEAT_COUNTERS
    | facet::SEAT_STATUS
    | facet::CMDR_DAMAGE
    | facet::GAME
    | facet::DESIGNATION
    | facet::SEAT_MARKS;

/// Poison counters at which a player loses (CR 704.5c).
pub const POISON_LOSS: u16 = 10;

/// The commander damage threshold of format row `format` (CR 704.6c,
/// 903.10a, 903.12h), or `None` when the row has no 704.6c check.
pub fn commander_threshold(format: u8) -> Option<u8> {
    gx_prog::format::format(format).and_then(|f| f.damage_threshold())
}

/// The seat checks of one seat that hold now, as a bit per [`SeatCheck`]
/// (09 "Refresh": the predicate, a pure function of the store).
pub fn seat_bits(f: &Facts<'_>, seat: usize) -> u8 {
    if seat >= f.n_seats || seat >= f.n || seat >= 8 || f.left & seat_bit(seat) != 0 {
        return 0;
    }
    let Some(s) = f.seats.get(seat) else {
        return 0;
    };
    let mut b = 0u8;
    // Engine point (CR 704.5a): wrong, a player at exactly 0 life survives.
    // Engine point (CR 104.3b): wrong, only a life total of exactly 0 loses.
    if s.life <= 0
        && !(gx_state::mutant::on("zero-life-survives") && s.life == 0)
        && !(gx_state::mutant::on("only-zero-life-loses") && s.life < 0)
    {
        b |= 1 << SeatCheck::Life as u8;
    }
    // Engine point (CR 704.5b): a seat that drew from an empty library does not lose.
    if s.flags & DREW_EMPTY != 0 && !gx_state::mutant::on("drew-empty-seat-survives") {
        b |= 1 << SeatCheck::DrewEmpty as u8;
    }
    // Engine point (CR 704.5c): wrong, a player loses at eleven poison counters.
    // Engine point (CR 104.3d): wrong, only exactly ten poison counters lose.
    if s.poison >= POISON_LOSS + u16::from(gx_state::mutant::on("poison-loses-at-eleven"))
        && !(gx_state::mutant::on("poison-loses-only-at-ten") && s.poison > POISON_LOSS)
    {
        b |= 1 << SeatCheck::Poison as u8;
    }
    let row = 2 * f.n;
    // Engine point (CR 903.12h): every format reads the Commander row's threshold.
    let format = if gx_state::mutant::on("brawl-damage-loses") {
        gx_prog::format::FormatId::Commander as u8
    } else {
        f.format
    };
    if let Some(t) = commander_threshold(format)
        && let Some(cells) = f.cmd_damage.get(seat * row..seat * row + row)
        && cells.iter().any(|&c| {
            c >= t.saturating_add(u8::from(gx_state::mutant::on("commander-damage-needs-22")))
        })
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
        let (mut ms, mut chks): (&[u8], &[SeatCheck]) = (&masks, &SeatCheck::ALL);
        while let ([m, ms_tail @ ..], [chk, chks_tail @ ..]) = (ms, chks) {
            if *m != 0 {
                summary |= chk.summary_bit();
            }
            ms = ms_tail;
            chks = chks_tail;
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

/// The seat checks of seats `0..n` whose dirty facets meet a check's
/// read-set, re-tested into `masks`; the dirty bits each seat may give up
/// go to `taken`, taken by the caller only once the object refresh has
/// succeeded (REVIEW F15). Returns the seats re-tested.
pub(super) fn seat_masks(
    r: &mut Refresh<'_, '_, '_>,
    n: usize,
    masks: &mut [u8; SEAT_CHECKS],
    taken: &mut [FacetSet; 8],
) -> (u32, bool, bool) {
    let mut entries = 0;
    let mut status_dirty = false;
    let mut desig_dirty = false;
    for seat in 0..n {
        let dirty = if r.full {
            SEAT_INPUTS
        } else {
            r.parts.dr.dirty_seat(seat) & SEAT_INPUTS
        };
        if dirty == 0 {
            continue;
        }
        status_dirty |= dirty & facet::SEAT_STATUS != 0;
        desig_dirty |= dirty & facet::DESIGNATION != 0;
        let bits = seat_bits(r.facts, seat);
        for chk in SeatCheck::ALL {
            if chk.built() && chk.reads() & dirty != 0 {
                let c = chk as usize;
                if let Some(m) = masks.get_mut(c) {
                    if bits & (1 << c) != 0 {
                        *m |= seat_bit(seat);
                    } else {
                        *m &= !seat_bit(seat);
                    }
                }
            }
        }
        if let Some(t) = taken.get_mut(seat) {
            *t = if r.full {
                r.take_seat
            } else {
                dirty & r.take_seat
            };
        }
        entries += 1;
    }
    (entries, status_dirty, desig_dirty)
}

/// CR 702.179a: `1 << obj::START_ENGINES` when phased-in battlefield slot `si`
/// has Start your engines! and its live controller has no speed (`speed == 0`).
pub(super) fn start_engines_bit(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    s: &Slot,
    si: usize,
    e: &ChEntry,
) -> u32 {
    let ctl = usize::from(e.controller());
    if !prog.has_start_engines()
        || s.status & status::FACE_DOWN != 0
        || e.flags & ch_flag::LOST_ALL != 0
        || ctl >= f.n_seats.min(8)
        || f.left & seat_bit(ctl) != 0
        || f.seats.get(ctl).is_none_or(|seat| seat.speed != 0)
    {
        return 0;
    }
    let copies = chars::copies(v.ce_orders);
    let gives = |(card, face): (u16, u8)| {
        let n = prog.statics(card, face).len().min(usize::from(u8::MAX));
        (0..n).any(|i| {
            prog.static_cond(card, face, i as u8)
                == crate::ce::part::static_cond::START_YOUR_ENGINES
        })
    };
    // CR 702.140e: a merged permanent has it of any component.
    let has = chars::ability_face(prog, copies, s, v.chars, si).is_some_and(gives)
        || f.any_part()
            && chars::lower_ability_faces(prog, (copies, f.patches), s, v.chars, si).any(gives);
    u32::from(has) << obj::START_ENGINES
}

/// Re-tests seat-driven object SBAs on seat status/designation change
/// (departed battle protectors 704.5x/y; player-hosted Auras 704.5m/800.4a;
/// Start your engines! 702.179a).
pub(super) fn retest_seat_driven(
    f: &Facts<'_>,
    sc: &mut [u8],
    v: &View<'_>,
    lay: Layout,
    prog: &dyn Program,
    live: &mut u32,
    (status_dirty, desig_dirty): (bool, bool),
) -> u32 {
    let mut tested = if status_dirty {
        battle::retest_departed(f, sc, v, lay, prog, live)
            + attach::retest_player_hosts(f, sc, v, lay, prog, live)
    } else {
        0
    };
    // CR 704.5t: a venture marker moved with the seat's facts.
    if desig_dirty {
        tested += super::dungeon::retest(f, sc, lay, prog, live);
    }
    if !(status_dirty || desig_dirty) || !prog.has_start_engines() {
        return tested;
    }
    let any_zero = (0..f.n_seats.min(f.n).min(8))
        .any(|s| f.left & seat_bit(s) == 0 && f.seats.get(s).is_some_and(|x| x.speed == 0));
    if *live & (1 << obj::START_ENGINES) == 0 && !(desig_dirty && any_zero) {
        return tested;
    }
    for &si_u16 in zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n)) {
        let si = usize::from(si_u16);
        let bit = f
            .slots
            .get(si)
            .filter(|s| s.status & status::PHASED_OUT == 0)
            .zip(chars::get(v, si))
            .map_or(0, |(s, e)| start_engines_bit(f, v, prog, s, si, &e));
        if let Some(set) = sc.get_mut(lay.obj(obj::START_ENGINES)..lay.obj(obj::START_ENGINES + 1))
        {
            put_bit(set, si, bit != 0);
        }
        *live |= bit;
        tested += 1;
    }
    tested
}
