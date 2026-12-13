//! Small helpers of the SBA pass: the staged row buffer and the check predicates.

use gx_view::sba_cand::{SEAT_CHECKS, obj};

use super::super::{Ctx, FrameKind, GameStore, StepError};
use super::{LOSSES, OBJ_CHECKS, SETS};
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// What one pending object action proposes (09 "Pass", propose).
pub(super) fn action_of(check: usize, owner: usize, n: usize) -> Option<(u32, Cause)> {
    let grave = pack_dest(zone::graveyard(owner), Pos::Top);
    match check {
        // 903.9a: the owner chose the command zone.
        obj::COMMANDER_RETURN => Some((pack_dest(zone::command(n), Pos::Top), Cause::Sba)),
        obj::TOKEN_GONE | obj::COPY_GONE => Some((pack_dest(zone::NONE, Pos::Top), Cause::Cease)),
        // 704.5k: a world permanent but the newest goes to its owner's graveyard.
        // 704.5m: an illegal or unattached Aura goes to the graveyard.
        // 704.5z: a Role on a permanent with a newer Role controlled by the same player.
        obj::TOUGHNESS
        | obj::LOYALTY
        | obj::DEFENSE
        | obj::SIEGE_DEFENSE
        | obj::LEGEND
        | obj::WORLD
        | obj::AURA
        | obj::ROLE => Some((grave, Cause::Sba)),
        // CR 704.5s, 701.21a: the controller sacrifices the final-chapter Saga.
        obj::SAGA_FINAL => Some((grave, Cause::Sacrifice)),
        obj::LETHAL | obj::DEATHTOUCH => Some((grave, Cause::Destroy)),
        _ => None,
    }
}

/// Whether check `c`'s action leaves its object where it is (704.5n,
/// 704.5p, 704.5q): staged before every move.
pub(super) fn stays(c: usize) -> bool {
    matches!(c, obj::COUNTERS | obj::EQUIPMENT | obj::UNATTACHABLE)
}

/// Checks that propose `Cause::Destroy` (CR 704.5g, 704.5h), staged after
/// every non-destroy leaving check so a destroy replacement cannot intercept
/// a permanent that also leaves by a non-destroy SBA (CR 704.3).
pub(super) const DESTROYS: [usize; 2] = [obj::LETHAL, obj::DEATHTOUCH];

/// Whether check `c` proposes `Cause::Destroy` (CR 704.5g, 704.5h).
pub(super) fn destroys(c: usize) -> bool {
    matches!(c, obj::LETHAL | obj::DEATHTOUCH)
}

/// The staged batch being filled.
pub(super) struct Rows<'a> {
    pub(super) out: &'a mut [Event],
    pub(super) n: usize,
}

impl Rows<'_> {
    pub(super) fn push(&mut self, ev: Event) -> Result<(), StepError> {
        *self
            .out
            .get_mut(self.n)
            .ok_or(StepError::Stall(full(self.n)))? = ev;
        self.n += 1;
        Ok(())
    }
}

pub(super) fn word_has(set: &[u64], i: usize) -> bool {
    set.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
}

/// Whether check `c` acts on an object that is not on the battlefield
/// (a token or copy elsewhere, a commander awaiting its return).
pub(super) fn from_elsewhere(c: usize) -> bool {
    matches!(c, obj::TOKEN_GONE | obj::COPY_GONE | obj::COMMANDER_RETURN)
}

fn full(n: usize) -> gx_state::journal::CapacityExceeded {
    gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::SbaRows,
        need: n as u32 + 1,
        free: n as u32,
    }
}

/// Bit `i` of a slot set.
pub(super) fn has(set: &[u8], i: usize) -> bool {
    set.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)
}

/// Sets or clears bit `i` of slot set `set`.
pub(super) fn put_bit(set: &mut [u8], i: usize, on: bool) {
    if let Some(b) = set.get_mut(i / 8) {
        let m = 1 << (i % 8);
        *b = if on { *b | m } else { *b & !m };
    }
}

/// The set bits of a slot set below `hi`, ascending, read in place one u64
/// word at a time; zero words cost one compare (09 "Pass": O(candidates)).
/// The last word is masked at `hi`, so no bit at or past it is yielded
/// (#535).
struct Bits<'a> {
    words: core::slice::Chunks<'a, u8>,
    next: usize,
    base: usize,
    cur: u64,
    hi: usize,
}

impl Iterator for Bits<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        while self.cur == 0 {
            let w = self.words.next()?;
            let word = match <[u8; 8]>::try_from(w) {
                Ok(a) => u64::from_le_bytes(a),
                Err(_) => w.iter().rev().fold(0, |a, &b| a << 8 | u64::from(b)),
            };
            let left = self.hi.saturating_sub(self.next);
            self.cur = if left < 64 {
                word & ((1u64 << left) - 1)
            } else {
                word
            };
            self.base = self.next;
            self.next += 64;
        }
        let i = self.cur.trailing_zeros() as usize;
        self.cur &= self.cur - 1;
        Some(self.base + i)
    }
}

/// The set bits of slot set `set` below the slot high-water mark `hi` (no
/// slot at or past it has ever held an object, so no check has a candidate
/// there), ascending.
pub fn bits(set: &[u8], hi: usize) -> impl Iterator<Item = usize> + '_ {
    let end = (hi.div_ceil(64) * 8).min(set.len());
    Bits {
        words: set.get(..end).unwrap_or(&[]).chunks(8),
        next: 0,
        base: 0,
        cur: 0,
        hi,
    }
}

/// The seats that lose in this pass (704.5a, 704.5b, 704.5c, 704.6c).
pub(super) fn losers(seats: &[u8; SEAT_CHECKS]) -> u8 {
    LOSSES
        .iter()
        .fold(0u8, |m, &c| m | seats.get(c as usize).copied().unwrap_or(0))
}

/// CR 800.4a: the seats that left no longer lose again. The `Sba` frame
/// below the `Replace` frame `below` names keeps its loser masks (what the
/// pass found), so a seat that conceded while the pass's batch waited is
/// cleared from them: its departure is whole, and the pass's tail
/// ([`super::depart`]) acts only on the seats the batch's `SeatLeaves` left.
pub fn forget_left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    below: u16,
) -> Result<(), StepError> {
    let Some(f) = cx.frame(below).filter(|f| f.kind == FrameKind::Sba) else {
        return Ok(());
    };
    let live = cx.live_mask();
    let at = f.at as usize + SETS + OBJ_CHECKS * (cx.g.regions().slots.len() / 8);
    for c in LOSSES {
        let m = cx.read(at + c as usize, 1) as u8;
        if m & !live != 0 {
            cx.set(at + c as usize, 1, u64::from(m & live))?;
        }
    }
    Ok(())
}
