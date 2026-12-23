//! The objects created during play, for their refs (`gx_oracle::canon`, `0x4000 + n`). A token can
//! leave before the next decision and its trigger still names it (CR 111.7, 603.10a), so the
//! creations are read from the event log and not from the board alone.

use gx_state::event::Event;
use gx_state::event::emit::CREATE_PATCH;
use gx_state::store::ObjRef;
use gx_state::zone;

/// One creation of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Made {
    pub slot: u16,
    pub batch: u16,
    pub owner: u8,
    /// The log's position at the creation.
    at: u64,
    /// The incarnation that left that zone, and the log's position then.
    left: Option<(u16, u64)>,
}

impl Made {
    /// The incarnation it had, when it has left the zone it was made in.
    pub fn gone(&self) -> Option<u16> {
        self.left.map(|l| l.0)
    }
}

/// The creations since the last time they were taken, in order.
#[derive(Default)]
pub struct Births(Vec<Made>);

impl Births {
    /// Reads a zone move at log position `at`.
    pub fn zone_move(&mut self, ev: &Event, at: u64) {
        let obj = ObjRef::from_u32(ev.a);
        if ev.cause == zone::Cause::Create as u8 {
            let patched = ev.flags() & CREATE_PATCH != 0;
            self.0.push(Made {
                slot: obj.slot,
                batch: ev.batch,
                owner: if patched {
                    ev.seat()
                } else {
                    (ev.b >> 24) as u8
                },
                at,
                left: None,
            });
        } else if let Some(m) = self.0.iter_mut().rev().find(|m| m.slot == obj.slot) {
            m.left.get_or_insert((obj.incarnation, at));
        }
    }

    /// Takes back what the log took back: every row from position `to` on.
    pub fn restore(&mut self, to: u64) {
        self.0.retain(|m| m.at < to);
        for m in &mut self.0 {
            m.left = m.left.filter(|l| l.1 < to);
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn drain(&mut self) -> std::vec::Drain<'_, Made> {
        self.0.drain(..)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::zone::{Cause, Pos, pack_dest};

    const FIELD: u8 = 9;

    fn made(births: &mut Births, slot: u16, at: u64) {
        let ev = Event::zone_move(
            4,
            u32::from(slot),
            pack_dest(FIELD, Pos::Top),
            Cause::Create,
        );
        births.zone_move(&ev.with_b(7 | 1 << 24), at);
    }

    fn dies(births: &mut Births, slot: u16, incarnation: u16, at: u64) {
        let obj = ObjRef { slot, incarnation };
        let ev = Event::zone_move(5, obj.to_u32(), pack_dest(2, Pos::Top), Cause::Sba);
        births.zone_move(&ev, at);
    }

    #[test]
    fn a_token_that_is_gone_keeps_the_incarnation_it_left_with() {
        let mut b = Births::default();
        for (slot, at) in [(20, 0), (21, 1), (22, 2)] {
            made(&mut b, slot, at);
        }
        dies(&mut b, 21, 6, 3);
        // Its later moves are another object's.
        dies(&mut b, 21, 7, 4);
        let got: Vec<_> = b.drain().map(|m| (m.slot, m.owner, m.gone())).collect();
        assert_eq!(got, [(20, 1, None), (21, 1, Some(6)), (22, 1, None)]);
    }

    #[test]
    fn a_creation_taken_back_is_forgotten() {
        let mut b = Births::default();
        made(&mut b, 20, 0);
        dies(&mut b, 20, 6, 1);
        made(&mut b, 21, 2);
        b.restore(1);
        let left: Vec<Made> = b.drain().collect();
        assert_eq!(left.len(), 1);
        assert_eq!((left[0].slot, left[0].gone()), (20, None));
    }
}
