//! `gx-scenario::run::engine`: [`CoreEngine`], the [`Engine`] over gaussian's
//! store (`gx-state`) and op interpreter (`gx-core::exec`).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md) ("gaussian
//! implements `Engine`"; LLD, Algorithms: the run loop). The engine:
//!
//! - `setup` queues the `[setup]` tape results, then builds a store from the
//!   `[setup]` block: seats and life, cards by name into zones through `emit`
//!   (`ZoneMove` cause `Create`), `tapped` and `counter` through `emit`, and the
//!   facts no event sets yet (life totals, turn and priority, commander
//!   markers, sick, face-down, controller) written directly, with their facets
//!   set dirty and their generations bumped so `derived` sees them (D11);
//! - `tape` queues random results ([`ScenarioTape`]);
//! - `apply` runs an `op` action as a one-op routine through `exec`, with the
//!   checking allocator armed, under the `Full` journal whose log counts events;
//! - `observe` reads facts from the store (`observe.rs`).
//!
//! Each setup card gets its own card id, so a handle finds its card after any
//! move or shuffle; the scenario's `def` lines are the engine's `Program`
//! ([`program::ScenarioProgram`]), bound to card ids as cards are created.
//! An `op` naming several objects runs as one event batch. Verbs `control`
//! has no frame for, and ops `exec` does not run, are [`Refusal::NotImpl`].

pub mod acted;
mod ask;
#[cfg(debug_assertions)]
mod asked;
mod combat;
mod commander;
mod control;
mod counts;
mod deck;
mod ext;
mod flags;
mod flex;
mod follow;
#[cfg(debug_assertions)]
mod idle;
#[cfg(debug_assertions)]
mod leaves;
#[cfg(debug_assertions)]
mod lists;
mod may;
mod meld;
mod mode_copies;
mod mutant;
mod observe;
mod ops;
mod oracle;
mod payment;
mod pending;
mod places;
mod program;
#[cfg(debug_assertions)]
mod reload;
mod reserve;
#[cfg(test)]
mod seams;
mod seatview;
mod setup;
mod snapshot;
mod tape;
mod trigger_order;
pub mod twin;
mod verbs;
pub mod views;

pub use ask::ShieldGroup;
pub use combat::{CombatDivision, ExcessTarget, ForcedAssign};
pub use counts::Counts;
pub use flex::rank_flex_options;
pub use mutant::Mutation;
pub(crate) use oracle::{NOT_IN_RELEASE, OUTSIDE_POOL};
pub use oracle::{Printed, Prog, Special, id_of_name, without};
pub use payment::PaymentPending;
pub use pending::{ActionProbe, Aim, EntryAsk, Offer, Options, PendingChoice, ckind, forced};
pub use program::ScenarioProgram;
pub use snapshot::{GameRead, ObjectRead, SeatRead};
pub use tape::ScenarioTape;
pub use verbs::{CastInfo, CastPending};

use super::{Engine, Observed, Refusal};
use crate::dsl::{self, Action, Arg, Expect, Flag, Lined, Scenario, Setup, TapeEntry, Verb, Zone};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work, zone_code};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{self as gop, Instr, Opcode};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::verify::{CeCounts, Damaged};
use gx_state::event::{
    DerivedRegions, EmitDerived, EmitStore, Event, EventKind, Regions, counter, emit, verify,
};
use gx_state::journal::Full;
use gx_state::store::d01_store_identity_zones::Slot as StoreSlot;
use gx_state::store::{self, ObjRef, n2, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::PullCx;
use std::collections::{BTreeMap, BTreeSet};
use tape::Rec;

/// A store layout the engine can build: the empty store of its module. Its
/// views are pulled by `act` (`gx_view::derive`, 07).
pub trait Layout:
    Copy
    + EmitStore<Derived: gx_view::derive::Buffer>
    + gx_view::derive::Source
    + gx_blob::redact::SeatNumbers
{
    /// The blob layout for seat redaction (`gx-blob::redact`).
    const BLOB: gx_blob::redact::Layout;
    /// Bytes of the fixed store blob (`StoreCodec::BYTES`).
    const BLOB_BYTES: usize;
    /// A boxed empty store.
    fn fresh() -> Box<Self>;
    /// A boxed zero `derived`.
    fn fresh_derived() -> Box<Self::Derived>;
    /// Copies a whole `derived`.
    fn copy_derived(from: &Self::Derived, to: &mut Self::Derived);
    /// The `Scratch` the derive walk works in (D2).
    type Walk: gx_view::derive::Work + gx_core::control::CoreScratch;
    /// A boxed zero walk `Scratch`.
    fn fresh_walk() -> Box<Self::Walk>;
    /// Clears any open undo marks (for comparing `redact` and `seat_view`,
    /// since `seat_view` redacts slots and links only).
    fn clear_marks(&mut self);
    /// The canonical blob into `out`, with no frame on the stack (`reimport`).
    fn canon_bytes(&self, out: &mut [u8]) -> Result<usize, String>;
    /// [`canon_bytes`](Self::canon_bytes), imported back, control kept.
    fn reimport(&mut self, out: &mut [u8]) -> Result<usize, String>;
    /// Adds `by` to every raw timestamp (`reimport`).
    fn restamp(&mut self, by: u32);
    /// `gx_blob::canon`'s `exchange_hidden`: `src` with other numbers for the cards hidden from a
    /// seat (`twin`).
    fn exchange_hidden(src: &Self, how: (u8, bool), out: &mut Self) -> bool;
}

macro_rules! layout {
    ($m:ident, $blob:path) => {
        impl Layout for $m::Store {
            const BLOB: gx_blob::redact::Layout = $blob;
            const BLOB_BYTES: usize = <$m::Store as gx_blob::StoreCodec>::BYTES;
            fn fresh() -> Box<Self> {
                Box::new($m::Store::EMPTY)
            }
            fn fresh_derived() -> Box<$m::Derived> {
                Box::new($m::Derived::ZERO)
            }
            fn copy_derived(from: &$m::Derived, to: &mut $m::Derived) {
                *to = *from;
            }
            type Walk = gx_state::scratch::$m::Scratch;
            fn fresh_walk() -> Box<Self::Walk> {
                Box::new(gx_state::scratch::$m::Scratch::ZERO)
            }
            fn clear_marks(&mut self) {
                gx_blob::codec::empty_marks(&mut self.mark_buffer);
            }
            fn canon_bytes(&self, out: &mut [u8]) -> Result<usize, String> {
                let mut w = Box::new(gx_blob::canon::$m::Work::ZERO);
                let mut o = Box::new($m::Store::EMPTY);
                let mut bare = Box::new(*self);
                bare.control.depth = 0;
                gx_blob::canon::$m::canon(&bare, &mut w, &mut o)
                    .map_err(|e| format!("canon: {e:?}"))?
                    .encode(out)
                    .map_err(|e| format!("encode: {e:?}"))
            }
            fn reimport(&mut self, out: &mut [u8]) -> Result<usize, String> {
                let n = self.canon_bytes(out)?;
                let (control, frames) = (self.control, self.frames);
                gx_blob::StoreCodec::decode(self, &out[..n])
                    .map_err(|e| format!("import: {e:?}"))?;
                (self.control, self.frames) = (control, frames);
                Ok(n)
            }
            fn restamp(&mut self, by: u32) {
                reimport::shift!(self, by);
            }
            fn exchange_hidden(src: &Self, how: (u8, bool), out: &mut Self) -> bool {
                let mut w = Box::new(gx_blob::canon::$m::Work::ZERO);
                gx_blob::canon::$m::exchange_hidden(src, how, &mut w, out)
            }
        }
    };
}
layout!(n2, gx_blob::redact::N2);
layout!(n4, gx_blob::redact::N4);
layout!(n8, gx_blob::redact::N8);

/// What a handle names: the setup ObjRef (it goes stale on a move, CR 400.7)
/// and the card's own id (it follows the card through moves and shuffles).
#[derive(Clone, Copy, Debug)]
struct Bound {
    obj: ObjRef,
    card: u16,
}

/// One scenario's game over a store layout `G`.
pub struct Game<G: Layout> {
    g: Box<G>,
    d: Box<G::Derived>,
    walk: Box<G::Walk>,
    log: Counts,
    tape: ScenarioTape,
    seats: u8,
    handles: BTreeMap<String, Bound>,
    /// Handles a `commander` line bound: they follow their card through
    /// zones, as the commander designation does (CR 903.3).
    cmdr_handles: Vec<String>,
    /// Handles pinned to one exact `ObjRef` (created tokens and stack
    /// abilities): once their object ceases to exist, they never follow
    /// another slot with the same card id (CR 111.7, 400.7).
    pinned_handles: BTreeSet<String>,
    /// Handles an `await-ability` line bound, and the handle of the ability's source.
    awaited_abilities: BTreeMap<String, String>,
    /// Handles that name a melded permanent ([`meld`]).
    melds: BTreeMap<String, meld::Meld>,
    /// The last card id given out: one id per setup card (a stub keeps its own).
    cards: u16,
    counters: BTreeMap<String, u8>,
    staged: Box<[Event]>,
    payload: Box<[u16]>,
    mutation: Mutation,
    /// Snapshot and hook plan for `mutation`, computed once at game creation.
    hooks: mutant::HookPlan,
    /// A `start game` scenario: until turn 1 begins, `control::game` deals
    /// and mulligans, and a shuffle may be any seat's (F23).
    dealing: bool,
    /// The scenario's card table.
    prog: Prog,
    /// The stub ability each table row names, if any.
    abilities: Vec<Option<String>>,
    /// Each seat's deck-check verdict (`deck`, CR 903.5).
    decks: Vec<String>,
    /// An optional `op` waiting on its choice (`op ... may`, [`may`]).
    may: Option<may::MayOp>,
    /// Scratch buffers for the per-transition seat-view agreement check (`seatview`).
    copy: Box<G>,
    whole: Box<[u8]>,
    redacted: Box<[u8]>,
    /// The working buffers of a seat's copy (`twin`).
    room: Box<gx_blob::redact::Room<G>>,
    viewed: Box<[u8]>,
    /// Seats whose concession waits for another seat's open cast or
    /// activation (CR 104.3a, #433): asked again after every action.
    deferred: u8,
    /// Stashed scry bottom-order codes (`(seat, codes)` in bottom-to-top
    /// order) when top ordering runs before bottom ordering (CR 701.22a).
    pending_scry_bottom: Option<(u8, Vec<u32>)>,
    /// Written when `turn::enter` pushes the frames: the consecutive priority
    /// passes (`priority SEAT passed N`) and the real choices the turn
    /// already counted (`turn-choices N`).
    initial: (u8, u16),
    /// An `activate` answers its hybrid and Phyrexian symbols itself (the
    /// compliance adapter); scenarios answer them as lines, and a question for a player, an
    /// object or a target by a name, never by a number.
    auto_flex: bool,
    /// The mana the case still needs after the action ([`flex`]).
    flex_later: [u32; 6],
}

/// A refusal: the scenario fails at that line.
fn refused(msg: impl Into<String>) -> Refusal {
    Refusal::Refused(msg.into())
}
fn not_impl(msg: impl Into<String>) -> Refusal {
    Refusal::NotImpl(msg.into())
}

/// The zone code of a scenario zone (gx-core::exec::zone_code).
fn code_of(z: Zone) -> u8 {
    match z {
        Zone::Library => zone_code::LIBRARY,
        Zone::Hand => zone_code::HAND,
        Zone::Battlefield => zone_code::BATTLEFIELD,
        Zone::Graveyard => zone_code::GRAVEYARD,
        Zone::Stack => zone_code::STACK,
        Zone::Exile => zone_code::EXILE,
        Zone::Command | Zone::AttractionDeck => zone_code::COMMAND,
        Zone::Junkyard => zone_code::JUNKYARD,
    }
}

/// A `ZoneMove` cause word for an op's cause slot (CR 400.6, 701).
fn parse_cause(w: &str) -> Option<Cause> {
    Some(match w {
        "effect" => Cause::Effect,
        "destroy" => Cause::Destroy,
        "sacrifice" => Cause::Sacrifice,
        "exile" => Cause::Exile,
        "discard" => Cause::Discard,
        "mill" => Cause::Mill,
        "counter" => Cause::Counter,
        "resolve" => Cause::Resolve,
        "play" => Cause::Play,
        "cost" => Cause::Cost,
        "sba" => Cause::Sba,
        "leave" => Cause::Leave,
        _ => return None,
    })
}

/// Puts a refusal at its statement's line.
fn at(line: u32) -> impl Fn(Refusal) -> Lined<Refusal> {
    move |item| Lined { line, item }
}

/// A scenario integer as an i32 operand: refused, never truncated (CR 107.1).
fn int32(v: i64, what: &str) -> Result<i32, Refusal> {
    i32::try_from(v).map_err(|_| refused(format!("{what} {v} is past i32")))
}

impl<G: Layout> Game<G> {
    fn n(&mut self) -> usize {
        self.g.regions().n
    }

    fn zone_number(&mut self, z: Zone, seat: usize) -> u8 {
        let n = self.n();
        match z {
            Zone::Library => zone::library(seat),
            Zone::Hand => zone::hand(seat),
            Zone::Graveyard => zone::graveyard(seat),
            Zone::Battlefield => zone::battlefield(n),
            Zone::Stack => zone::stack(n),
            Zone::Exile => zone::exile(n),
            Zone::Command => zone::command(n),
            Zone::AttractionDeck => zone::attraction_deck(seat),
            Zone::Junkyard => zone::junkyard(seat),
        }
    }

    fn zone_name(&mut self, z: u8) -> Option<Zone> {
        let n = self.n();
        Some(match zone::kind(z, n) {
            zone::ZoneKind::Library => Zone::Library,
            zone::ZoneKind::Hand => Zone::Hand,
            zone::ZoneKind::Graveyard => Zone::Graveyard,
            zone::ZoneKind::Battlefield => Zone::Battlefield,
            zone::ZoneKind::Stack => Zone::Stack,
            zone::ZoneKind::Exile => Zone::Exile,
            zone::ZoneKind::Command => Zone::Command,
            zone::ZoneKind::AttractionDeck => Zone::AttractionDeck,
            zone::ZoneKind::Junkyard => Zone::Junkyard,
            _ => return None,
        })
    }

    pub(super) fn emit(&mut self, ev: Event) -> Result<ObjRef, Refusal> {
        self.emit_with(ev, &[])
    }

    pub(super) fn emit_with(&mut self, ev: Event, payload: &[u16]) -> Result<ObjRef, Refusal> {
        let armed = gx_alloc::check::arm();
        let r = emit::<Full, Counts, G>(&mut self.g, &mut self.d, &mut self.log, &ev, payload);
        let allocs = armed.disarm();
        if allocs != 0 {
            return Err(refused(format!("emit allocated {allocs} times")));
        }
        r.map_err(|e| refused(format!("{e:?}")))
    }

    /// Marks facets `f` written outside `emit`: dirty on `slot` or `seat`
    /// when given, and one more generation each (03 "emit", D11).
    fn touched(&mut self, slot: Option<usize>, seat: Option<usize>, f: FacetSet) {
        let mut d: DerivedRegions<'_> = self.d.regions();
        if let Some(s) = slot {
            d.set_dirty_slot(s, f);
        }
        if let Some(s) = seat {
            d.set_dirty_seat(s, f);
        }
        d.bump(f);
    }

    /// Writes one slot outside `emit` and marks the facets that changed.
    fn write_slot(&mut self, si: usize, f: impl FnOnce(&mut StoreSlot)) {
        let Some(before) = self.g.regions().slots.get(si).copied() else {
            return;
        };
        let after = {
            let r = self.g.regions();
            f(&mut r.slots[si]);
            r.slots[si]
        };
        self.recount_damaged(&before, &after);
        self.touched(Some(si), None, verify::slot_facets(&before, &after));
    }

    /// Keeps the header's damaged count (D-P3) across a slot write outside
    /// `emit`, as the damage folds do.
    fn recount_damaged(&mut self, before: &StoreSlot, after: &StoreSlot) {
        let r = self.g.regions();
        match (
            verify::is_damaged(before, r.n),
            verify::is_damaged(after, r.n),
        ) {
            (false, true) => r.header.damaged = r.header.damaged.saturating_add(1),
            (true, false) => r.header.damaged = r.header.damaged.saturating_sub(1),
            _ => {}
        }
    }

    /// Moves one slot outside `emit` to `pos` in `to`, and marks the facets
    /// that changed.
    fn move_slot_dirty(&mut self, si: usize, from: u8, to: u8, pos: Pos) -> Result<(), Refusal> {
        let before = self.g.regions().slots.get(si).copied();
        let after = {
            let mut r = self.g.regions();
            r.parts()
                .move_slot(si as u16, from, to, pos)
                .map_err(|e| refused(format!("{e:?}")))?;
            r.slots[si]
        };
        if let Some(b) = before {
            self.recount_damaged(&b, &after);
        }
        let changed = before.map_or(0, |b| verify::slot_facets(&b, &after));
        self.touched(
            Some(si),
            None,
            changed | facet::ZONE | facet::INCARNATION | facet::ORDER | facet::CE,
        );
        Ok(())
    }

    /// A counter kind's id: seat counters have gx-state's fixed ids (POISON,
    /// RAD, ENERGY); every other kind takes the next id after them.
    fn counter_id(&mut self, kind: &str) -> Result<u8, Refusal> {
        if let Some(&id) = self.counters.get(kind) {
            return Ok(id);
        }
        let next = self.counters.values().copied().max().unwrap_or(0);
        let id = next
            .checked_add(1)
            .ok_or_else(|| refused("more than 255 counter kinds"))?;
        self.counters.insert(kind.to_string(), id);
        Ok(id)
    }

    /// A card into a zone: `ZoneMove` cause `Create` on the lowest free slot,
    /// with a card id of its own (a stub source keeps its stub id).
    fn create(&mut self, owner: u8, to: u8, name: &str) -> Result<Bound, Refusal> {
        let card = self.card_id(name)?;
        let slot = {
            let r = self.g.regions();
            (0..r.slots.len()).find(|&i| zone::bit(r.free, i))
        }
        .ok_or_else(|| refused("no free slot"))?;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let obj = self.emit(ev)?;
        Ok(Bound { obj, card })
    }

    /// The card id a card name gets, bound to its `def` row.
    fn card_id(&mut self, name: &str) -> Result<u16, Refusal> {
        // A stub replacement source keeps its reserved id, so `repl_index`
        // finds its abilities; two copies of one stub then share an id, so a
        // handle follows its card by slot first (`follow`). Every other card
        // gets its own id below the reserved range.
        let row = self.prog.def_of(name);
        let named = row.and_then(|r| self.abilities.get(r).cloned().flatten());
        // A name no stub table has would give a card without the ability. One
        // that a wrong engine hides is in the table, so `stub_id` decides it.
        if let Some(a) = &named
            && gx_view::repl_index::stub::by_name(a).is_none()
        {
            return Err(refused(format!("{name}: unknown stub {a:?}")));
        }
        let ability = named.unwrap_or_else(|| name.to_string());
        // A real card's id is its row's: every copy shares it, as in a deck.
        let fixed = row.and_then(|r| self.prog.fixed_card(r));
        let card = match fixed.or_else(|| self.stub_id(&ability)) {
            Some(id) => id,
            None => self.next_card()?,
        };
        self.prog.note_card(card);
        if let Some(r) = row {
            self.prog.bind(card, r).map_err(refused)?;
        }
        Ok(card)
    }

    /// A card id of its own, below the stub range.
    fn next_card(&mut self) -> Result<u16, Refusal> {
        let id = self
            .cards
            .checked_add(1)
            .filter(|&id| id < gx_view::repl_index::stub::FIRST)
            .ok_or_else(|| refused("too many cards"))?;
        self.cards = id;
        Ok(id)
    }

    fn bound(&self, h: &str) -> Option<Bound> {
        self.handles.get(h).copied()
    }

    fn handle(&self, h: &str) -> Result<ObjRef, Refusal> {
        self.bound(h)
            .map(|b| b.obj)
            .ok_or_else(|| refused(format!("@{h} unbound")))
    }

    /// The slot of the object a handle named, if that object is still live.
    fn live_slot(&mut self, h: &str) -> Option<usize> {
        let o = self.bound(h)?.obj;
        store::resolve(self.g.regions().slots, o).map(usize::from)
    }

    /// An `op` action as a one-op routine through `exec`.
    fn op(&mut self, a: &Action) -> Result<u32, Refusal> {
        let Some(Arg::Word(name)) = a.args.first() else {
            return Err(refused("op needs a NAME"));
        };
        let code =
            Opcode::from_name(name).ok_or_else(|| refused(format!("{name} is not an op")))?;
        let objs = a.args.get(1..).unwrap_or(&[]);
        // Several handles run a one-object op once per object; an op that takes
        // two objects (ATTACH_TO, EXCHANGE_CONTROL) takes them as its operands.
        let one_obj = code
            .info()
            .slots
            .iter()
            .filter(|s| matches!(s, gx_prog::op::Slot::Obj))
            .count()
            < 2;
        if objs.len() > 1 && one_obj && objs.iter().all(|x| matches!(x, Arg::Handle(_))) {
            return self.batch_op(a, code, objs);
        }
        let (regs, ops, may) = self.operands(a, code)?;
        let regs = self.cr_1b_regs(code, regs);
        let regs = self.ext_regs(code, regs);
        let op = Instr::new(code, ops[0], ops[1], ops[2])
            .encode()
            .map_err(|e| refused(format!("{name}: {e:?}")))?;
        if let Some(n) = self
            .mutate_op(code, &regs)
            .or_else(|| self.cr_1a_op(code))
            .or_else(|| self.ext_op(code, &regs))
        {
            return Ok(n);
        }
        if may {
            return self.may_op(a.seat.0, code, regs, op);
        }
        // A replacement choice suspends the batch; a multi-batch op would
        // lose its remaining batches until the engine restarts ops (W4-7).
        let multi = code == Opcode::DealDamage || (code == Opcode::Draw && regs[1] > 1);
        // CR 701.24a: the only op that shuffles here is SHUFFLE, of its seat's library.
        self.tape.asker = (code == Opcode::Shuffle && regs[0] < 8).then_some(regs[0] as u8);
        let before = self.before(Some(code), &regs);
        let r = self.exec(a.seat.0, regs, &[op, Op::ZERO]);
        self.tape.asker = None;
        self.after(before)?;
        match r? {
            Ok(()) => Ok(1),
            Err(ExecError::Unsupported(op)) => Err(not_impl(format!(
                "gx-core::exec does not run {} yet",
                op.name()
            ))),
            // A replacement choice (CR 616.1): the batch waits in the
            // `Replace` frame `act` pushed, and the decision it poses is the
            // next verb's (`choose`, through control). The one-op routine
            // ends with that batch, so nothing is left to restart.
            Err(ExecError::Suspended { .. }) if multi => Err(not_impl(format!(
                "{name} suspended mid-op: restarting a multi-batch op needs gx-core (W4-7)"
            ))),
            Err(ExecError::Suspended { .. }) => Ok(1),
            Err(ExecError::Choose {
                kind: gx_core::control::choose::kind::HAND,
                seat,
                min,
                max,
                reg,
                ..
            }) => {
                self.push_hand_choose(seat, min, max, reg)?;
                Ok(1)
            }
            Err(e) => {
                let why = self.tape.unmet().unwrap_or_else(|| format!("{e:?}"));
                Err(refused(format!("{name}: {why}")))
            }
        }
    }

    /// Runs a routine for `seat`, armed: an allocation refuses the action.
    fn exec(
        &mut self,
        seat: u8,
        regs: [u32; 8],
        ops: &[Op],
    ) -> Result<Result<(), ExecError>, Refusal> {
        self.exec_at(seat, regs, ops, 0).map(|(r, _)| r)
    }

    /// Runs a routine for `seat` from op `pc`, armed; with the registers
    /// it ended with (a run held at a choice goes on from them, `may`).
    fn exec_at(
        &mut self,
        seat: u8,
        regs: [u32; 8],
        ops: &[Op],
        pc: u16,
    ) -> Result<(Result<(), ExecError>, [u32; 8]), Refusal> {
        self.tape.unmet();
        let active = self.g.regions().turn_plan.active;
        let mut ctx = Context::seats(seat, active);
        ctx.slots[gop::Ctx::Source as usize] = 0;
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut self.staged,
                payload: &mut self.payload,
                derive: PullCx::new(&self.prog, &mut *self.walk),
            },
        );
        ex.regs.r = regs;
        ex.pc = pc;
        let r = ex.run::<Full, Counts, G, ScenarioTape>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut self.tape,
            &Routine { ops, consts: &[] },
            10_000,
        );
        let allocs = armed.disarm();
        if allocs != 0 {
            return Err(refused(format!("exec allocated {allocs} times")));
        }
        let regs = ex.regs.r;
        // A `LOSE_GAME` run here, outside a frame, leaves its departure owed
        // under the pending decision: it lands now, as `control::step` lands
        // it after a resolution (CR 800.4a; #423).
        if r.is_ok() {
            self.control(|g, d, log, env| {
                let mut cx =
                    gx_core::control::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                gx_core::control::game::settle(&mut cx)?;
                gx_core::control::priority::after_injected(&mut cx)
            })?;
        }
        Ok((r.map(|_| ()), regs))
    }

    fn tape(&mut self, t: &TapeEntry) -> Result<(), Refusal> {
        let seats = self.seats;
        self.tape.push(Rec::of(t, seats)?);
        Ok(())
    }
}

/// gaussian as a scenario [`Engine`]: the two-seat layout for two seats (D30),
/// the four-seat layout for three and four, the eight-seat layout above.
#[derive(Default)]
pub struct CoreEngine {
    game: Option<Either>,
    mutation: Mutation,
    rng_fallback: Option<u64>,
}

enum Either {
    N2(Game<n2::Store>),
    N4(Game<n4::Store>),
    N8(Game<n8::Store>),
}

macro_rules! each {
    ($self:ident, $g:ident => $e:expr, $none:expr) => {
        match &mut $self.game {
            Some(Either::N2($g)) => $e,
            Some(Either::N4($g)) => $e,
            Some(Either::N8($g)) => $e,
            None => $none,
        }
    };
}

mod core_engine;
#[cfg(test)]
mod older_saves_tests;
#[cfg(test)]
mod own_choice_tests;
#[cfg(test)]
mod packed_tests;
mod reimport;
#[cfg(test)]
mod saved_choice_tests;
#[cfg(test)]
mod saved_duration_tests;
#[cfg(test)]
mod saved_search_tests;
#[cfg(test)]
mod undo_tests;

impl CoreEngine {
    /// An engine with no game yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// An engine with an opt-in deterministic RNG fallback once its tape runs
    /// out, for harnesses without scripted tape records.
    pub fn with_rng_fallback(seed: u64) -> Self {
        Self {
            game: None,
            mutation: Mutation::None,
            rng_fallback: Some(seed),
        }
    }

    /// A deliberately wrong engine, for the mutation check ([`Mutation`]).
    pub fn mutant(mutation: Mutation) -> Self {
        Self {
            game: None,
            mutation,
            rng_fallback: None,
        }
    }

    /// Events of `kind` since the first action of the current scenario.
    pub fn events(&self, kind: EventKind) -> u32 {
        self.log().map_or(0, |l| l.of(kind as u8))
    }

    /// The last event of `kind` the current scenario's actions emitted.
    pub fn last(&self, kind: EventKind) -> Option<Event> {
        self.log()?.last(kind as u8)
    }

    fn log(&self) -> Option<&Counts> {
        match &self.game {
            Some(Either::N2(g)) => Some(&g.log),
            Some(Either::N4(g)) => Some(&g.log),
            Some(Either::N8(g)) => Some(&g.log),
            None => None,
        }
    }

    /// The seat count of the current scenario.
    pub fn seats(&self) -> u8 {
        match &self.game {
            Some(Either::N2(g)) => g.seats,
            Some(Either::N4(g)) => g.seats,
            Some(Either::N8(g)) => g.seats,
            None => 0,
        }
    }

    /// Reads the current game's store and `derived`; `None` before a setup.
    pub fn inspect<R>(
        &mut self,
        f: impl FnOnce(Regions<'_, dyn core::any::Any>, DerivedRegions<'_>) -> R,
    ) -> Option<R> {
        each!(self, g => Some(f(g.g.regions().erased(), g.d.regions())), None)
    }

    /// Test support: whether every change-driven view equals a rebuild from a
    /// zeroed `derived` at the current state (D4, D11); `Err` names the views a
    /// missing dirty mark left stale. `None` before a setup.
    pub fn views_off_rebuild(&mut self) -> Option<Result<(), String>> {
        gx_state::mutant::with(
            self.mutation.engine_point(),
            || each!(self, g => Some(views::off_rebuild(g)), None),
        )
    }

    /// The current game's card table; `None` before a setup.
    pub fn program(&self) -> Option<&ScenarioProgram> {
        match &self.game {
            Some(Either::N2(g)) => g.prog.scenario(),
            Some(Either::N4(g)) => g.prog.scenario(),
            Some(Either::N8(g)) => g.prog.scenario(),
            None => None,
        }
    }
}

/// The `gx-prog::format` row a scenario's `format NAME` names (16: default
/// `duel`). `duel` is a two-player constructed game, the Standard row: the
/// constructed rows differ only in card legality, which a scenario's invented
/// cards never meet (F23). Any other name is a row's name, in any case.
pub(super) fn format_row(name: &str) -> Option<u8> {
    let name = if name.eq_ignore_ascii_case("duel") {
        "Standard"
    } else {
        name
    };
    gx_prog::format::FORMATS
        .iter()
        .position(|f| f.name.eq_ignore_ascii_case(name))
        .and_then(|i| u8::try_from(i).ok())
}
