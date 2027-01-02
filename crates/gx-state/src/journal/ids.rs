//! The `UndoRec` region codes and store pool ids (a pure move out of
//! `journal.rs`; re-exported there as `journal::region` and `journal::pool`).

/// `UndoRec::region` codes, in the order 03's undo-record layout lists them.
pub mod region {
    /// Slot records.
    pub const SLOT: u8 = 0;
    /// Seat records.
    pub const SEAT: u8 = 1;
    /// The store header.
    pub const HEADER: u8 = 2;
    /// Zone order segments.
    pub const ORDER: u8 = 3;
    /// LKI records.
    pub const LKI: u8 = 4;
    /// Store pools.
    pub const POOLS: u8 = 5;
    /// The control stack.
    pub const CONTROL: u8 = 6;
    /// Continuous-effect records.
    pub const CE: u8 = 7;
    /// The pending area.
    pub const PENDING: u8 = 8;
    /// Combat rows.
    pub const COMBAT: u8 = 9;
    /// History.
    pub const HISTORY: u8 = 10;
    /// Keep records: `len` counts 16-byte events rollback re-emits (CR 734.1).
    pub const KEEP: u8 = 11;
    /// The `Full` journal mark saved beside an undo mark: one 16-byte
    /// [`FullMark`](super::FullMark) body, never restored as bytes (03, `Full` journal mark).
    pub const FULL: u8 = 12;
    /// A kept `Shuffle`'s order: u16 words after a `keep` record (03 "Keep
    /// records", CR 734.1); `target` is the event's index in its keep
    /// record, `offset` the first word's index in the order.
    pub const KEEP_DATA: u8 = 13;
    /// The facts word of slot `target` (offset 0, 8 bytes), or, with
    /// `target = SEAT_FACTS | seat`, bytes of that seat's facts record
    /// (D-ARCH1). A data region, coded after the keep records.
    pub const FACTS: u8 = 14;
    /// `target` bit that names a seat's facts record under [`FACTS`].
    pub const SEAT_FACTS: u16 = 0x8000;
    /// The highest region code.
    pub const LAST: u8 = FACTS;

    /// Whether rollback restores records of region `r` as bytes: every code
    /// but the keep and `Full` records (one subtract and one compare).
    pub const fn is_data(r: u8) -> bool {
        r.wrapping_sub(KEEP) > KEEP_DATA - KEEP
    }
}

/// Pool ids: an `UndoRec`'s `target` under region [`region::POOLS`]; its
/// `offset` is a byte offset into that pool's bytes.
pub mod pool {
    /// The slot free bitmap (u32 words).
    pub const FREE: u16 = 0;
    /// The counter spill pool's cells (12 bytes each).
    pub const COUNTER_CELLS: u16 = 1;
    /// The counter spill pool's free mask (u32 words).
    pub const COUNTER_FREE: u16 = 2;
    /// The 16 locked sets, flattened (u32 words).
    pub const LOCKED: u16 = 3;
    /// Commander damage, flattened `[victim][2 x seat + commander]` (one byte each).
    pub const CMD_DAMAGE: u16 = 4;
    /// The shield rows' `remaining` fields (u16 each, at `2 x row`; 07).
    pub const SHIELD_REMAINING: u16 = 5;
    /// The shield row free mask (u32 words).
    pub const SHIELD_FREE: u16 = 6;
    /// The targets pool's entries (ObjRef words; 05, `StackWord`).
    pub const TARGETS: u16 = 7;
    /// The targets pool's free mask (u32 words).
    pub const TARGETS_FREE: u16 = 8;
    /// The choice pool's words (05, `StackWord` pool 1).
    pub const CHOICES: u16 = 9;
    /// The choice pool's free mask (u32 words).
    pub const CHOICES_FREE: u16 = 10;
    /// Whole shield rows (16 bytes each, at `16 x row`; 07): a freed row is
    /// zeroed, so its prior bytes are saved whole.
    pub const SHIELD_ROW: u16 = 11;
    /// The linked-ability records (8 bytes each, at `8 x row`; 05, CR 607).
    pub const LINKS: u16 = 12;
    /// The linked-ability free mask (u32 words).
    pub const LINKS_FREE: u16 = 13;
    /// The patch pool rows (24 bytes each, at `24 x row`; 11, CR 707.9b).
    pub const PATCHES: u16 = 14;
    /// The patch pool free mask (u32 words).
    pub const PATCHES_FREE: u16 = 15;
    /// The pile pool rows (48 bytes each, at `48 x row`; 11, CR 713, 731).
    pub const PILES: u16 = 16;
    /// The pile pool free mask (u32 words).
    pub const PILES_FREE: u16 = 17;
    /// The stickers on objects (16 bytes each, at `16 x row`; 15, CR 123.3).
    pub const STICKERS: u16 = 18;
    /// The sticker free mask (u32 words).
    pub const STICKERS_FREE: u16 = 19;
}
