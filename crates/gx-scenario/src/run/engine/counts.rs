//! `gx-scenario::run::engine::counts`: [`Counts`], the `Full` log of a
//! scenario run (16 "`events KIND N`"; 03 "Undo marks"; D6).
//!
//! It keeps the kind of every row in a ring as well as the counts, so a
//! rollback to an undo mark (CR 734.1: an illegal cast or activation is
//! undone) takes its rows back out of the counts: `events KIND N` counts
//! only the events the game kept (REVIEW-228 F6).

use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark};

/// Rows the ring holds: a mark older than this many rows cannot roll back.
const RING: usize = 4096;

/// Event counts by kind since the first action, over a ring of row kinds.
#[derive(Clone, Debug)]
pub struct Counts {
    by_kind: [u32; 128],
    rows: Box<[u8]>,
    tail: u64,
    /// The last row of each kind, so a test can read a field (a cause).
    last: Box<[Option<Event>]>,
}

impl Default for Counts {
    fn default() -> Self {
        Counts {
            by_kind: [0; 128],
            rows: vec![0u8; RING].into_boxed_slice(),
            tail: 0,
            last: vec![None; 128].into_boxed_slice(),
        }
    }
}

impl Counts {
    /// Events of kind number `kind` kept so far.
    pub fn of(&self, kind: u8) -> u32 {
        self.by_kind
            .get(usize::from(kind & 0x7f))
            .copied()
            .unwrap_or(0)
    }

    /// The last row of kind number `kind` appended (rolled back or not).
    pub fn last(&self, kind: u8) -> Option<Event> {
        self.last.get(usize::from(kind & 0x7f)).copied().flatten()
    }

    /// Forgets every row: `events` counts from the first action (16).
    pub fn clear(&mut self) {
        self.by_kind = [0; 128];
        self.tail = 0;
        self.last.iter_mut().for_each(|l| *l = None);
    }

    /// Clears the count of kind number `kind` (mutation fixtures only).
    pub(super) fn clear_kind(&mut self, kind: u8) {
        if let Some(c) = self.by_kind.get_mut(usize::from(kind & 0x7f)) {
            *c = 0;
        }
    }

    fn at(&self, t: u64) -> Option<usize> {
        usize::try_from(t % RING as u64).ok()
    }
}

impl FullLog for Counts {
    fn append(&mut self, ev: &Event) {
        let k = ev.kind & 0x7f;
        if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
            *c = c.saturating_add(1);
        }
        if let Some(l) = self.last.get_mut(usize::from(k)) {
            *l = Some(*ev);
        }
        if let Some(i) = self.at(self.tail)
            && let Some(r) = self.rows.get_mut(i)
        {
            *r = k;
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
            let k = self
                .at(self.tail)
                .and_then(|i| self.rows.get(i))
                .copied()
                .unwrap_or(0);
            if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
                *c = c.saturating_sub(1);
            }
        }
        Ok(())
    }
}
