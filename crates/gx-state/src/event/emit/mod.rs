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
use crate::store::d01_store_identity_zones::{CounterCell, Header, Seat, Slot};
use crate::store::d04_control_stack::{Control, TurnPlan};
use crate::zone::{self, Cause, END, MoveError, Parts, Pos, ZoneHeader, status};

mod attach;
mod band;
mod cast;
mod ce;
mod choice;
mod combat;
pub mod commander;
mod control;
mod counters;
mod faces;
mod facts;
mod fold_hot;
mod history;
pub use faces::{
    cast_as, class_level, face_change, is_solved, revealed_at_end, with_class_level, with_solved,
};
pub mod copies;
mod derived;
mod game;
mod known;
pub mod library_order;
mod link;
pub use link::{
    CHOSEN_TYPE_LINK, DAMAGE_SUM_LINKS, FORETOLD_LINK, GONE_LINKS, LINK_APPEND, LINK_BY_VALUE,
    PAID_OBJECT_LINK, PLAY_PERMIT_LINK, SECRET_LINK, secret, tag as link_tag,
};
mod marks;
mod moves;
mod objects;
pub mod patch;
mod phase;
pub mod pile;
mod random;
mod regions;
pub use regions::RegionsRef;
/// The header byte with a bit for each seat that has left the game (CR 800.4a), for a reader of a copy.
pub const LEFT_AT: usize = header_at::LEFT;
pub(crate) mod replace_patches;
mod resolves;
mod save;
mod seats;
pub use seats::{leave_cause, protector_of, with_protector};
mod sets;
mod shields;
mod staged;
pub use staged::{STAGED_KINDS, staged_len};
pub mod sticker;
mod target_lki;
pub(super) use target_lki::image_patches;
mod triggers;
pub mod unpaid;
pub use attach::{
    PLAYER_HOST, attached_to, attachments, chain_of, control_flag, host_seat, player_attachments,
    player_host,
};
pub use cast::{mana, stack_word};
pub use ce::{
    ADD_KEEP_TS as CE_ADD_KEEP_TS, ADD_MADE as CE_ADD_MADE, CE_FREE_TARGET, LEAVES_OUT,
    LOCKED_FREE_TARGET, MADE_THIS_TURN as CE_MADE_THIS_TURN, RECORD_WORDS, dur, flag as ce_flag,
    leaving_out, left_out, record_from_bytes, record_from_words, record_layer, record_to_bytes,
    record_to_words, scope as ce_scope,
};
pub use combat::{
    COMBAT_ENDS, HAD_TO_ATTACK as DECLARE_HAD_TO, NO_TARGET as COMBAT_NO_TARGET, at as combat_at,
    header_flag as combat_header_flag, left_defending, left_rows, role as combat_role,
    row_flag as combat_flag,
};
pub use control::{
    CONTROL_KINDS, DECISION_PENDING, NO_BODY, REDACTED_RESOLVE, Row, emit_control, frame,
    frame_bytes, frame_set, set_decision, withhold_rows,
};
pub use counters::NOT_BY_EFFECT;
pub use derived::{
    ANY_READ, CE_RECORDS, CHARS_READS, DerivedRegions, FRESH_WORD, OWED_READS, OWED_VIEWS,
    SLOT_HIGH, STALES, VIEW_READS, VIEWS, stale_of,
};
pub use marks::{
    Guard, close_mark, close_mark_logged, commit_guard, guard, keep, mark_state, open_mark,
    open_mark_logged, rollback, undo_guard,
};
pub use moves::{
    CREATE_COPY, CREATE_EXTRA, CREATE_PATCH, CREATE_TOKEN, CYCLED, NO_COLLECT, NO_REGEN, OWN_COST,
    SOURCELESS, asked_for_own_cost, enter_face, seen,
};
pub use objects::{DEALT_COMBAT, DEALT_UNPREVENTABLE};
pub use patch::{LAYER_L1A, MAX_PATCHES, PATCH_WORDS, alloc_patch, copy_val, patch_to_words};
pub use replace_patches::{any as has_replace_patches, ids_from_bits, replace_frame_patches};
pub use sets::{
    ACTIVATE_KIND, CAST_KIND, CHOOSE_KIND, COLLECT_COUNTERED, COLLECT_DAMAGED, COLLECT_NO_EXTRA,
    COLLECT_NONE, COLLECT_REG, COLLECT_SPLIT_EXTRA, COLLECT_WHAT, GAME_KIND, LkiTail, MAX_SETS,
    PRIORITY_KIND, REPLACE_KIND, RESOLVE_KIND, RESOLVE_OBJ, STEP_KIND, TURN_KIND, choose_pick,
    tail as set_tail,
};
pub use shields::{
    SHIELD_WORDS, chosen_source, controller, dur, maker, shield_add, shield_dur, shield_flag,
    shield_from_words, shield_lki, shield_spent, shield_to_words,
};
pub use triggers::target::{LKI, LKI_FREE, LKI_REFS};
pub use triggers::{
    AbilityImage, FIGHTS, GROUP_GIVER_BIT, GROUP_LKI_BIT, GROUP_NAMED_BIT, GROUP_OTHER_BIT,
    GROUP_TAG, GROUP_TAG_MASK, HOST_ROW, KeptCells, LKI_WORDS as TRIG_LKI_WORDS, MAX_ATTACHED,
    MAX_BLOCKING, MAX_SPELL_WORDS, MAX_TAG_WORDS, MODE_TAG, NO_LKI,
    RECORD_WORDS as TRIG_RECORD_WORDS, SpellImage, TAG_BITS, ability_giver, ability_group,
    ability_group_is_named, ability_group_whole, ability_group_word_offset, ability_host_row,
    ability_other, ability_source_host, ability_tag_run, ability_tag_word, attacked_kept_unread,
    bytes_to_words, chain_head, combat_attacked, combat_blocked_by, decode_group, delayed_add,
    delayed_from_bytes, delayed_to_bytes, encode_group, group_lki_cause, image_renewed, lki_awaits,
    lki_from_bytes, lki_row_ability, lki_row_attached, lki_row_attacked, lki_row_attacked_retarget,
    lki_row_blocked_by, lki_row_blocking, lki_row_cells, lki_row_counter, lki_row_facts,
    lki_row_objects_retarget, lki_row_spell, lki_row_spell_retarget, lki_row_stickers,
    lki_to_bytes, lone_choice_at, lone_group_word, lowest_free, members_of, pend,
    pending_from_bytes, pending_lki, pending_to_bytes, pflag, phased_image, put as trig_put,
    source_lki_cause,
};

/// Action ids carried in `EventKind::Act`'s `cause` byte (03 catalogue).
pub mod act_kind;

pub use fold_hot::kind_of;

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
    /// A `PatchAdd` whose patch had no holder when its batch committed (11).
    PatchWithoutHolder,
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
    /// The store header: the seat fields (13), the generator state, the next
    /// timestamp and batch id, the slot high-water mark, the live `ce` counts
    /// and the damaged count, read and written through this one pointer.
    pub header: &'a mut Header,
    /// The seat records.
    pub seats: &'a mut [Seat],
    /// The seat facts records (01, D-ARCH1).
    pub seat_facts: &'a mut [crate::store::d01_store_identity_zones::SeatFacts],
    /// The facts words, one per slot (01, D-ARCH1).
    pub facts: &'a mut [u64],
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
    /// The locked-set free mask (set = free): 16 sets, two words at every
    /// seat count (`store::mask_words(16)`), so the whole mask is inline.
    pub locked_free: &'a mut [u32; crate::store::mask_words(16)],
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
    /// The LKI spill pool header (06, D17, D-ARCH1).
    pub lki_spill_pool: &'a mut crate::store::d06_layers::LkiSpillPool,
    /// The LKI spill entries: the store's copy of a departed object's facts
    /// word and its free list (06, D-ARCH1).
    pub lki_spill: &'a mut [crate::store::d06_layers::LkiSpill],
    /// The targets pool: what stack objects target (05, `StackWord`).
    pub targets: &'a mut [ObjRef],
    /// The targets pool free mask (set = free).
    pub targets_free: &'a mut [u32],
    /// The choice pool: stack objects' mode words and divided shares (05).
    pub choices: &'a mut [u32],
    /// The choice pool free mask (set = free).
    pub choices_free: &'a mut [u32],
    /// The linked-ability records (05, CR 607).
    pub links: &'a mut [crate::store::d05_cast_resolve::LinkedAbilityRecord],
    /// The linked-ability free mask (set = free).
    pub links_free: &'a mut [u32],
    /// The stickers on objects (15, CR 123.3).
    pub stickers: &'a mut [crate::store::d15_everything_in::Sticker],
    /// The sticker free mask (set = free).
    pub stickers_free: &'a mut [u32],
    /// The patch pool: copy exceptions (11, CR 707.9b).
    pub patches: &'a mut [crate::store::d11_copy_faces::Patch],
    /// The patch pool free mask (set = free).
    pub patches_free: &'a mut [u32],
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

/// A store `emit` folds into.
pub trait EmitStore {
    /// Its `derived`.
    type Derived: EmitDerived;
    /// Its undo mark buffer: each seat count sizes its own (01).
    type Marks: MarkOps;
    /// Its slot count S, a const of the layout (01), so every size derived
    /// from it (a `Replace` frame's set width) folds per layout.
    const SLOTS: usize;
    /// The regions `emit` works on.
    fn regions(&mut self) -> Regions<'_, Self::Marks>;
    /// Read-only view of the store regions (no mutation, no mark buffer).
    fn regions_ref(&self) -> RegionsRef<'_>;
    /// True when `ev` (`ZoneMove`) targets a slot carrying a pile.
    fn is_pile_leave(&mut self, ev: &Event) -> bool {
        let r = self.regions();
        pile::is_pile_leave(r.slots, r.n, ev)
    }
    /// Borrows `regions()` together with the pile pool (`piles`, `piles_free`).
    fn regions_piles(&mut self) -> (Regions<'_, Self::Marks>, pile::PilePool<'_>) {
        (self.regions(), (&mut [], &mut []))
    }
}

/// A `derived` `emit` sets dirty.
pub trait EmitDerived {
    /// The all-zero `derived` (a new game epoch, D11).
    const ZERO: Self;
    /// Its dirty bits and generations.
    fn regions(&mut self) -> DerivedRegions<'_>;
}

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
    /// `TriggerPend` allocated an event-group run in `targets` (`facet::STACK`).
    group: bool,
    /// A move or draw changed a seat's `SEAT_MARKS` bytes (the commander's
    /// pending-return bit, the drew-from-empty flag), or a designation set or
    /// cleared that bit alone (`Event::marks_only`).
    marks: bool,
    /// A zone move re-keyed effect records (CR 400.7a) or shield rows (CR 400.7b).
    rekeyed: bool,
    shields: bool,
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

impl MovePlan {
    #[inline]
    fn src_seg(self) -> Option<(usize, usize)> {
        self.hf.map(|h| (h, self.pf))
    }

    #[inline]
    fn dst_seg(self) -> Option<(usize, usize)> {
        self.ht.map(|h| (h, self.pt))
    }
}

const ORDER_REMOVED: u8 = 1;
const ORDER_INSERTED: u8 = 2;

impl<'a, B> Regions<'a, B> {
    /// The zone fold's regions.
    pub fn parts(&mut self) -> Parts<'_> {
        Parts {
            n: self.n,
            slots: self.slots,
            free: self.free,
            order: self.order,
            zones: self.zones,
            index: self.index,
            next_ts: &mut self.header.next_ts,
            slot_high: &mut self.header.slot_high,
            seats: self.seats,
            seat_facts: self.seat_facts,
            counter_spill: self.counter_spill,
            counter_free: self.counter_free,
            locked: self.locked,
            locked_free: self.locked_free,
        }
    }

    /// Executes a move already validated by [`Self::plan_move`], avoiding a
    /// duplicate `position()` lookup and zone-header check.
    #[inline]
    fn apply_plan(&mut self, plan: &MovePlan) -> Result<ObjRef, EmitError> {
        if self.stickered(usize::from(plan.slot)) {
            return self.apply_stickered(plan);
        }
        self.parts()
            .apply_move(
                plan.slot,
                plan.from,
                plan.to,
                plan.src_seg(),
                plan.dst_seg(),
            )
            .map_err(EmitError::from)
    }

    /// [`Self::apply_plan`] of an object with stickers: its rows go with it, or are freed (CR 123.5).
    #[cold]
    #[inline(never)]
    fn apply_stickered(&mut self, plan: &MovePlan) -> Result<ObjRef, EmitError> {
        let was = self.object(usize::from(plan.slot));
        let to = self.parts().apply_move(
            plan.slot,
            plan.from,
            plan.to,
            plan.src_seg(),
            plan.dst_seg(),
        )?;
        let keeps = sticker::is_public(plan.to, self.n);
        self.stickers_put(ObjRef::from_u32(was), keeps.then_some(to));
        Ok(to)
    }
}

impl<'a, B: MarkOps> Regions<'a, B> {
    // ------------------------------------------------ resolve

    #[inline]
    fn live(&self, a: u32) -> Result<usize, EmitError> {
        crate::store::resolve(self.slots, ObjRef::from_u32(a))
            .map(|s| s as usize)
            .ok_or(EmitError::Stale(a))
    }

    #[inline]
    fn seat(&self, ev: &Event, k: K) -> Result<usize, EmitError> {
        let s = ev.seat() as usize;
        (s < self.n && s < self.seats.len())
            .then_some(s)
            .ok_or(EmitError::BadOperand(k))
    }

    fn fold(
        &mut self,
        kind: K,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        // The set tail's stale-slot sweep (02 "Set registers", CR 400.7):
        // saved before the fold, written after it succeeds.
        let swept = self.swept(kind, ev, payload);
        if matches!(swept, sets::Swept::Nothing) {
            return self.fold_kind(kind, ev, payload);
        }
        self.sweep_save(swept, ev, payload)?;
        let (o, mut t) = self.fold_kind(kind, ev, payload)?;
        t.swept = self.sweep_put(swept, ev, payload);
        Ok((o, t))
    }

    fn fold_kind(
        &mut self,
        kind: K,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        match kind {
            K::ZoneMove => self.fold_zone_move::<false>(ev, None),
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
            K::LibraryOrder => self.fold_library_order(ev, payload),
            K::LibraryRandomBottom => self.fold_library_random_bottom(ev, payload),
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
            K::FramePush => self.fold_frame_push::<true>(ev, payload),
            K::FramePop => self.fold_frame_pop::<true>(ev),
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
            K::ShieldAdd => self.fold_shield_add(ev, payload),
            K::ShieldUse => self.fold_shield_use(ev),
            K::ShieldEnd => self.fold_shield_end(ev),
            K::SbaChecked => self.fold_sba_checked(ev),
            K::TriggerPend => self.fold_trigger_pend(ev, payload),
            K::TriggerPut => self.fold_trigger_waits(ev),
            K::PendingLki => self.fold_pending_lki(ev, payload),
            K::TargetLki => self.fold_target_lki(ev, payload),
            K::GroupLki | K::SetLki => self.fold_group_lki(ev, payload),
            K::SourceLki => self.fold_source_lki(ev, payload),
            K::DelayedAdd => self.fold_delayed_add(ev, payload),
            K::DelayedEnd => self.fold_delayed_end(ev),
            K::DeclareAttacker => self.fold_declare_attacker(ev),
            K::DeclareBlocker => self.fold_declare_blocker(ev),
            K::RemoveFromCombat => self.fold_remove_from_combat(ev),
            K::CombatSnap => self.fold_combat_snap(ev),
            K::ReselectAttack => self.fold_reselect_attack(ev),
            K::BandJoin => self.fold_band(ev),
            K::StopBlock => self.fold_stop_block(ev),
            K::Attach => self.fold_attach(ev),
            K::Unattach => self.fold_unattach(ev),
            K::ControlChange => self.fold_control_change(ev),
            K::PhaseOut | K::PhaseIn => self.fold_phase(kind, ev),
            K::TurnFaceUp => self.fold_turn_face_up(ev),
            K::TurnFaceDown => self.fold_turn_face_down(ev),
            K::SetFace => self.fold_set_face(ev),
            K::CopyStack => self.fold_copy_stack(ev),
            K::Reveal | K::LookAt | K::Conceal => self.fold_known(kind, ev),
            K::LinkSet | K::LinkClear => self.fold_link(kind, ev),
            K::StickerPut => self.fold_sticker_put(ev),
            K::PatchAdd | K::PatchRef => self.fold_patch(kind, ev, payload),
            // An id already taken (#486); a notification with no state of its own (CR 701.62b).
            K::EmptyBatch | K::Act => Ok((ObjRef::NONE, Touched::default())),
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
    | K::Act.mask()
    | crate::event::kinds::K_FACE
    | K::CopyStack.mask()
    | known::KINDS
    | K::LinkSet.mask()
    | K::LinkClear.mask()
    | K::StickerPut.mask()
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
    | library_order::FOLDS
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
    | K::ShieldAdd.mask()
    | K::ShieldUse.mask()
    | K::ShieldEnd.mask()
    | K::SbaChecked.mask()
    | K::TriggerPend.mask()
    | K::TriggerPut.mask()
    | K::PendingLki.mask()
    | K::TargetLki.mask()
    | K::GroupLki.mask()
    | K::SourceLki.mask()
    | K::DelayedAdd.mask()
    | K::DelayedEnd.mask()
    | K::DeclareAttacker.mask()
    | K::DeclareBlocker.mask()
    | K::RemoveFromCombat.mask()
    | K::CombatSnap.mask()
    | K::ReselectAttack.mask()
    | K::Attach.mask()
    | K::Unattach.mask()
    | K::ControlChange.mask();

// ---------------------------------------------------------------- emit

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
    let kind = kind_of(ev.kind).ok_or(EmitError::Undefined(ev.kind))?;
    moves::not_only_asked(ev);
    let w = WRITES.get(kind as usize).copied().unwrap_or_default();
    // Each read below takes its own `Regions`, so none is built whole on
    // the stack for a fold that reads a few fields (`fold_hot`).
    let head = g.regions().mb.head();
    // A host that ceases to exist unlinks its attachments (attach.rs), so
    // the chain is walked here, before the fold clears it: each member's
    // `ATTACH` goes dirty and `sba_cand` re-tests it (CR 704.5m to 704.5p).
    // One compare per row; the walk is the host's attachments.
    if kind == K::ZoneMove && zone::unpack_dest(ev.c()).0 == zone::NONE {
        let host = ObjRef::from_u32(ev.a).slot as usize;
        let r = g.regions();
        let mut dr = d.regions();
        for x in attach::chain_of(r.slots, host) {
            dr.set_dirty_slot(x, facet::ATTACH);
        }
    }
    // Under a log that takes staged payloads only, for a `Shuffle` (staged.rs;
    // the mode is a constant, the kind one compare).
    let staging = J::RECORDS_EVENTS && kind == K::Shuffle && log.staged().is_some();
    let rng = staging.then(|| staged::rng_before(&g.regions(), kind, ev));
    let (obj, t) = match fold_hot::fold(g, d, kind, ev, payload, w) {
        Ok(x) => x,
        Err(e) => {
            g.regions().mb.truncate_to(head);
            return Err(e);
        }
    };
    let (w, stale) = derived::narrow(kind, w, t.swept, t.combat, t.group, t.marks, t.shields);
    let mut dr = d.regions();
    dr.bump_stale(w, stale);
    // The record folds are the only forward writers of the `ce` records and
    // locked sets, a zone move's locked-set clear aside (gx-view's `ce`
    // reads that from the slot's dirty bits).
    if matches!(kind, K::CeAdd | K::CeEnd) || t.rekeyed {
        dr.bump_ce_records();
    }
    if let Some(s) = t.slot {
        dr.set_dirty_slot(s as usize, w);
    }
    // Hosts of a moved/attached/unattached object only changed their attach
    // chain, not their own zone/chars/timestamp/ce bytes (CR 613.7e, 704.5m):
    // match rollback (`marks.rs`) and the cease walk above with `ATTACH` only.
    for h in t.hosts.into_iter().flatten() {
        dr.set_dirty_slot(h as usize, facet::ATTACH);
    }
    let mut seats = t.seats;
    while seats != 0 {
        dr.set_dirty_seat(seats.trailing_zeros() as usize, w);
        seats &= seats - 1;
    }
    if let Some(c) = t.controlled {
        let r = g.regions();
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
        let r = g.regions();
        for &slot in zone::segment(r.order, r.zones, r.index, zone::library(s as usize)) {
            dr.set_dirty_slot(slot as usize, w);
        }
    }
    if J::RECORDS_EVENTS {
        // The constant kind mask first: most rows stage nothing (#476).
        if staged::stages(kind, ev)
            && let Some(s) = log.staged()
        {
            staged::stage(s, &g.regions(), kind, ev, payload, rng.flatten());
        }
        log.append(ev);
        let r = g.regions();
        log.folded(ev, r.slots, zone::left_seats(&r.header.seat_fields));
    }
    Ok(obj)
}

/// Hands out the next event-batch id from the header's `batch_next` (03
/// "Event batches"; a u16 that wraps). Journalled while a mark is open, so a
/// rollback restores it.
pub fn next_batch<G: EmitStore + ?Sized>(g: &mut G) -> Result<u16, EmitError> {
    let mut r = g.regions();
    let id = r.header.batch_next;
    r.save_header(header_at::BATCH_NEXT, 2, id)?;
    r.header.batch_next = id.wrapping_add(1);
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
        Ok(id) => commit_guard::<J, L, G>(g, log, m)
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
    let mut has_patch = false;
    for (i, row) in rows.iter_mut().enumerate() {
        row.batch = id;
        has_patch |= row.kind == K::PatchAdd as u8;
        let r = emit::<J, L, G>(g, d, log, row, payload).map_err(|e| (i, e))?;
        if let Some(o) = out.get_mut(i) {
            *o = r;
        }
    }
    if has_patch {
        patch::check_batch_patches(g, rows)?;
    }
    Ok(id)
}
