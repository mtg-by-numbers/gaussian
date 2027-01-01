//! The [`Board`]: a read-only borrow of one store's regions.
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("The seat
//! view an encoder reads").

use gx_core::control::combat;
use gx_state::event::EmitStore;
use gx_state::event::emit::{combat_at, combat_role};
use gx_state::store::d01_store_identity_zones::{CounterCell, Lki, Seat, SeatFacts, Slot};
use gx_state::store::d04_control_stack::TurnPlan;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::d10_combat::{BlockPair, Combatant};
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
    pub(super) facts: &'a [u64],
    /// Who controls whom (CR 724.1): whose secret answers a seat knows.
    pub(super) seat_facts: &'a [SeatFacts],
    pub(super) counter_spill: &'a [CounterCell],
    pub(super) history: &'a [[u16; 64]],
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
    /// The block pairs in use (10 "Combat table"), and the stack objects'
    /// targets pool (05 "Targets"): what [`super::SeatView::blocks`] and
    /// [`super::SeatView::stack_targets`] read.
    block_pairs: &'a [BlockPair],
    pairs: usize,
    /// The number of the turn's combat phase, from 1 (10 "Combat header").
    pub(super) phase: u8,
    pub(super) targets: &'a [ObjRef],
    /// Continuous effect records (06), their free mask, and locked target sets.
    ce: &'a [CeRecord],
    ce_free: &'a [u32],
    locked: &'a [u32],
    /// CR 607 linked-ability / object-mark records (05) and their free mask.
    links: &'a [LinkedAbilityRecord],
    links_free: &'a [u32],
    /// The last-known-information rows (01), for [`super::SeatView::departed_source`].
    pub(super) lki: &'a [Lki],
    pub(super) lki_free: &'a [u32],
}

impl<'a> Board<'a> {
    /// The board of store `g`, borrowed read-only. `chars` is the `derived`
    /// view after a successful `gx_view::chars::pull`, or `None` when the
    /// caller has no current `chars` (no derived numbers are then read: power,
    /// toughness and types are 0).
    pub fn from_ref<G: EmitStore + ?Sized>(g: &'a G, chars: Option<View<'a>>) -> Self {
        let r = g.regions_ref();
        Board {
            n: r.n,
            slots: r.slots,
            facts: r.facts,
            seat_facts: r.seat_facts,
            counter_spill: r.counter_spill,
            history: r.history,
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
            rows: combat::rows(r.combat),
            pairs: usize::from(u16::from_le_bytes([
                r.combat.get(combat_at::N_PAIRS).copied().unwrap_or(0),
                r.combat.get(combat_at::N_PAIRS + 1).copied().unwrap_or(0),
            ])),
            phase: r.combat.get(combat_at::PHASE_IX).copied().unwrap_or(0),
            block_pairs: r.block_pairs,
            targets: r.targets,
            ce: r.ce,
            ce_free: r.ce_free,
            locked: r.locked,
            links: r.links,
            links_free: r.links_free,
            lki: r.lki,
            lki_free: r.lki_free,
        }
    }

    /// The board of store `g`. Delegates to [`Board::from_ref`].
    pub fn new<G: EmitStore + ?Sized>(g: &'a mut G, chars: Option<View<'a>>) -> Self {
        Self::from_ref(&*g, chars)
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

    /// The combat table's rows in use, live and removed (a removed row is
    /// zero: no role, no object).
    pub(super) fn combat_rows(&self) -> &'a [Combatant] {
        self.combatants.get(..self.rows).unwrap_or(self.combatants)
    }

    /// The block pairs in use; a pair whose blocker left combat holds no
    /// blocker row (CR 509.1h: its attacker stays blocked).
    pub(super) fn block_pairs(&self) -> &'a [BlockPair] {
        self.block_pairs
            .get(..self.pairs)
            .unwrap_or(self.block_pairs)
    }

    /// The live object of combat row `row`, when the row is in use and has one.
    pub(super) fn combat_slot(&self, row: u16) -> Option<u16> {
        let c = self.combat_rows().get(usize::from(row))?;
        resolve(self.slots, ObjRef::from_u32(c.obj))
    }

    /// The targets run of the stack object in `slot` (slot `targets_at`):
    /// its entries in target order, empty when it has none.
    pub(super) fn target_run(&self, slot: u16) -> &'a [ObjRef] {
        let run = self
            .slots
            .get(usize::from(slot))
            .and_then(|s| gx_state::event::stack_word::run(s.targets_at));
        run.and_then(|(first, n)| self.targets.get(first..first + n))
            .unwrap_or(&[])
    }

    pub(super) fn seat(&self, s: usize) -> Option<&'a Seat> {
        self.seats.get(s)
    }

    pub(super) fn ce(&self) -> &'a [CeRecord] {
        self.ce
    }

    pub(super) fn ce_free(&self) -> &'a [u32] {
        self.ce_free
    }

    pub(super) fn locked(&self) -> &'a [u32] {
        self.locked
    }

    pub(super) fn links(&self) -> &'a [LinkedAbilityRecord] {
        self.links
    }

    pub(super) fn links_free(&self) -> &'a [u32] {
        self.links_free
    }
}
