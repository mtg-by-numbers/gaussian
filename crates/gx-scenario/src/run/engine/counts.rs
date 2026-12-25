//! `gx-scenario::run::engine::counts`: [`Counts`], the `Full` log of a
//! scenario run (16 "`events KIND N`"; 03 "Undo marks"; D6).
//!
//! It keeps the kind of every row in a ring as well as the counts, so a
//! rollback to an undo mark (CR 734.1: an illegal cast or activation is
//! undone) takes its rows back out of the counts: `events KIND N` counts
//! only the events the game kept.

use super::{CoreEngine, Either};
use gx_state::event::{Event, EventKind, Purpose, emit::leave_cause};
use gx_state::journal::{FullLog, FullLogError, FullMark};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};

/// Rows the ring holds: a mark older than this many rows cannot roll back.
const RING: usize = 4096;

/// A ring row's marker: a move into a graveyard by an effect or a mill, the
/// object's slot in the low bits.
const MOVE_GRAVE: u16 = 0x2000;

/// A ring row's marker: an effect's move onto a library that counts toward
/// its epoch, the seat in the low bits.
const MOVE_LIB: u16 = 0x4000;

/// An `extra` bit of a `Shuffle` row: it took back the count of the put of the
/// same batch.
const SHUFFLE_ABSORBS: u8 = 0x40;

/// An `extra` bit of a `LibraryRandomBottom` row: it put one card, which
/// changes nothing.
const BOTTOM_ONE: u8 = 0x80;

/// Event counts by kind since the first action, over a ring of row kinds.
#[derive(Clone, Debug)]
pub struct Counts {
    by_kind: [u32; 256],
    /// Kept `Shuffle` events per seat (CR 701.24a).
    shuffles: [u32; 8],
    /// Kept `LibraryRandomBottom` events per seat that put more than one card
    /// back (CR 401.4): not a shuffle, but the order of the cards changes.
    bottoms: [u32; 8],
    /// Times an effect put cards on a library (one count per effect and seat,
    /// CR 401.4): a found card set apart goes back on top.
    puts: [u32; 8],
    /// The batch of the latest random pick drawn for each seat's bottom
    /// placement: a `LibraryRandomBottom` row of the same batch put more than
    /// one card.
    pick_batch: [Option<u16>; 8],
    /// The batch of the latest put counted into `puts` for each seat.
    put_batch: [Option<u16>; 8],
    /// While one ordered list is put on a library card by card: a bit per seat
    /// whose put is counted, as the list is one order (CR 401.4).
    one_put: Option<u8>,
    /// The seats of the game, to tell a graveyard from another zone.
    seats: u8,
    /// The cards of the last any-number library choice over all its cards (a
    /// scry's or a surveil's look, CR 701.22a): its ordering loops count from
    /// the top, not from the outer end.
    pub(super) scry_offered: Option<Vec<u32>>,
    /// `(batch, seat_mask)` from the most recent `SbaChecked` row (CR 704.5b).
    sba_drew: Option<(u16, u8)>,
    /// Seats that left via a `SeatLeaves(LOSE)` in the same batch as `SbaChecked`.
    drew_empty_lost: u8,
    /// Completed spell or ability resolutions (`Cause::Resolve` on `PopStack` or `ZoneMove`).
    resolutions: u32,
    /// `(kind, extra, batch, slot)` per appended row: `extra` holds seat for `Shuffle`,
    /// added loss mask for `SeatLeaves`, or cause byte for `PopStack` / `ZoneMove`;
    /// `slot` holds the moving object's slot on `Cause::Discard` moves.
    rows: Box<[(u8, u8, u16, u16)]>,
    tail: u64,
    /// What the cards of the run did ([`super::acted`]).
    pub(super) acts: super::acted::Acts,
    /// The last row of each kind, so a test can read a field (a cause).
    last: Box<[Option<Event>]>,
}

impl Default for Counts {
    fn default() -> Self {
        Counts {
            by_kind: [0; 256],
            shuffles: [0; 8],
            bottoms: [0; 8],
            puts: [0; 8],
            pick_batch: [None; 8],
            put_batch: [None; 8],
            one_put: None,
            seats: 0,
            scry_offered: None,
            sba_drew: None,
            drew_empty_lost: 0,
            resolutions: 0,
            rows: vec![(0u8, 0u8, 0u16, 0u16); RING].into_boxed_slice(),
            tail: 0,
            acts: super::acted::Acts::default(),
            last: vec![None; 256].into_boxed_slice(),
        }
    }
}

impl Counts {
    /// Events of kind number `kind` kept so far.
    pub fn of(&self, kind: u8) -> u32 {
        self.by_kind.get(usize::from(kind)).copied().unwrap_or(0)
    }

    /// Kept `Shuffle` events for `seat`'s library since the first action (CR 701.24a).
    pub fn shuffles_of(&self, seat: usize) -> u32 {
        self.shuffles.get(seat).copied().unwrap_or(0)
    }

    /// `seat`'s library identity epoch since the first action: each shuffle
    /// (CR 701.24a) starts a new identity; so does each time an effect puts
    /// cards it had set apart back on a library (CR 401.4), or puts more than
    /// one on the bottom in a random order, as the order changes (CR 701.20e).
    pub fn epoch_of(&self, seat: usize) -> u32 {
        let at = |a: &[u32; 8]| a.get(seat).copied().unwrap_or(0);
        at(&self.shuffles) + at(&self.bottoms) + at(&self.puts)
    }

    /// A count for a game of `seats` seats.
    pub(super) fn with_seats(seats: u8) -> Self {
        Counts {
            seats,
            ..Counts::default()
        }
    }

    /// Whether the card in `slot` was last put into a graveyard by an effect
    /// or a mill (CR 701.17), not discarded or destroyed.
    pub fn put_into_graveyard(&self, slot: usize) -> bool {
        let low = self.tail.saturating_sub(RING as u64);
        (low..self.tail).rev().any(|t| {
            self.at(t)
                .and_then(|i| self.rows.get(i))
                .is_some_and(|&(k, _, _, s)| {
                    k == EventKind::ZoneMove as u8
                        && s & MOVE_GRAVE != 0
                        && usize::from(s & !MOVE_GRAVE) == slot
                })
        })
    }

    /// Counts a `Shuffle`; the row's `extra`.
    fn note_shuffle(&mut self, ev: &Event) -> u8 {
        let s = ev.seat();
        let su = usize::from(s);
        if let Some(c) = self.shuffles.get_mut(su) {
            *c = c.saturating_add(1);
        }
        // Cards put into the library by the effect that shuffles it (the
        // shuffle is the batch of the put or the next) are part of the
        // shuffle, not a new order of their own.
        let put = self.put_batch.get(su).copied().flatten();
        if put.is_some_and(|b| ev.batch.wrapping_sub(b) <= 1)
            && let Some(c) = self.puts.get_mut(su)
        {
            *c = c.saturating_sub(1);
            self.put_batch[su] = None;
            return s | SHUFFLE_ABSORBS;
        }
        s
    }

    /// Counts a `LibraryRandomBottom` that put more than one card; the row's
    /// `extra`.
    fn note_bottom(&mut self, ev: &Event) -> u8 {
        let s = ev.seat();
        let many = self.pick_batch.get(usize::from(s)) == Some(&Some(ev.batch));
        if many && let Some(c) = self.bottoms.get_mut(usize::from(s)) {
            *c = c.saturating_add(1);
        }
        if many { s } else { s | BOTTOM_ONE }
    }

    /// Counts the puts from here on as one for each seat (`on`), or each as its
    /// own again.
    pub(super) fn one_put(&mut self, on: bool) {
        self.one_put = on.then_some(0);
    }

    /// The marker of an effect's move onto a library, counted once for the
    /// effect's batch and seat.
    fn library_marker(&mut self, ev: &Event) -> u16 {
        let seat = usize::from(ev.c[0] / 3);
        if ev.cause != Cause::Effect as u8
            || ev.c[0] == zone::NONE
            || !ev.c[0].is_multiple_of(3)
            || seat >= usize::from(self.seats).min(8)
            || self.put_batch[seat] == Some(ev.batch)
            || self.one_put.is_some_and(|m| m & (1 << seat) != 0)
        {
            return 0;
        }
        self.one_put = self.one_put.map(|m| m | 1 << seat);
        self.put_batch[seat] = Some(ev.batch);
        self.puts[seat] = self.puts[seat].saturating_add(1);
        MOVE_LIB | seat as u16
    }

    /// The marker of a move into a graveyard by an effect or a mill.
    fn graveyard_marker(&self, ev: &Event) -> u16 {
        let into = (ev.cause == Cause::Effect as u8 || ev.cause == Cause::Mill as u8)
            && ev.c[0] != zone::NONE
            && ev.c[0] % 3 == 2
            && ev.c[0] / 3 < self.seats;
        if into {
            MOVE_GRAVE | ObjRef::from_u32(ev.a).slot
        } else {
            0
        }
    }

    /// Whether `seat` lost to an empty-library draw SBA check (CR 704.5b).
    pub fn drew_empty_lost(&self, seat: usize) -> bool {
        seat < 8 && self.drew_empty_lost & (1 << seat) != 0
    }

    /// The last row of kind number `kind` appended (rolled back or not).
    pub fn last(&self, kind: u8) -> Option<Event> {
        self.last.get(usize::from(kind)).copied().flatten()
    }

    /// Current monotonic row tail of the log.
    pub fn tail(&self) -> u64 {
        self.tail
    }

    /// Completed spell or ability resolutions kept since the first action.
    pub fn resolutions(&self) -> u32 {
        self.resolutions
    }

    /// `(batch, slot)` of every kept `Cause::Discard` zone move at or after `since`.
    pub fn discarded_since(&self, since: u64) -> Vec<(u16, u16)> {
        let start = since.max(self.tail.saturating_sub(RING as u64));
        let mut out = Vec::new();
        for t in start..self.tail {
            if let Some(&(k, extra, batch, slot)) = self.at(t).and_then(|i| self.rows.get(i))
                && k == EventKind::ZoneMove as u8
                && extra == Cause::Discard as u8
            {
                out.push((batch, slot));
            }
        }
        out
    }

    /// Forgets every row: `events` counts from the first action (16).
    pub fn clear(&mut self) {
        self.by_kind = [0; 256];
        self.shuffles = [0; 8];
        self.bottoms = [0; 8];
        self.puts = [0; 8];
        self.pick_batch = [None; 8];
        self.put_batch = [None; 8];
        self.one_put = None;
        self.sba_drew = None;
        self.drew_empty_lost = 0;
        self.resolutions = 0;
        self.tail = 0;
        self.acts.clear();
        self.last.iter_mut().for_each(|l| *l = None);
    }

    /// Clears the count of kind number `kind` (mutation fixtures only).
    pub(super) fn clear_kind(&mut self, kind: u8) {
        if let Some(c) = self.by_kind.get_mut(usize::from(kind)) {
            *c = 0;
        }
        if kind == EventKind::Shuffle as u8 {
            self.shuffles = [0; 8];
        }
    }

    fn at(&self, t: u64) -> Option<usize> {
        usize::try_from(t % RING as u64).ok()
    }
}

impl CoreEngine {
    /// Counts the cards put on a library from here on as one order (`on`), or
    /// each batch as its own again ([`Counts::epoch_of`]).
    pub fn one_put(&mut self, on: bool) {
        match &mut self.game {
            Some(Either::N2(g)) => g.log.one_put(on),
            Some(Either::N4(g)) => g.log.one_put(on),
            Some(Either::N8(g)) => g.log.one_put(on),
            None => {}
        }
    }
}

impl FullLog for Counts {
    fn append(&mut self, ev: &Event) {
        let k = ev.kind;
        if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
            *c = c.saturating_add(1);
        }
        let mut extra = 0u8;
        let mut slot = 0u16;
        if k == EventKind::Shuffle as u8 {
            extra = self.note_shuffle(ev);
        } else if k == EventKind::LibraryRandomBottom as u8 {
            extra = self.note_bottom(ev);
        } else if k == EventKind::Chance as u8 && ev.cause == Purpose::Pick as u8 {
            if let Some(b) = self.pick_batch.get_mut(usize::from(ev.seat())) {
                *b = Some(ev.batch);
            }
        } else if k == EventKind::SbaChecked as u8 {
            self.sba_drew = Some((ev.batch, ev.a as u8));
        } else if k == EventKind::SeatLeaves as u8
            && ev.cause == leave_cause::LOSE
            && let Some((batch, mask)) = self.sba_drew
            && batch == ev.batch
        {
            let added = (ev.b as u8 & mask) & !self.drew_empty_lost;
            self.drew_empty_lost |= added;
            extra = added;
        } else if k == EventKind::PopStack as u8 || k == EventKind::ZoneMove as u8 {
            extra = ev.cause;
            if ev.cause == Cause::Resolve as u8 {
                self.resolutions = self.resolutions.saturating_add(1);
            } else if k == EventKind::ZoneMove as u8 && ev.cause == Cause::Discard as u8 {
                slot = ObjRef::from_u32(ev.a).slot;
            } else if k == EventKind::ZoneMove as u8 {
                slot = self.graveyard_marker(ev);
                if slot == 0 {
                    slot = self.library_marker(ev);
                }
            }
        }
        if let Some(l) = self.last.get_mut(usize::from(k)) {
            *l = Some(*ev);
        }
        if let Some(i) = self.at(self.tail)
            && let Some(r) = self.rows.get_mut(i)
        {
            *r = (k, extra, ev.batch, slot);
        }
        self.acts.note(self.tail, ev);
        self.tail += 1;
    }

    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.tail,
            chain_hash: 0,
        }
    }

    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        let oldest = self.tail.saturating_sub(RING as u64);
        if mark.ring_tail > self.tail {
            Err(FullLogError::Ahead {
                mark: mark.ring_tail,
                tail: self.tail,
            })
        } else if mark.ring_tail < oldest {
            Err(FullLogError::Overwritten {
                mark: mark.ring_tail,
                oldest,
            })
        } else {
            Ok(())
        }
    }

    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.check(mark)?;
        self.acts.undo(mark.ring_tail);
        while self.tail > mark.ring_tail {
            self.tail -= 1;
            let (k, extra, _, slot) = self
                .at(self.tail)
                .and_then(|i| self.rows.get(i))
                .copied()
                .unwrap_or((0, 0, 0, 0));
            if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
                *c = c.saturating_sub(1);
            }
            if k == EventKind::Shuffle as u8 {
                let seat = usize::from(extra & 7);
                if let Some(c) = self.shuffles.get_mut(seat) {
                    *c = c.saturating_sub(1);
                }
                if extra & SHUFFLE_ABSORBS != 0
                    && let Some(c) = self.puts.get_mut(seat)
                {
                    *c = c.saturating_add(1);
                }
            } else if k == EventKind::LibraryRandomBottom as u8 {
                if extra & BOTTOM_ONE == 0
                    && let Some(c) = self.bottoms.get_mut(usize::from(extra & 7))
                {
                    *c = c.saturating_sub(1);
                }
            } else if k == EventKind::SbaChecked as u8 {
                self.sba_drew = None;
            } else if k == EventKind::SeatLeaves as u8 {
                self.drew_empty_lost &= !extra;
            } else if (k == EventKind::PopStack as u8 || k == EventKind::ZoneMove as u8)
                && extra == Cause::Resolve as u8
            {
                self.resolutions = self.resolutions.saturating_sub(1);
            } else if k == EventKind::ZoneMove as u8
                && slot & MOVE_LIB != 0
                && let Some(c) = self.puts.get_mut(usize::from(slot & 7))
            {
                *c = c.saturating_sub(1);
                self.put_batch[usize::from(slot & 7)] = None;
                self.one_put = self.one_put.map(|m| m & !(1 << (slot & 7)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::event::SourceFlag;

    #[test]
    fn shuffles_and_drew_empty_lost_track_per_seat_and_rollback() {
        let mut log = Counts::default();
        log.append(&Event::shuffle(1, 0, 0, SourceFlag::Rng));
        let m = log.mark();
        log.append(&Event::shuffle(2, 1, 0, SourceFlag::Rng));
        log.append(&Event::shuffle(3, 0, 0, SourceFlag::Rng));
        assert_eq!((log.shuffles_of(0), log.shuffles_of(1)), (2, 1));
        log.restore(m).expect("restore");
        assert_eq!((log.shuffles_of(0), log.shuffles_of(1)), (1, 0));

        let m2 = log.mark();
        log.append(&Event::new(EventKind::SbaChecked, 4).with_a(0b10));
        log.append(
            &Event::new(EventKind::SeatLeaves, 4)
                .with_b(0b10)
                .with_cause(leave_cause::LOSE),
        );
        // A different batch or concession does not mark empty-library loss.
        log.append(
            &Event::new(EventKind::SeatLeaves, 5)
                .with_b(0b01)
                .with_cause(leave_cause::LOSE),
        );
        assert!(!log.drew_empty_lost(0));
        assert!(log.drew_empty_lost(1));
        log.restore(m2).expect("restore drew_empty");
        assert!(!log.drew_empty_lost(1));
        log.clear();
        assert_eq!(log.shuffles_of(0), 0);
    }

    #[test]
    fn resolutions_and_discards_track_and_rollback() {
        let mut log = Counts::default();
        let o1 = ObjRef {
            slot: 3,
            incarnation: 1,
        };
        let o2 = ObjRef {
            slot: 7,
            incarnation: 2,
        };
        let before = log.tail();
        log.append(&Event::zone_move(1, o1.to_u32(), 0, Cause::Discard));
        log.append(&Event::new(EventKind::PopStack, 1).with_cause(Cause::Resolve as u8));
        let mark = log.mark();
        log.append(&Event::zone_move(2, o2.to_u32(), 0, Cause::Discard));
        log.append(&Event::zone_move(2, o2.to_u32(), 0, Cause::Resolve));
        assert_eq!(log.resolutions(), 2);
        assert_eq!(log.discarded_since(before), vec![(1, 3), (2, 7)]);
        log.restore(mark).expect("restore");
        assert_eq!(log.resolutions(), 1);
        assert_eq!(log.discarded_since(before), vec![(1, 3)]);
        log.clear();
        assert_eq!(log.resolutions(), 0);
        assert!(log.discarded_since(0).is_empty());
    }

    #[test]
    fn a_card_put_into_a_graveyard_by_an_effect_is_told_from_a_discard() {
        let mut log = Counts::with_seats(2);
        let obj = |slot: u16| {
            ObjRef {
                slot,
                incarnation: 1,
            }
            .to_u32()
        };
        let grave = u32::from(zone::graveyard(0));
        log.append(&Event::zone_move(1, obj(3), grave, Cause::Effect));
        log.append(&Event::zone_move(1, obj(4), grave, Cause::Discard));
        assert!(log.put_into_graveyard(3));
        assert!(!log.put_into_graveyard(4));
    }

    #[test]
    fn the_epoch_counts_shuffles_puts_back_and_reorders_of_several_cards() {
        let mut log = Counts::with_seats(2);
        let obj = ObjRef {
            slot: 1,
            incarnation: 1,
        }
        .to_u32();
        let lib = u32::from(zone::library(0));
        // A found card goes back on top after the shuffle: 2.
        log.append(&Event::shuffle(1, 0, 0, SourceFlag::Rng));
        log.append(&Event::zone_move(1, obj, lib, Cause::Effect));
        assert_eq!(log.epoch_of(0), 2);
        // The put of one effect counts once, however many cards it puts.
        log.append(&Event::zone_move(2, obj, lib, Cause::Effect));
        log.append(&Event::zone_move(2, obj, lib, Cause::Effect));
        assert_eq!(log.epoch_of(0), 3);
        // Cards put in and shuffled by one effect are one shuffle.
        log.append(&Event::zone_move(3, obj, lib, Cause::Effect));
        log.append(&Event::shuffle(4, 0, 0, SourceFlag::Rng));
        assert_eq!(log.epoch_of(0), 4);
        let m = log.mark();
        log.append(&Event::zone_move(6, obj, lib, Cause::Effect));
        log.append(&Event::shuffle(6, 0, 0, SourceFlag::Rng));
        assert_eq!(log.epoch_of(0), 5);
        log.restore(m).expect("restore");
        assert_eq!(log.epoch_of(0), 4);
        assert_eq!(log.epoch_of(1), 0);
    }

    #[test]
    fn a_list_put_card_by_card_is_one_order() {
        let mut log = Counts::with_seats(2);
        let put = |batch, seat| {
            let obj = ObjRef {
                slot: batch,
                incarnation: 1,
            };
            Event::zone_move(
                batch,
                obj.to_u32(),
                u32::from(zone::library(seat)),
                Cause::Effect,
            )
        };
        log.append(&put(1, 0));
        log.one_put(true);
        let m = log.mark();
        log.append(&put(2, 0));
        log.append(&put(3, 0));
        log.append(&put(4, 1));
        assert_eq!((log.epoch_of(0), log.epoch_of(1)), (2, 1));
        // A rolled-back list counts again when it is put again.
        log.restore(m).expect("restore");
        assert_eq!((log.epoch_of(0), log.epoch_of(1)), (1, 0));
        log.append(&put(5, 0));
        log.append(&put(6, 0));
        assert_eq!(log.epoch_of(0), 2);
        log.one_put(false);
        log.append(&put(7, 0));
        assert_eq!(log.epoch_of(0), 3);
    }

    #[test]
    fn a_random_bottom_of_one_card_changes_no_order() {
        let mut log = Counts::with_seats(1);
        let pick = |batch| Event::chance(batch, Purpose::Pick, 2, 0, SourceFlag::Rng).with_seat(0);
        let bottom = |batch| Event::new(EventKind::LibraryRandomBottom, batch).with_seat(0);
        log.append(&bottom(1));
        assert_eq!(log.epoch_of(0), 0);
        let m = log.mark();
        log.append(&pick(2));
        log.append(&bottom(2));
        assert_eq!(log.epoch_of(0), 1);
        log.restore(m).expect("restore");
        assert_eq!(log.epoch_of(0), 0);
    }
}
