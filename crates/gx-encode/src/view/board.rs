//! The [`Board`]: a read-only borrow of one store's regions.
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("The seat
//! view an encoder reads").

use gx_core::control::combat;
use gx_state::event::EmitStore;
use gx_state::event::emit::combat_role;
use gx_state::store::d01_store_identity_zones::{Seat, Slot};
use gx_state::store::d04_control_stack::TurnPlan;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::d10_combat::Combatant;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, ZoneHeader};
use gx_view::chars;
use gx_view::derive::View;

/// A read-only borrow of one store's regions and, when pulled current, its
/// `chars` (06): what a hidden encoder reads, and what a [`SeatView`]
/// projects. Build it from a store at a decision; it changes nothing.
pub struct Board<'a> {
    pub(super) n: usize,
    pub(super) slots: &'a [Slot],
    pub(super) order: &'a [u16],
    pub(super) zones: &'a [ZoneHeader],
    pub(super) index: &'a [u8; 256],
    pub(super) seat_fields: &'a [u8; 8],
    pub(super) seats: &'a [Seat],
    pub(super) cmd_damage: &'a [u8],
    pub(super) turn: &'a TurnPlan,
    pub(super) frames: &'a [u8],
    pub(super) used: u16,
    /// Byte offset of the top control frame, when the stack holds one: the
    /// frame that poses the open decision.
    pub(super) top: Option<u16>,
    /// The pending trigger rows (08): what an `ORDER` option's source is.
    pub(super) pending: &'a [Pending],
    /// The pending free mask: bit set = row free.
    pub(super) pending_free: &'a [u32],
    pub(super) chars: Option<View<'a>>,
    combatants: &'a [Combatant],
    rows: usize,
}

impl<'a> Board<'a> {
    /// The board of store `g`. `chars` is the `derived` view after a
    /// successful `gx_view::chars::pull`, or `None` when the caller has no
    /// current `chars` (no derived numbers are then read: power, toughness
    /// and types are 0).
    pub fn new<G: EmitStore + ?Sized>(g: &'a mut G, chars: Option<View<'a>>) -> Self {
        let r = g.regions();
        Board {
            n: r.n,
            slots: r.slots,
            order: r.order,
            zones: r.zones,
            index: r.index,
            seat_fields: &r.header.seat_fields,
            seats: r.seats,
            cmd_damage: r.cmd_damage,
            turn: r.turn_plan,
            used: r.control.used,
            top: (r.control.depth > 0).then_some(r.control.top),
            frames: r.frames,
            pending: r.pending,
            pending_free: r.pending_free,
            chars,
            combatants: r.combatants,
            rows: combat::rows(&*r.combat),
        }
    }

    /// Seat count N of the layout.
    pub fn layout_seats(&self) -> usize {
        self.n
    }

    /// Seats in this game (13-seat-header byte 0; N while it is 0).
    pub fn seats(&self) -> usize {
        match usize::from(self.seat_fields[0]) {
            0 => self.n,
            k => k.min(self.n),
        }
    }

    /// Every slot, hidden or not (a hidden encoder's read).
    pub fn slots(&self) -> &'a [Slot] {
        self.slots
    }

    /// The slots of zone `z`, top first (a hidden encoder's read).
    pub fn zone(&self, z: u8) -> &'a [u16] {
        zone::segment(self.order, self.zones, self.index, z)
    }

    /// Slot `slot`'s `chars` entry, when `chars` is current.
    pub fn chars(&self, slot: usize) -> Option<ChEntry> {
        self.chars.as_ref().and_then(|v| chars::get(v, slot))
    }

    /// Slot `slot`'s view-relevant `chars` fields without decoding the full
    /// 56-byte [`ChEntry`].
    #[inline(always)]
    pub(super) fn view_fields(&self, slot: usize) -> Option<chars::ViewFields> {
        self.chars
            .as_ref()
            .and_then(|v| chars::view_fields(v, slot))
    }

    /// The slot of the attacker in combat row `row`, when the row is live in
    /// the table, is an attacker's, and its object is still there.
    pub(super) fn attacker_slot(&self, row: u32) -> Option<u16> {
        let c = self.combatants.get(..self.rows)?.get(row as usize)?;
        if c.flags & combat_role::MASK != combat_role::ATTACKER {
            return None;
        }
        resolve(self.slots, ObjRef::from_u32(c.obj))
    }

    pub(super) fn seat(&self, s: usize) -> Option<&'a Seat> {
        self.seats.get(s)
    }
}
