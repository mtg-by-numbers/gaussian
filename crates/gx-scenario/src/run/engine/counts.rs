//! `gx-scenario::run::engine::counts`: [`Counts`], the `Full` log of a
//! scenario run (16 "`events KIND N`"; 03 "Undo marks"; D6).
//!
//! It keeps the kind of every row in a ring as well as the counts, so a
//! rollback to an undo mark (CR 734.1: an illegal cast or activation is
//! undone) takes its rows back out of the counts: `events KIND N` counts
//! only the events the game kept.

use gx_state::event::{Event, EventKind, emit::leave_cause};
use gx_state::journal::{FullLog, FullLogError, FullMark};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};

/// Rows the ring holds: a mark older than this many rows cannot roll back.
const RING: usize = 4096;

/// A ring row's marker: a move into a graveyard by an effect or a mill, the
/// object's slot in the low bits.
const MOVE_GRAVE: u16 = 0x2000;

/// Event counts by kind since the first action, over a ring of row kinds.
#[derive(Clone, Debug)]
pub struct Counts {
    by_kind: [u32; 256],
    /// Kept `Shuffle` events per seat (CR 701.24a).
    shuffles: [u32; 8],
    /// Kept `LibraryRandomBottom` events per seat (CR 401.4): not a shuffle,
    /// it orders cards the player has seen.
    bottoms: [u32; 8],
    /// Cards taken out of a seat's library by a pick from it (a search's
    /// finds, a look's choice; CR 701.23, 701.20e), each a change of the
    /// library's hidden contents.
    picks: [u32; 8],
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
    /// The last row of each kind, so a test can read a field (a cause).
    last: Box<[Option<Event>]>,
}

impl Default for Counts {
    fn default() -> Self {
        Counts {
            by_kind: [0; 256],
            shuffles: [0; 8],
            bottoms: [0; 8],
            picks: [0; 8],
            seats: 0,
            scry_offered: None,
            sba_drew: None,
            drew_empty_lost: 0,
            resolutions: 0,
            rows: vec![(0u8, 0u8, 0u16, 0u16); RING].into_boxed_slice(),
            tail: 0,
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
    /// (CR 701.24a) starts a new identity; so do cards put on the bottom in a
    /// random order (CR 401.4), but only once a pick took a card from the seen
    /// ones (CR 701.20e): ordering all of them back changes nothing.
    pub fn epoch_of(&self, seat: usize) -> u32 {
        let at = |a: &[u32; 8]| a.get(seat).copied().unwrap_or(0);
        at(&self.shuffles)
            + if at(&self.picks) > 0 {
                at(&self.bottoms)
            } else {
                0
            }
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

    /// Records one card picked out of `seat`'s library.
    pub(super) fn note_pick(&mut self, seat: u8) {
        if let Some(c) = self.picks.get_mut(usize::from(seat)) {
            *c = c.saturating_add(1);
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
        self.sba_drew = None;
        self.drew_empty_lost = 0;
        self.resolutions = 0;
        self.tail = 0;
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

impl FullLog for Counts {
    fn append(&mut self, ev: &Event) {
        let k = ev.kind;
        if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
            *c = c.saturating_add(1);
        }
        let mut extra = 0u8;
        let mut slot = 0u16;
        if k == EventKind::Shuffle as u8 || k == EventKind::LibraryRandomBottom as u8 {
            let s = ev.seat();
            let counter = if k == EventKind::Shuffle as u8 {
                &mut self.shuffles
            } else {
                &mut self.bottoms
            };
            if let Some(c) = counter.get_mut(usize::from(s)) {
                *c = c.saturating_add(1);
            }
            extra = s;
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
        while self.tail > mark.ring_tail {
            self.tail -= 1;
            let (k, extra, _, _) = self
                .at(self.tail)
                .and_then(|i| self.rows.get(i))
                .copied()
                .unwrap_or((0, 0, 0, 0));
            if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
                *c = c.saturating_sub(1);
            }
            if k == EventKind::Shuffle as u8 || k == EventKind::LibraryRandomBottom as u8 {
                let counter = if k == EventKind::Shuffle as u8 {
                    &mut self.shuffles
                } else {
                    &mut self.bottoms
                };
                if let Some(c) = counter.get_mut(usize::from(extra)) {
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
}
