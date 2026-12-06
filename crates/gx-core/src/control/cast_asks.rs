//! The `Resolve` frame's guard against a cast request that makes no progress
//! (05 "Cast during resolution", CR 608.2g): [`Ctx::cast_repeats`].
//!
//! The `Ctx`'s `asks` word holds the last request's op index in bits 40 to
//! 55, its card in bits 8 to 39 and how many times in a row it came in bits
//! 0 to 7.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore};

/// How many times in a row one transition may see the same cast request
/// before [`Ctx::cast_repeats`] refuses it. An op asks once for a card
/// (05 "Cast during resolution"); `CAST`'s face question asks twice (the
/// question, then the picked face), so this leaves room and still ends a
/// request that makes no progress at once.
pub const CAST_REPEAT_LIMIT: u8 = 3;

impl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource> Ctx<'_, '_, J, L, G, C> {
    /// Counts a `Resolve` frame's cast request for `card` at op `pc` (CR
    /// 608.2g; 05 "Cast during resolution") and says whether it repeats the
    /// last request past [`CAST_REPEAT_LIMIT`] times in a row: an op that
    /// asks again for the same cast with nothing changed would ask for ever
    /// inside this transition, posing no decision. The count lives in the
    /// `Ctx`, so it starts empty with each `step` or `apply` and is never
    /// part of the game. Cost: one word set up per transition; one compare
    /// and one store per cast request.
    #[inline]
    pub(crate) fn cast_repeats(&mut self, pc: u16, card: u32) -> bool {
        let key = (u64::from(pc) << 32 | u64::from(card)) << 8;
        // A new key starts at none; an empty word holds count 0.
        let n = if self.asks & !0xFF == key {
            (self.asks & 0xFF) as u8
        } else {
            0
        };
        let n = n.saturating_add(1);
        self.asks = key | u64::from(n);
        n > CAST_REPEAT_LIMIT
    }
}
