//! What the public objects do to each other: attacks, blocks, stack targets
//! and stack order ([`SeatView::attacks`], [`SeatView::blocks`],
//! [`SeatView::stack_targets`], [`SeatView::stack_index`]).
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("The seat
//! view an encoder reads"). Every fact here is public to every seat: an
//! attack and what it attacks are declared (CR 508.1b, 508.1j), so are blocks
//! (509.1a, 509.1i), a stack object's targets are announced (601.2c, 602.2b,
//! 603.3d) and the stack's order is public (405.1). Each reads the store
//! through the view's own naming: an object is its list position and a seat
//! is relative, never a slot.
//!
//! Cost: [`SeatView::attacks`] and [`SeatView::blocks`] read the combat
//! table's rows in use (none outside combat), each object named costing one
//! zone scan (the view's zone offset table); [`SeatView::stack_targets`]
//! reads each stack object's targets run. No allocation.

use gx_core::exec::{SEAT_LIMIT, UNCHOSEN};
use gx_state::event::emit::combat_role;
use gx_state::store::{ObjRef, resolve};

use super::{Named, Place, SeatView};

/// One attacking creature and what it attacks now (CR 508.1b, 508.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attack {
    /// The attacker's list position.
    pub attacker: u16,
    /// What it attacks: a seat ([`Named::Seat`], relative), a planeswalker or
    /// battle ([`Named::Object`]), or [`Named::Unlisted`] once that permanent
    /// has left combat or the battlefield (CR 506.4c: it attacks nothing).
    pub target: Named,
}

/// One block: a blocking creature and an attacker it blocks (CR 509.1a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocking {
    /// The blocker's list position.
    pub blocker: u16,
    /// The attacker's list position.
    pub attacker: u16,
}

/// One target of a stack object (CR 601.2c, 115.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackTarget {
    /// The stack object's list position.
    pub source: u16,
    /// Which of its targets, in the order chosen (0 the first).
    pub index: u8,
    /// The target: a seat (relative), a listed object, [`Named::None`] for an
    /// unchosen optional target or a target of an unchosen mode
    /// (`stack_word::UNCHOSEN`), or [`Named::Unlisted`] for an object that has
    /// left its zone or that the viewer does not list.
    pub target: Named,
}

impl SeatView<'_> {
    /// The live attackers in combat-row order, each with what it attacks. An
    /// attacker the view does not list (none: attackers are on the
    /// battlefield) is skipped.
    pub fn attacks(&self) -> impl Iterator<Item = Attack> + '_ {
        let rows = self.b.combat_rows();
        rows.iter()
            .filter(|c| c.flags & combat_role::MASK == combat_role::ATTACKER)
            .filter_map(move |c| {
                let at = self.position(resolve(self.b.slots, ObjRef::from_u32(c.obj))?)?;
                Some(Attack {
                    attacker: at,
                    target: self.attack_target(c.target),
                })
            })
    }

    /// What an attack target word names: a seat below the seat limit, else a
    /// permanent while it has a live attacked row (CR 506.4c).
    fn attack_target(&self, t: u32) -> Named {
        if t < SEAT_LIMIT {
            return self.seat_named(t);
        }
        let attacked = self
            .b
            .combat_rows()
            .iter()
            .any(|c| c.obj == t && c.flags & combat_role::MASK == combat_role::ATTACKED);
        match resolve(self.b.slots, ObjRef::from_u32(t)) {
            Some(s) if attacked => self.named_slot(s),
            _ => Named::Unlisted,
        }
    }

    /// The live blocks in block-pair order. A pair whose blocker or attacker
    /// left combat is skipped.
    pub fn blocks(&self) -> impl Iterator<Item = Blocking> + '_ {
        self.b.block_pairs().iter().filter_map(move |p| {
            let attacker_row = self.b.combat_rows().get(usize::from(p.attacker))?;
            if attacker_row.flags & combat_role::MASK != combat_role::ATTACKER {
                return None;
            }
            Some(Blocking {
                blocker: self.position(self.b.combat_slot(p.blocker)?)?,
                attacker: self.position(self.b.combat_slot(p.attacker)?)?,
            })
        })
    }

    /// The list position of the first stack object (the top), and the stack's
    /// listed zone index.
    fn stack_zone(&self) -> Option<(usize, u16)> {
        let i = self.zones().position(|l| l.place == Place::Stack)?;
        Some((i, *self.offs().get(i)?))
    }

    /// The stack position of the object at list position `at`: 0 the top
    /// (CR 405.2, 405.5), `None` when `at` is not on the stack.
    pub fn stack_index(&self, at: u16) -> Option<u16> {
        let (_, top) = self.stack_zone()?;
        let k = at.checked_sub(top)?;
        (usize::from(k) < self.stack_len()).then_some(k)
    }

    /// Every stack object's targets, the top object first, each in target
    /// order.
    pub fn stack_targets(&self) -> impl Iterator<Item = StackTarget> + '_ {
        let (z, top) = self.stack_zone().unwrap_or((usize::MAX, 0));
        let stack = self.zones().nth(z).map_or(&[][..], |l| self.b.zone(l.zone));
        stack.iter().enumerate().flat_map(move |(k, &slot)| {
            let source = top.saturating_add(k as u16);
            self.b
                .target_run(slot)
                .iter()
                .enumerate()
                .map(move |(i, t)| StackTarget {
                    source,
                    index: i as u8,
                    target: self.target_word(t.to_u32()),
                })
        })
    }

    /// What a targets-pool word names: [`Named::None`] for an unwritten entry
    /// ([`UNCHOSEN`]), a seat below the seat limit (seat 0 is the zero word),
    /// else an object while it is still the object chosen (CR 608.2b).
    fn target_word(&self, t: u32) -> Named {
        if t == UNCHOSEN {
            return Named::None;
        }
        if t < SEAT_LIMIT {
            return self.seat_named(t);
        }
        resolve(self.b.slots, ObjRef::from_u32(t)).map_or(Named::Unlisted, |s| self.named_slot(s))
    }
}
