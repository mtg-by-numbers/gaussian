//! Slot `status` bits, in 01's order ("Records").

/// Tapped.
pub const TAPPED: u16 = 1 << 0;
/// Flipped (CR 710).
pub const FLIPPED: u16 = 1 << 1;
/// Face down.
pub const FACE_DOWN: u16 = 1 << 2;
/// Phased out (CR 110.5).
pub const PHASED_OUT: u16 = 1 << 3;
/// A token (CR 111).
pub const TOKEN: u16 = 1 << 4;
/// A copy of a spell or card (CR 707.10).
pub const COPY: u16 = 1 << 5;
/// Summoning sick (CR 302.6).
pub const SICK: u16 = 1 << 6;
/// Transformed (CR 712).
pub const TRANSFORMED: u16 = 1 << 7;
/// Attacking.
pub const ATTACKING: u16 = 1 << 8;
/// Blocking.
pub const BLOCKING: u16 = 1 << 9;
/// Revealed on top of a library (CR 401.5).
pub const REVEALED: u16 = 1 << 10;
/// Face down in a pile (CR 406.4).
pub const PILE_DOWN: u16 = 1 << 11;
/// Dealt damage by a source with deathtouch since damage was last cleared
/// (CR 704.5h; facet `DEATHTOUCHED`, written by `MarkDamage` and `ClearDamage`).
pub const DEATHTOUCHED: u16 = 1 << 12;
/// A trigger record names this object as its source (08 "Lifetimes"). A
/// hint for the record sweep of a zone move and a cast: set and journalled
/// when a record naming the slot is written, cleared by the object's zone
/// move (not [`CARRIED`]), never cleared by a sweep and never relied on to be
/// exact. Engine bookkeeping, not game state: no view reads it, and the
/// canonical blob masks it out.
pub const MARK_SRC: u16 = 1 << 13;
/// The bits a zone move keeps: what the object is, not what happened to
/// it. A token stays a token until it ceases to exist (CR 111.7, 111.8),
/// and a spell copy stays a copy (CR 707.10a).
pub const CARRIED: u16 = TOKEN | COPY;
