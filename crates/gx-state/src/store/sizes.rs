//! Free const fns of the store layouts: pool and mark-buffer sizes (01 "Byte ledger"; "Bookkeeping worst cases").
//!
//! Design: [01-store-identity-zones.md](../../../../docs/hld/01-store-identity-zones.md).

use super::d04_control_stack;

/// Bytes of a `repl_index` or `trig_index` with `e` entries at S slots, as
/// 01's ledger counts them (07, 08 part tables): 16 B entries, E-bit live set,
/// 128 E-bit buckets (one per bucket id, `event::bucket::MAX`), the u128
/// kind mask (D24), the u16 `zq` zone-move class
/// mask, u16 `by_object` per slot and u16 `next` per entry.
pub const fn index_bytes(e: usize, s: usize) -> usize {
    16 * e + e / 8 + crate::event::bucket::MAX * (e / 8) + 16 + 2 + 2 * s + 2 * e
}

/// Bytes of the `repl_index` region at S slots (07 "Data"): [`index_bytes`]
/// with its per-seat can't-lose mask byte after the u16 `zq`.
pub const fn repl_index_bytes(e: usize, s: usize) -> usize {
    index_bytes(e, s) + 1
}

/// Bytes of the `trig_index` region at S slots (08 "Data"): an index of
/// E = S/2 entries, then the u16 count of live state-trigger entries the
/// hook before priority reads (CR 603.8), then the u32 state-check stamp
/// (08 "Data").
pub const fn trig_index_bytes(s: usize) -> usize {
    index_bytes(s / 2, s) + 2 + 4
}

/// Slots per seat: S = 160 x N (01 "Bookkeeping worst cases"). Each seat
/// brings a 100-card deck; a board wipe of 10 permanents per seat puts 40
/// triggered abilities per seat on the stack, each in a slot of its own
/// (`PushAbility`); and 20 tokens, copies and emblems per seat stay live.
pub const SLOTS_PER_SEAT: usize = 100 + 40 + 20;

/// Pending trigger rows at N seats and S slots: 40 a seat, S/4 (01 "Bookkeeping worst
/// cases": the wipe of 10 permanents a seat, four death triggers each, its own and three
/// that watch every death, CR 603.10a). The four-seat store has 215, what the 128 KB of
/// D17 leave room for: one event of a large game sets off more than 160 triggers (#6576).
pub const fn pending_rows(n: usize, s: usize) -> usize {
    if n == 4 { 215 } else { older_pending_rows(s) }
}

/// The pending rows of every store before #6576, S/4: what a game saved then holds.
pub const fn older_pending_rows(s: usize) -> usize {
    s / 4
}

/// Journal bytes of one zone move under an `Undo` mark (measured,
/// tests/store_worst_cases.rs): the 64-byte slot with its 8-byte header, the
/// 8-byte segment edit and the 4-byte timestamp, each padded with a header.
pub const UNDO_MOVE: usize = 72 + 16 + 16;
/// A draw: its move plus the draw tally (16 B).
pub const UNDO_DRAW: usize = UNDO_MOVE + 16;
/// A 99-card shuffle: 32 B per library slot plus the 32-byte generator (40 B).
pub const UNDO_SHUFFLE_99: usize = 99 * 32 + 40;

/// Bytes of the control stack journalled below an open mark at S slots: the
/// `6 x S` frame bytes in 248-byte records, plus the turn plan's record
/// (`TurnPlan::SIZE`, 56 B; 01; 03, "Undo marks"; control.rs `CHUNK`).
pub const fn undo_control(s: usize) -> usize {
    6 * s + 8 * (6 * s).div_ceil(248) + 8 + d04_control_stack::TurnPlan::SIZE
}

/// The undo mark buffer's bytes at N seats and S slots, cursor included (01
/// "Bookkeeping worst cases"; 03 "Undo marks"). The worst stated transition
/// under one mark is the mass reshuffle: each seat shuffles a 10-card hand and
/// a 50-card graveyard into its library, then draws seven (60 moves, one
/// 99-card shuffle, 7 draws: 10,288 B a seat). Add the spell's own move and
/// LKI write (104 + 88 B), the control stack below the mark, and four `Full`
/// marks (24 B each); round up to a whole 64-byte line.
pub const fn mark_buffer_bytes(n: usize, s: usize) -> usize {
    let per_seat = 60 * UNDO_MOVE + UNDO_SHUFFLE_99 + 7 * UNDO_DRAW;
    let records = n * per_seat + UNDO_MOVE + 88 + undo_control(s) + 4 * 24;
    (crate::journal::CURSOR_BYTES + records).next_multiple_of(64)
}
