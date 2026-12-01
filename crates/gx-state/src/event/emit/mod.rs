//! `emit`: the one mutation door (03 "Algorithms", D4). It journals, folds,
//! sets dirty and bumps generations, and never probes, derives or suspends.
//!
//! Every fold runs in three steps, so a failed emit changes nothing:
//! validate the operands; journal the prior bytes of every store field it
//! will write (only while an undo mark is open, D6); then write. A capacity
//! stall or a bad operand returns an [`EmitError`], and the journal records
//! the attempt pushed are dropped. Nothing panics and nothing allocates.
//!
//! Journal records are prior bytes of a record range ([`journal::region`]),
//! but a zone fold's segment edit is one 8-byte `ORDER` record (remove and
//! insert, each at (header, index)) that rollback inverts.

use super::bytes::{self, CELL_BYTES, SLOT_BYTES, seat_at, slot_at};
use super::facet::{self, FacetSet};
use super::verify;
use super::{Event, EventKind as K, Purpose, SEAT_NONE, SourceFlag, WRITES};
use super::{counter, designation, tally};
use crate::journal::FullMark;
use crate::journal::{
    Capacity, CapacityExceeded, FullLog, Journal, MarkBuffer, MarkError, MarkHandle, MarkOps,
    MarkState, Savepoint, UndoRec, UndoTarget, pool, region,
};
use crate::rng::{ChanceSource, MAX_SHUFFLE, Rng, Xoshiro256, is_permutation};
use crate::store::ObjRef;
use crate::store::d01_store_identity_zones::{CounterCell, Seat, Slot};
use crate::store::d04_control_stack::{Control, TurnPlan};
use crate::zone::{self, Cause, END, MoveError, Parts, Pos, ZoneHeader, status};

mod attach;
mod cast;
mod ce;
mod choice;
mod combat;
pub mod commander;
mod control;
mod counters;
mod faces;
pub use faces::{cast_as, class_level, face_change, is_solved, with_class_level, with_solved};
mod copies;
mod derived;
mod game;
mod marks;
mod moves;
mod objects;
mod phase;
mod random;
mod resolves;
mod save;
mod seats;
mod sets;
mod shields;
mod staged;
mod triggers;

pub use attach::{attached_to, chain_of};
pub use cast::{mana, stack_word};
pub use ce::{
    ADD_KEEP_TS as CE_ADD_KEEP_TS, CE_FREE_TARGET, LOCKED_FREE_TARGET, RECORD_WORDS, dur,
    flag as ce_flag, record_from_bytes, record_from_words, record_to_bytes, record_to_words,
    scope as ce_scope,
};
pub use combat::{
    at as combat_at, header_flag as combat_header_flag, role as combat_role,
    row_flag as combat_flag,
};
pub use control::{
    CONTROL_KINDS, DECISION_PENDING, NO_BODY, emit_control, frame, frame_bytes, frame_set,
    set_decision,
};
pub use derived::{
    ANY_READ, CE_RECORDS, DerivedRegions, FRESH_WORD, OWED_READS, OWED_VIEWS, SLOT_HIGH, STALES,
    VIEW_READS, VIEWS, stale_of,
};
pub use marks::{
    Guard, close_mark, commit_guard, guard, keep, mark_state, open_mark, rollback, undo_guard,
};
pub use moves::{CREATE_COPY, CREATE_TOKEN, CYCLED, SOURCELESS, enter_face};
pub use objects::DEALT_COMBAT;
pub use sets::{COLLECT_NONE, MAX_SETS, RESOLVE_KIND, tail as set_tail};
pub use shields::shield_flag;
pub use triggers::{
    LKI_WORDS as TRIG_LKI_WORDS, NO_LKI, RECORD_WORDS as TRIG_RECORD_WORDS, bytes_to_words,
    delayed_from_bytes, delayed_to_bytes, lki_from_bytes, lki_to_bytes, pend, pending_from_bytes,
    pending_to_bytes, pflag, put as trig_put,
};

// ---------------------------------------------------------------- errors

/// Why an emit, a batch or a rollback did nothing (the store is unchanged,
/// except after a [`MarkError::Target`] or [`MarkError::Corrupt`] rollback, a
/// verify-class failure).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EmitError {
    /// The `kind` byte names no kind.
    Undefined(u8),
    /// A defined kind whose fold does not exist yet (its store region is
    /// still a byte array, or it is reserved-for-deferred).
    Unsupported(K),
    /// An operand ObjRef that no longer resolves (CR 400.7); `act` drops these first.
    Stale(u32),
    /// An operand out of range for its kind (seat, counter id, bound, order).
    BadOperand(K),
    /// The zone fold refused the move.
    Move(MoveError),
    /// A capacity stall: counted, never a fork (D6).
    Capacity(CapacityExceeded),
    /// A `Chance` or `Shuffle` from `Rng` while the store's generator is all zero.
    Unseeded,
    /// A live random result that the store's generator does not reproduce.
    Divergence(K),
    /// A rollback or close that cannot run.
    Mark(MarkError),
}

impl From<CapacityExceeded> for EmitError {
    fn from(e: CapacityExceeded) -> Self {
        Self::Capacity(e)
    }
}
impl From<MoveError> for EmitError {
    fn from(e: MoveError) -> Self {
        Self::Move(e)
    }
}

// ---------------------------------------------------------------- regions

/// The store regions `emit` reads and writes, borrowed from one store
/// through its public fields (one body serves every seat count).
pub struct Regions<'a, B: ?Sized = MarkBuffer> {
    /// Seat count N.
    pub n: usize,
    /// The slots.
    pub slots: &'a mut [Slot],
    /// The free bitmap (set = free).
    pub free: &'a mut [u32],
    /// The order array.
    pub order: &'a mut [u16],
    /// The zone headers.
    pub zones: &'a mut [ZoneHeader],
    /// Zone number to header index.
    pub index: &'a [u8; 256],
    /// The header's seat fields (13).
    pub seat_fields: &'a mut [u8; 8],
    /// The header's generator state.
    pub rng: &'a mut [u8; 32],
    /// The header's next timestamp.
    pub next_ts: &'a mut u32,
    /// The header's next batch id.
    pub batch_next: &'a mut u16,
    /// The header's slot high-water mark (01 "Slot high-water mark").
    pub slot_high: &'a mut u16,
    /// The seat records.
    pub seats: &'a mut [Seat],
    /// The counter spill cells.
    pub counter_spill: &'a mut [CounterCell],
    /// Commander damage, flattened: victim `v`'s cell for seat `s`'s
    /// commander `c` (0 or 1) is at `v x 2N + 2s + c` (13, CR 903.10a).
    pub cmd_damage: &'a mut [u8],
    /// The counter spill free mask.
    pub counter_free: &'a mut [u32],
    /// The locked sets, flattened.
    pub locked: &'a mut [u32],
    /// The `ce` records (06).
    pub ce: &'a mut [crate::store::d06_layers::CeRecord],
    /// The `ce` record free mask (set = free).
    pub ce_free: &'a mut [u32],
    /// The locked-set free mask (set = free).
    pub locked_free: &'a mut [u32],
    /// The prevention shield rows (07, D1).
    pub shields: &'a mut [crate::store::d07_replacement::Shield],
    /// The shield row free mask (set = free).
    pub shields_free: &'a mut [u32],
    /// The pending area (08, D1).
    pub pending: &'a mut [crate::store::d08_triggers::Pending],
    /// The pending free mask (set = free).
    pub pending_free: &'a mut [u32],
    /// The delayed records (08, D1).
    pub delayed: &'a mut [crate::store::d08_triggers::Delayed],
    /// The delayed free mask (set = free).
    pub delayed_free: &'a mut [u32],
    /// The trigger records (08, D1).
    pub trig_records: &'a mut [crate::store::d08_triggers::TrigMark],
    /// The trigger record free mask (set = free).
    pub trig_free: &'a mut [u32],
    /// The LKI records (01, D17).
    pub lki: &'a mut [crate::store::d01_store_identity_zones::Lki],
    /// The LKI free mask (set = free).
    pub lki_free: &'a mut [u32],
    /// The targets pool: what stack objects target (05, `StackWord`).
    pub targets: &'a mut [ObjRef],
    /// The targets pool free mask (set = free).
    pub targets_free: &'a mut [u32],
    /// The choice pool: stack objects' mode words and divided shares (05).
    pub choices: &'a mut [u32],
    /// The choice pool free mask (set = free).
    pub choices_free: &'a mut [u32],
    /// This-turn tallies per seat.
    pub history: &'a mut [[u16; 64]],
    /// The control header and decision record.
    pub control: &'a mut Control,
    /// The turn plan (04).
    pub turn_plan: &'a mut TurnPlan,
    /// The frame byte stack (04, D7): `6 x S` bytes.
    pub frames: &'a mut [u8],
    /// The combat header (10): 16 bytes plus one seat mask per seat.
    pub combat: &'a mut [u8],
    /// The combatant rows (10): S/4.
    pub combatants: &'a mut [crate::store::d10_combat::Combatant],
    /// The block pairs (10): S/4.
    pub block_pairs: &'a mut [crate::store::d10_combat::BlockPair],
    /// The undo mark buffer.
    pub mb: &'a mut B,
}

impl<'a, B: MarkOps + 'static> Regions<'a, B> {
    /// The same regions with the mark buffer's type erased, so one reader
    /// serves every seat count's [`EmitStore::Marks`] (the eight-seat mark
    /// buffer is a different type, 01 "Bookkeeping worst cases").
    pub fn erased(self) -> Regions<'a, dyn core::any::Any> {
        let Regions {
            n,
            slots,
            free,
            order,
            zones,
            index,
            seat_fields,
            rng,
            next_ts,
            batch_next,
            slot_high,
            seats,
            counter_spill,
            cmd_damage,
            counter_free,
            locked,
            ce,
            ce_free,
            locked_free,
            shields,
            shields_free,
            pending,
            pending_free,
            delayed,
            delayed_free,
            trig_records,
            trig_free,
            lki,
            lki_free,
            targets,
            targets_free,
            choices,
            choices_free,
            history,
            control,
            turn_plan,
            frames,
            combat,
            combatants,
            block_pairs,
            mb,
        } = self;
        Regions {
            n,
            slots,
            free,
            order,
            zones,
            index,
            seat_fields,
            rng,
            next_ts,
            batch_next,
            slot_high,
            seats,
            counter_spill,
            cmd_damage,
            counter_free,
            locked,
            ce,
            ce_free,
            locked_free,
            shields,
            shields_free,
            pending,
            pending_free,
            delayed,
            delayed_free,
            trig_records,
            trig_free,
            lki,
            lki_free,
            targets,
            targets_free,
            choices,
            choices_free,
            history,
            control,
            turn_plan,
            frames,
            combat,
            combatants,
            block_pairs,
            mb,
        }
    }
}

/// A store `emit` folds into.
pub trait EmitStore {
    /// Its `derived`.
    type Derived: EmitDerived;
    /// Its undo mark buffer: each seat count sizes its own (01).
    type Marks: MarkOps;
    /// The regions `emit` works on.
    fn regions(&mut self) -> Regions<'_, Self::Marks>;
}

/// A `derived` `emit` sets dirty.
pub trait EmitDerived {
    /// The all-zero `derived` (a new game epoch, D11).
    const ZERO: Self;
    /// Its dirty bits and generations.
    fn regions(&mut self) -> DerivedRegions<'_>;
}

macro_rules! layout {
    ($m:ident) => {
        impl EmitStore for crate::store::$m::Store {
            type Derived = crate::store::$m::Derived;
            type Marks = crate::store::$m::Marks;
            #[inline]
            fn regions(&mut self) -> Regions<'_, Self::Marks> {
                Regions {
                    n: crate::store::$m::N,
                    slots: &mut self.slots,
                    free: &mut self.free,
                    order: &mut self.order,
                    zones: &mut self.zones,
                    index: &crate::store::$m::ZONE_HEADER_IDX,
                    seat_fields: &mut self.header.seat_fields,
                    rng: &mut self.header.rng,
                    next_ts: &mut self.header.next_ts,
                    batch_next: &mut self.header.batch_next,
                    slot_high: &mut self.header.slot_high,
                    seats: &mut self.seats,
                    counter_spill: &mut self.counter_spill,
                    cmd_damage: self.cmd_damage.as_flattened_mut(),
                    counter_free: &mut self.counter_free,
                    locked: self.locked.as_flattened_mut(),
                    ce: &mut self.ce,
                    ce_free: &mut self.ce_free,
                    locked_free: &mut self.locked_free,
                    shields: &mut self.shields,
                    shields_free: &mut self.shields_free,
                    pending: &mut self.pending,
                    pending_free: &mut self.pending_free,
                    delayed: &mut self.delayed,
                    delayed_free: &mut self.delayed_free,
                    trig_records: &mut self.trig_records,
                    trig_free: &mut self.trig_free,
                    lki: &mut self.lki,
                    lki_free: &mut self.lki_free,
                    targets: &mut self.targets,
                    targets_free: &mut self.targets_free,
                    choices: &mut self.choices,
                    choices_free: &mut self.choices_free,
                    history: &mut self.history,
                    control: &mut self.control,
                    turn_plan: &mut self.turn_plan,
                    frames: &mut self.frames,
                    combat: &mut self.combat,
                    combatants: &mut self.combatants,
                    block_pairs: &mut self.block_pairs,
                    mb: &mut self.mark_buffer,
                }
            }
        }
        impl EmitDerived for crate::store::$m::Derived {
            const ZERO: Self = crate::store::$m::Derived::ZERO;
            #[inline]
            fn regions(&mut self) -> DerivedRegions<'_> {
                DerivedRegions {
                    dirty: &mut self.dirty,
                    generations: &mut self.generations,
                    marks: &mut self.slot_marks,
                    s: crate::store::$m::S,
                }
            }
        }
    };
}
layout!(n4);
layout!(n8);

/// Header byte offsets the journal saves (01-header.toml).
pub(crate) mod header_at;

/// What a fold changed, for set-dirty.
#[derive(Clone, Copy, Default)]
struct Touched {
    slot: Option<u16>,
    seats: u16,
    library: Option<u8>,
    /// The set tail's sweep ran: `CONTROL` was written (02 "Set registers").
    swept: bool,
    /// Every battlefield slot this seat controls was written (`TurnBegin`'s
    /// summoning-sickness clear, CR 302.6).
    controlled: Option<u8>,
    /// Hosts an `Attach` or `Unattach` joined or left: their attached set
    /// changed, so their characteristics are re-walked (06, CR 613.7e).
    hosts: [Option<u16>; 2],
    /// `StepBegin` cleared an earlier combat's header (CR 507.1).
    combat: bool,
}

/// A validated zone move.
#[derive(Clone, Copy)]
struct MovePlan {
    slot: u16,
    from: u8,
    to: u8,
    hf: Option<usize>,
    pf: usize,
    ht: Option<usize>,
    pt: usize,
}

const ORDER_REMOVED: u8 = 1;
const ORDER_INSERTED: u8 = 2;

impl<'a, B: MarkOps> Regions<'a, B> {
    /// The zone fold's regions.
    pub fn parts(&mut self) -> Parts<'_> {
        Parts {
            n: self.n,
            slots: self.slots,
            free: self.free,
            order: self.order,
            zones: self.zones,
            index: self.index,
            next_ts: self.next_ts,
            slot_high: self.slot_high,
            seats: self.seats,
            counter_spill: self.counter_spill,
            counter_free: self.counter_free,
            locked: self.locked,
        }
    }

    fn header_image(&self) -> [u8; header_at::END] {
        let mut b = [0u8; header_at::END];
        b[0..8].copy_from_slice(self.seat_fields);
        b[8..40].copy_from_slice(self.rng);
        b[40..44].copy_from_slice(&self.next_ts.to_le_bytes());
        b[44..46].copy_from_slice(&self.batch_next.to_le_bytes());
        b[56..58].copy_from_slice(&self.slot_high.to_le_bytes());
        b
    }

    fn set_header_image(&mut self, b: &[u8; header_at::END]) {
        self.seat_fields.copy_from_slice(&b[0..8]);
        self.rng.copy_from_slice(&b[8..40]);
        *self.next_ts = u32::from_le_bytes([b[40], b[41], b[42], b[43]]);
        *self.batch_next = u16::from_le_bytes([b[44], b[45]]);
        *self.slot_high = u16::from_le_bytes([b[56], b[57]]);
    }

    // ------------------------------------------------ resolve

    fn live(&self, a: u32) -> Result<usize, EmitError> {
        crate::store::resolve(self.slots, ObjRef::from_u32(a))
            .map(|s| s as usize)
            .ok_or(EmitError::Stale(a))
    }

    fn seat(&self, ev: &Event, k: K) -> Result<usize, EmitError> {
        let s = ev.seat() as usize;
        if s < self.n && s < self.seats.len() {
            Ok(s)
        } else {
            Err(EmitError::BadOperand(k))
        }
    }

    fn fold(
        &mut self,
        kind: K,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        // The set tail's stale-slot sweep (02 "Set registers", CR 400.7):
        // saved before the fold, written after it succeeds.
        let swept = self.swept(kind, ev);
        if matches!(swept, sets::Swept::Nothing) {
            return self.fold_kind(kind, ev, payload);
        }
        self.sweep_save(swept, ev)?;
        let (o, mut t) = self.fold_kind(kind, ev, payload)?;
        t.swept = self.sweep_put(swept, ev);
        Ok((o, t))
    }

    fn fold_kind(
        &mut self,
        kind: K,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        match kind {
            K::ZoneMove => self.fold_zone_move(ev),
            K::Draw => self.fold_draw(ev),
            K::PushSpell => self.fold_push_spell(ev),
            K::Tap | K::Untap => self.fold_tap(ev, kind == K::Tap),
            K::MarkDamage => self.fold_damage(ev, true),
            K::ClearDamage => self.fold_damage(ev, false),
            K::DeathtouchSeen => self.fold_deathtouch_seen(ev),
            K::GainLife => self.fold_life(ev, true),
            K::LoseLife => self.fold_life(ev, false),
            K::AddCounters => self.fold_counters(ev, true),
            K::RemoveCounters => self.fold_counters(ev, false),
            K::Chance => self.fold_chance(ev),
            K::Shuffle => self.fold_shuffle(ev, payload),
            K::Designate | K::Undesignate => self.fold_designate(ev, kind == K::Designate),
            K::SeatLeaves => self.fold_seat_leaves(ev),
            K::TailOwed => self.fold_tail_owed(ev),
            K::DamageDealt => self.fold_damage_dealt(ev),
            K::GameSetup => self.fold_game_setup(ev),
            K::GameOver => self.fold_game_over(ev),
            K::Restart => self.fold_restart(ev),
            K::EmptyPool => self.fold_empty_pool(ev),
            K::AddMana => self.fold_add_mana(ev),
            K::SpendMana => self.fold_spend_mana(ev),
            K::StackWord => self.fold_stack_word(ev),
            K::CastCommitted => self.fold_cast_committed(ev),
            K::Tally => self.fold_tally(ev),
            K::PushAbility => self.fold_push_ability(ev),
            K::PopStack => self.fold_pop_stack(ev),
            K::FramePush => self.fold_frame_push(ev, payload),
            K::FramePop => self.fold_frame_pop(ev),
            K::FrameSet => self.fold_frame_set(ev),
            K::SetDecision => self.fold_set_decision(ev),
            K::ChoiceMade => self.fold_choice_made(ev),
            K::PriorityTo => self.fold_priority_to(ev),
            K::TurnBegin => self.fold_turn_begin(ev),
            K::StepBegin => self.fold_step(ev, true),
            K::StepEnd => self.fold_step(ev, false),
            K::AddTurn => self.fold_add_turn(ev),
            K::AddStep => self.fold_add_step(ev),
            K::SkipNext => self.fold_skip_next(ev),
            K::DropTurn => self.fold_drop_turn(ev),
            K::CeAdd => self.fold_ce_add(ev, payload),
            K::CeEnd => self.fold_ce_end(ev),
            K::ShieldUse => self.fold_shield_use(ev),
            K::ShieldEnd => self.fold_shield_end(ev),
            K::SbaChecked => self.fold_sba_checked(ev),
            K::TriggerPend => self.fold_trigger_pend(ev, payload),
            K::TriggerPut => self.fold_trigger_put(ev),
            K::DelayedAdd => self.fold_delayed_add(ev, payload),
            K::DelayedEnd => self.fold_delayed_end(ev),
            K::DeclareAttacker => self.fold_declare_attacker(ev),
            K::DeclareBlocker => self.fold_declare_blocker(ev),
            K::RemoveFromCombat => self.fold_remove_from_combat(ev),
            K::CombatSnap => self.fold_combat_snap(ev),
            K::Attach => self.fold_attach(ev),
            K::Unattach => self.fold_unattach(ev),
            K::ControlChange => self.fold_control_change(ev),
            K::PhaseOut | K::PhaseIn => self.fold_phase(kind, ev),
            K::TurnFaceUp => self.fold_turn_face_up(ev),
            K::TurnFaceDown => self.fold_turn_face_down(ev),
            K::SetFace => self.fold_set_face(ev),
            K::CopyStack => self.fold_copy_stack(ev),
            // 03 `EmptyBatch` (#486): the row names an id already taken.
            K::EmptyBatch => Ok((ObjRef::NONE, Touched::default())),
            other => Err(EmitError::Unsupported(other)),
        }
    }
}

/// The kinds `emit` folds today; every other defined kind is
/// [`EmitError::Unsupported`].
pub const FOLDED: u128 = K::ZoneMove.mask()
    | K::PhaseOut.mask()
    | K::PhaseIn.mask()
    | K::EmptyBatch.mask()
    | crate::event::kinds::K_FACE
    | K::CopyStack.mask()
    | K::Draw.mask()
    | K::PushSpell.mask()
    | K::Tap.mask()
    | K::Untap.mask()
    | K::MarkDamage.mask()
    | K::ClearDamage.mask()
    | K::DeathtouchSeen.mask()
    | K::DamageDealt.mask()
    | K::GainLife.mask()
    | K::LoseLife.mask()
    | K::AddCounters.mask()
    | K::RemoveCounters.mask()
    | K::Chance.mask()
    | K::Shuffle.mask()
    | K::Designate.mask()
    | K::Undesignate.mask()
    | K::SeatLeaves.mask()
    | K::TailOwed.mask()
    | K::GameSetup.mask()
    | K::GameOver.mask()
    | K::Restart.mask()
    | K::EmptyPool.mask()
    | K::AddMana.mask()
    | K::SpendMana.mask()
    | K::StackWord.mask()
    | K::CastCommitted.mask()
    | K::Tally.mask()
    | K::PushAbility.mask()
    | K::PopStack.mask()
    | K::FramePush.mask()
    | K::FramePop.mask()
    | K::FrameSet.mask()
    | K::SetDecision.mask()
    | K::ChoiceMade.mask()
    | K::PriorityTo.mask()
    | K::TurnBegin.mask()
    | K::StepBegin.mask()
    | K::StepEnd.mask()
    | K::AddTurn.mask()
    | K::AddStep.mask()
    | K::SkipNext.mask()
    | K::DropTurn.mask()
    | K::CeAdd.mask()
    | K::CeEnd.mask()
    | K::ShieldUse.mask()
    | K::ShieldEnd.mask()
    | K::SbaChecked.mask()
    | K::TriggerPend.mask()
    | K::TriggerPut.mask()
    | K::DelayedAdd.mask()
    | K::DelayedEnd.mask()
    | K::DeclareAttacker.mask()
    | K::DeclareBlocker.mask()
    | K::RemoveFromCombat.mask()
    | K::CombatSnap.mask()
    | K::Attach.mask()
    | K::Unattach.mask()
    | K::ControlChange.mask();

// ---------------------------------------------------------------- emit

/// The kinds whose fold writes a `ce` record or locked set (06).
const RECORD_WRITERS: u128 = K::CeAdd.mask() | K::CeEnd.mask();

/// The beginning of combat step's id, for [`Event::may_write`].
pub(crate) const fn combat_begin_step() -> u32 {
    combat::BEGIN_COMBAT
}

/// Emits one event (03 "Algorithms", D4): journals the prior bytes of the
/// fields it writes while a mark is open, folds it into the store, bumps the
/// generation of every facet in `WRITES[kind]` and sets them dirty on the
/// slots and seats it wrote, then, under `Full`, appends the row to `log`.
/// `payload` is the transition's staged payload in `Scratch` (a `Shuffle`'s
/// order at offset `c`). Returns the new ObjRef of a zone move, else
/// `ObjRef::NONE`. On an error nothing changed.
pub fn emit<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    ev: &Event,
    payload: &[u16],
) -> Result<ObjRef, EmitError> {
    let kind = ev.event_kind().ok_or(EmitError::Undefined(ev.kind))?;
    let w = WRITES[kind as usize];
    let mut r = g.regions();
    let head = r.mb.head();
    // A host that ceases to exist unlinks its attachments (attach.rs), so
    // the chain is walked here, before the fold clears it: each member's
    // `ATTACH` goes dirty and `sba_cand` re-tests it (CR 704.5m to 704.5p,
    // W5-1). One compare per row; the walk is the host's attachments.
    if kind == K::ZoneMove && zone::unpack_dest(ev.c()).0 == zone::NONE {
        let host = ObjRef::from_u32(ev.a).slot as usize;
        let mut dr = d.regions();
        for x in attach::chain_of(r.slots, host) {
            dr.set_dirty_slot(x, facet::ATTACH);
        }
    }
    // Under a log that takes staged payloads only (staged.rs; a constant).
    let staging = J::RECORDS_EVENTS && log.staged().is_some();
    let rng = staging.then(|| staged::rng_before(&r, kind, ev));
    let (obj, t) = match r.fold(kind, ev, payload) {
        Ok(x) => x,
        Err(e) => {
            r.mb.truncate_to(head);
            return Err(e);
        }
    };
    let (w, stale) = derived::narrow(kind, w, t.swept, t.combat);
    let mut dr = d.regions();
    dr.bump_stale(w, stale);
    // The record folds are the only forward writers of the `ce` records and
    // locked sets, a zone move's locked-set clear aside (gx-view's `ce`
    // reads that from the slot's dirty bits).
    if RECORD_WRITERS & kind.mask() != 0 {
        dr.bump_ce_records();
    }
    if let Some(s) = t.slot {
        dr.set_dirty_slot(s as usize, w);
    }
    for h in t.hosts.into_iter().flatten() {
        dr.set_dirty_slot(h as usize, w);
    }
    let mut seats = t.seats;
    while seats != 0 {
        dr.set_dirty_seat(seats.trailing_zeros() as usize, w);
        seats &= seats - 1;
    }
    if let Some(c) = t.controlled {
        let bf = zone::battlefield(r.n);
        for &slot in zone::segment(r.order, r.zones, r.index, bf) {
            if r.slots
                .get(slot as usize)
                .is_some_and(|x| x.controller() == c)
            {
                dr.set_dirty_slot(slot as usize, w);
            }
        }
    }
    if let Some(s) = t.library {
        for &slot in zone::segment(r.order, r.zones, r.index, zone::library(s as usize)) {
            dr.set_dirty_slot(slot as usize, w);
        }
    }
    if J::RECORDS_EVENTS {
        if let Some(s) = log.staged() {
            staged::stage(s, &r, kind, ev, payload, rng.flatten());
        }
        log.append(ev);
    }
    Ok(obj)
}

/// Hands out the next event-batch id from the header's `batch_next` (03
/// "Event batches"; a u16 that wraps). Journalled while a mark is open, so a
/// rollback restores it.
pub fn next_batch<G: EmitStore + ?Sized>(g: &mut G) -> Result<u16, EmitError> {
    let mut r = g.regions();
    let id = *r.batch_next;
    r.save_header(header_at::BATCH_NEXT, 2, id)?;
    *r.batch_next = id.wrapping_add(1);
    Ok(id)
}

/// Emits a staged batch (D4 phase 3): takes one batch id, stamps it on every
/// row, then emits the rows in order. `out[i]` (when `out` is long enough)
/// gets row `i`'s result. All or nothing: the batch runs under a mark of its
/// own, so an error at row `i` rolls back the id and every row before it and
/// returns `(i, error)` (a capacity stall, or an operand `act` should have
/// dropped). The rows' journal records go to the mark buffer, as under an
/// outer mark.
pub fn emit_batch<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &mut [Event],
    payload: &[u16],
    out: &mut [ObjRef],
) -> Result<u16, (usize, EmitError)> {
    // A savepoint under an open mark, so the batch takes no mark level (03 "Savepoints").
    let m = guard::<J, L, G>(g, log).map_err(|e| (0, e.into()))?;
    let res = batch_rows::<J, L, G>(g, d, log, rows, payload, out);
    match res {
        Ok(id) => commit_guard(g, m)
            .map(|()| id)
            .map_err(|e| (0, EmitError::Mark(e))),
        Err((i, e)) => {
            undo_guard::<J, L, G>(g, d, log, m).map_err(|r| (i, r))?;
            Err((i, e))
        }
    }
}

fn batch_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &mut [Event],
    payload: &[u16],
    out: &mut [ObjRef],
) -> Result<u16, (usize, EmitError)> {
    let id = next_batch(g).map_err(|e| (0, e))?;
    for (i, row) in rows.iter_mut().enumerate() {
        row.batch = id;
        let r = emit::<J, L, G>(g, d, log, row, payload).map_err(|e| (i, e))?;
        if let Some(o) = out.get_mut(i) {
            *o = r;
        }
    }
    Ok(id)
}
