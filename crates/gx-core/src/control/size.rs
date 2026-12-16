//! `gx-core::control::size`: frame sizes (04 frame table, D7).

use gx_state::event::emit::set_tail;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d03_events_journal::Event as EventRow;
use gx_state::store::d04_control_stack::{
    FrameChoose, FrameGame, FrameHeader, FramePriority, FrameResolve, FrameStep, FrameTurn,
};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::d10_combat::{FrameAttackers, FrameBlockers, FrameDamage};
use gx_state::store::d15_everything_in::FrameSubgame;

use super::FrameKind;

/// Object SBA checks with one slot bitset each in the `Sba` frame
/// (09-sba-frame-map.toml, D21).
pub const SBA_OBJECT_CHECKS: usize = 24;
/// Seat masks after the `Sba` frame's bitsets (09-sba-frame-map.toml).
pub const SBA_SEAT_MASKS: usize = 6;

const fn pad8(n: usize) -> usize {
    n.next_multiple_of(8)
}

/// Bytes of a frame of `kind`, header included, at slot count `s`; `k` is the
/// staged-event count of a `Replace` frame, the set-register count of a
/// `Resolve` frame, and is ignored for every other kind (04 frame table, D7). Sizes come from the layout records where one
/// exists; see the handoff's doc conflicts for the four that have none.
pub const fn frame_size(kind: FrameKind, s: usize, k: usize) -> usize {
    match kind {
        FrameKind::Game => FrameGame::SIZE,
        FrameKind::Turn => FrameTurn::SIZE,
        FrameKind::Step => FrameStep::SIZE,
        FrameKind::Priority => FramePriority::SIZE,
        FrameKind::Cast | FrameKind::Activate => CastFrame::SIZE,
        // The set tail's head and k sets of s/8 bytes, then the target LKI
        // tail's entries (04-frame-resolve-sets.toml, 04-frame-resolve-lki.toml;
        // 02 "Set registers", CR 608.2h). `resolve_size` sizes a frame with
        // object-capable targets.
        FrameKind::Resolve => resolve_size(s, k, 0),
        FrameKind::Choose => FrameChoose::SIZE,
        // The header and the round's bound, one batch id: the placing seat and
        // its rows are read from the pending area each time, never kept (04
        // frame table, D1; W4B-10; CR 603.3b).
        FrameKind::TriggerOrder => FrameHeader::SIZE + 8,
        // Head, 24 S-bit sets, 6 seat masks, padded (09-sba-frame-map.toml).
        FrameKind::Sba => pad8(SbaFrame::SIZE + SBA_OBJECT_CHECKS * (s / 8) + SBA_SEAT_MASKS),
        // ReplaceFrame is drawn at four seats with k = 1 and m = 1: its two
        // E-bit sets (E = S/4) scale, the rest does not (07-replace-frame.toml).
        // This is the frame with no runs and no payload; `replace_size` adds them.
        FrameKind::Replace => replace_size(s, k, 0, 0),
        // 10 owns the payloads (10-frame-*.toml).
        FrameKind::DeclareAttackers => FrameAttackers::SIZE,
        FrameKind::DeclareBlockers => FrameBlockers::SIZE,
        FrameKind::CombatDamage => FrameDamage::SIZE,
        FrameKind::Subgame => FrameSubgame::SIZE,
        // Reserved (15): a header only until its group lands.
        FrameKind::Melee => FrameHeader::SIZE,
    }
}

/// Bytes of a `Resolve` frame at slot count `s` with `k` set registers and
/// `m` target LKI entries (04-frame-resolve-sets.toml,
/// 04-frame-resolve-lki.toml; 02 "Set registers"; CR 608.2h): the header,
/// the 16-byte set-tail head, k sets of `s / 8` bytes and m entries of
/// [`Lki::SIZE`]. A frame with neither tail is the header alone.
pub const fn resolve_size(s: usize, k: usize, m: usize) -> usize {
    if k == 0 && m == 0 {
        return FrameResolve::SIZE;
    }
    FrameResolve::SIZE + set_tail::SETS + k * (s / 8) + Lki::SIZE * m
}

/// Bytes of one E-bit applied set of a `Replace` frame at slot count `s`
/// (E = S/4 entries), rounded up to whole u32 words so the frame's two sets
/// keep its rows on an 8-byte boundary (D7): 20 at four seats, 40 at eight,
/// 12 at two (D30), where S/32 is 10.
pub const fn replace_set(s: usize) -> usize {
    (s / 4 / 8).next_multiple_of(4)
}

/// Bytes of one applied-set run of a `Replace` frame at slot count `s`: its
/// first row and length, then an E-bit set (07-replace-frame.toml).
pub const fn replace_run(s: usize) -> usize {
    core::mem::offset_of!(ReplaceFrame, run_applied)
        - core::mem::offset_of!(ReplaceFrame, run_first)
        + replace_set(s)
}

/// Bytes of a `Replace` frame at slot count `s` with `k` staged rows, `m`
/// applied-set runs and `p` payload words (07-replace-frame.toml: 64 + 16k +
/// pad8(24m + 2p) at four seats).
pub const fn replace_size(s: usize, k: usize, m: usize, p: usize) -> usize {
    let fixed = core::mem::offset_of!(ReplaceFrame, rows) - FrameHeader::SIZE - 2 * (640 / 4 / 8);
    FrameHeader::SIZE
        + 2 * replace_set(s)
        + fixed
        + EventRow::SIZE * k
        + pad8(m * replace_run(s) + 2 * p)
}
