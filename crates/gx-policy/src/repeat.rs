//! Per-turn priority repeat detection (CR 732.2a, 104.4b, 602.2): tracks a
//! cheap seat-view state key at a seat's priority points within a turn and
//! drops any action whose resolution or rollback returns to a seen key.
//!
//! Design: `docs/hld/00-overview.md` (`gx-policy`); `docs/hld/26-policies.md`.
//! Shared by `Hbot`, `Heuristic` and `gx-search`: fixed-size, `Copy`,
//! zero-alloc, hidden-information safe (`SeatView` only), with no count cap on
//! beneficial repeats that produce new state keys.

use gx_core::legal::{class, class_of};
use gx_encode::view::{Object, Place};
use gx_encode::{Pending, SeatView};

const NEVER: u32 = u32::MAX;
/// Priority state keys retained per turn as a ring buffer (no count cap).
const SEEN: usize = 16;
/// `(state_key, action_code)` pairs banned per turn after looping.
const BANNED: usize = 16;
/// Optional choices taken per turn and remembered, a ring.
const TAKEN: usize = 8;

#[inline(always)]
const fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[inline(always)]
const fn fold(acc: u64, word: u64) -> u64 {
    mix64(acc ^ word.wrapping_add(0x9E37_79B9_7F4A_7C15))
}

#[inline]
fn object_hash(o: &Object) -> u64 {
    let w0 = (o.place as u64)
        | (u64::from(o.zone_seat.unwrap_or(0xFF)) << 8)
        | (u64::from(o.card) << 16)
        | (u64::from(o.known) << 32)
        | (u64::from(o.owner) << 40)
        | (u64::from(o.controller) << 48);
    let w1 = u64::from(o.status)
        | (u64::from(o.damage) << 16)
        | (u64::from(o.types) << 32)
        | (u64::from(o.colours) << 48)
        | (u64::from(o.commander) << 56)
        | (u64::from(o.more_counters) << 57);
    let w3 = u64::from(o.power as u16)
        | (u64::from(o.toughness as u16) << 16)
        | (u64::from(o.attached.unwrap_or(u16::MAX)) << 32)
        | (u64::from(o.mana_value) << 48);
    let mut h = fold(fold(fold(w0, w1), o.keywords), w3);
    for &(k, n) in &o.counters {
        if n != 0 {
            h = fold(h, u64::from(k) | (u64::from(n) << 8));
        }
    }
    mix64(h)
}

/// Cheap, hidden-information-safe 64-bit state key of `v`. Non-stack zones
/// accumulate commutatively so a rolled-back cast returned to a different hand
/// index produces the same key; stack order is preserved.
pub fn state_key(v: &SeatView<'_>) -> u64 {
    let seats = v.seats();
    let mut h = fold(
        (seats as u64) | (u64::from(v.active()) << 8) | ((v.stack_len() as u64) << 16),
        0xD1B5_4A32_D192_ED03,
    );
    for r in 0..seats as u8 {
        let f = v.seat_facts(r);
        let words = [
            u64::from(f.left)
                | (u64::from(f.designations) << 8)
                | (u64::from(f.lands_played) << 16)
                | (u64::from(f.commander_damage) << 24)
                | (u64::from(f.commander_casts) << 32)
                | (u64::from(f.poison) << 40),
            u64::from(f.life as u32) | (u64::from(f.rad) << 32) | (u64::from(f.energy) << 48),
            u64::from(f.hand)
                | (u64::from(f.library) << 16)
                | (u64::from(f.graveyard) << 32)
                | (u64::from(f.mana_other) << 48),
            u64::from(f.mana[0])
                | (u64::from(f.mana[1]) << 16)
                | (u64::from(f.mana[2]) << 32)
                | (u64::from(f.mana[3]) << 48),
            u64::from(f.mana[4]) | (u64::from(f.mana[5]) << 16),
        ];
        for w in words {
            h = fold(h, w);
        }
    }
    let (mut zone_acc, mut stack_h) = (0u64, 0x517C_C1B7_2722_0A95u64);
    for o in v.objects() {
        let oh = object_hash(&o);
        if o.place == Place::Stack {
            stack_h = fold(stack_h, oh);
        } else {
            zone_acc = zone_acc.wrapping_add(oh);
        }
    }
    fold(fold(h, zone_acc), stack_h)
}

/// Fixed-size, per-turn priority state history for one seat (CR 500.1).
#[derive(Clone, Copy, Debug)]
pub struct TurnHistory {
    turn: u32,
    seen: [u64; SEEN],
    seen_len: u8,
    seen_next: u8,
    ban: [(u64, u32); BANNED],
    ban_len: u8,
    ban_full: bool,
    /// `(from_key, code, from_stack_len)` of a non-pass priority action awaiting
    /// resolution or rollback.
    pending: Option<(u64, u32, u16)>,
    /// `(state_key, priorities)` of each "yes" to an optional choice.
    taken: [(u64, u32); TAKEN],
    taken_len: u8,
    taken_next: u8,
    /// The seat's priority decisions so far.
    priorities: u32,
    /// Untracked: [`Self::observe`] hashes no view and nothing is recorded or
    /// dropped. A search's walk policies are untracked (the searcher's own
    /// root history guards the real game); [`Self::clear`] keeps it.
    off: bool,
}

impl TurnHistory {
    /// An empty history.
    pub const NEW: Self = Self {
        turn: NEVER,
        seen: [0; SEEN],
        seen_len: 0,
        seen_next: 0,
        ban: [(0, 0); BANNED],
        ban_len: 0,
        ban_full: false,
        pending: None,
        taken: [(0, 0); TAKEN],
        taken_len: 0,
        taken_next: 0,
        priorities: 0,
        off: false,
    };

    /// Stops (or resumes) tracking; an untracked history never hashes a view.
    #[inline]
    pub fn track(&mut self, on: bool) {
        self.off = !on;
        self.clear();
    }

    /// Forgets everything, writing the header only (the arrays are never read
    /// past their lengths), so a clear is a few stores, not a 400-byte copy.
    #[inline]
    pub fn clear(&mut self) {
        self.turn = NEVER;
        self.seen_len = 0;
        self.seen_next = 0;
        self.ban_len = 0;
        self.ban_full = false;
        self.pending = None;
        self.taken_len = 0;
        self.taken_next = 0;
    }

    /// The seat got priority: what it is asked from here on is a new question.
    #[inline]
    pub fn got_priority(&mut self) {
        self.priorities = self.priorities.wrapping_add(1);
    }

    /// Whether the seat already took an optional choice at `v` this turn, and
    /// has had priority since: the choice led back to itself, so taking it
    /// again is a loop only the seat's own "no" ends (CR 732.2a, 104.4b).
    /// Remembers the choice as taken when it did not.
    pub fn taken_before(&mut self, v: &SeatView<'_>) -> bool {
        !self.off && self.taken_before_key(v.turn(), state_key(v))
    }

    fn taken_before_key(&mut self, turn: u32, key: u64) -> bool {
        if self.turn != turn {
            self.clear();
            self.turn = turn;
        }
        let known = &self.taken[..usize::from(self.taken_len)];
        if let Some(&(_, at)) = known.iter().find(|t| t.0 == key) {
            return at != self.priorities;
        }
        let at = usize::from(self.taken_next);
        self.taken[at] = (key, self.priorities);
        self.taken_next = ((at + 1) % TAKEN) as u8;
        self.taken_len = (self.taken_len + 1).min(TAKEN as u8);
        false
    }

    /// Whether a chosen non-pass priority action still awaits its outcome.
    #[inline]
    pub const fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Settles a pending action if `(v.turn(), v.stack_len())` requires it.
    #[inline]
    pub fn settle_if_pending(&mut self, v: &SeatView<'_>) {
        if let Some((_, _, stack)) = self.pending
            && (self.turn != v.turn() || v.stack_len() <= usize::from(stack))
        {
            self.observe(v);
        }
    }

    /// Observes priority point `v` and returns its state key.
    pub fn observe(&mut self, v: &SeatView<'_>) -> u64 {
        if self.off {
            return 0;
        }
        let key = state_key(v);
        self.observe_key(v.turn(), v.stack_len(), key);
        key
    }

    /// Key-level core of [`Self::observe`].
    pub fn observe_key(&mut self, turn: u32, stack_len: usize, key: u64) {
        if self.turn != turn {
            self.clear();
            self.turn = turn;
        }
        if let Some((fk, fc, fstack)) = self.pending
            && stack_len <= usize::from(fstack)
        {
            self.pending = None;
            if self.contains_key(key) {
                self.ban(fk, fc);
            } else {
                self.push_key(key);
            }
        } else if self.pending.is_none() && !self.contains_key(key) {
            self.push_key(key);
        }
    }

    /// Records a non-pass priority action `code` chosen at `(turn, stack_len)`.
    pub fn record(&mut self, turn: u32, stack_len: usize, key: u64, code: u32) {
        if self.off {
            return;
        }
        if self.turn != turn {
            self.clear();
            self.turn = turn;
        }
        if !self.contains_key(key) {
            self.push_key(key);
        }
        self.pending = Some((key, code, u16::try_from(stack_len).unwrap_or(u16::MAX)));
    }

    /// Records `chosen` if it is a non-pass action in `p.codes`, returning it.
    #[inline]
    pub fn finish(
        &mut self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        key: u64,
        chosen: Option<usize>,
    ) -> Option<usize> {
        if let Some(i) = chosen
            && let Some(&c) = p.codes.get(i)
            && class_of(c) != class::PASS
        {
            self.record(v.turn(), v.stack_len(), key, c);
        }
        chosen
    }

    /// Whether `code` at `key` is known to return to a seen state this turn.
    #[inline]
    pub fn is_banned(&self, key: u64, code: u32) -> bool {
        self.ban_full || self.ban[..usize::from(self.ban_len)].contains(&(key, code))
    }

    /// Whether option index `i` of `p` is banned at `key`.
    #[inline]
    pub fn is_banned_at(&self, p: &Pending<'_>, key: u64, i: usize) -> bool {
        p.codes.get(i).is_some_and(|&c| self.is_banned(key, c))
    }

    fn contains_key(&self, key: u64) -> bool {
        self.seen[..usize::from(self.seen_len)].contains(&key)
    }

    fn push_key(&mut self, key: u64) {
        let at = usize::from(self.seen_next);
        self.seen[at] = key;
        self.seen_next = ((at + 1) % SEEN) as u8;
        if usize::from(self.seen_len) < SEEN {
            self.seen_len += 1;
        }
    }

    fn ban(&mut self, key: u64, code: u32) {
        if self.is_banned(key, code) {
            return;
        }
        let n = usize::from(self.ban_len);
        if n < BANNED {
            self.ban[n] = (key, code);
            self.ban_len += 1;
        } else {
            self.ban_full = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BANNED, SEEN, TAKEN, TurnHistory};

    #[test]
    fn an_optional_choice_is_taken_once_at_a_state_a_priority_later() {
        let mut h = TurnHistory::NEW;
        // One effect asks twice in a row: two questions, not a loop.
        assert!(!h.taken_before_key(1, 10) && !h.taken_before_key(1, 10));
        h.got_priority();
        assert!(h.taken_before_key(1, 10), "back at the same state");
        // Something came of it: a new state each time, however often.
        for k in 0..(TAKEN * 3) as u64 {
            h.got_priority();
            assert!(!h.taken_before_key(1, 100 + k));
        }
        h.got_priority();
        assert!(!h.taken_before_key(2, 100), "a new turn");
    }

    #[test]
    fn rollback_cycle_uncapped_repeats_and_turn_reset() {
        let mut h = TurnHistory::NEW;
        h.observe_key(1, 0, 10);
        h.record(1, 0, 10, 1);
        h.observe_key(1, 1, 99);
        assert!(h.has_pending() && !h.is_banned(10, 1));
        h.observe_key(1, 0, 10);
        assert!(!h.has_pending() && h.is_banned(10, 1) && !h.is_banned(10, 2));
        h.record(1, 0, 10, 3);
        h.observe_key(1, 0, 20);
        h.record(1, 0, 20, 2);
        h.observe_key(1, 0, 10);
        assert!(h.is_banned(20, 2) && !h.is_banned(10, 3));
        h.record(1, 0, 10, 3);
        h.observe_key(1, 0, 20);
        assert!(h.is_banned(10, 3));
        for step in 0..(SEEN * 4) as u64 {
            let k = 1000 + step;
            h.observe_key(2, 0, k);
            assert!(!h.is_banned(k, 7));
            h.record(2, 0, k, 7);
            h.observe_key(2, 1, 50_000 + step);
        }
        h.observe_key(2, 0, 1000 + (SEEN * 4) as u64);
        assert!(!h.is_banned(1000 + (SEEN * 4) as u64, 7));
        h.observe_key(3, 0, 100);
        for c in 0..=(BANNED as u32) {
            h.record(3, 0, 100, c);
            h.observe_key(3, 0, 100);
        }
        assert!(h.is_banned(100, 9999));
    }
}
