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

mod combat;
mod control;
mod counts;
mod mutant;
mod observe;
mod ops;
mod program;
mod tape;
mod verbs;

pub use counts::Counts;
pub use mutant::Mutation;
pub use program::ScenarioProgram;
pub use tape::ScenarioTape;

use super::{Engine, Observed, Refusal};
use crate::dsl::{self, Action, Arg, Expect, Flag, Lined, Scenario, Setup, TapeEntry, Verb, Zone};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work, zone_code};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{self as gop, Instr, Opcode};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{
    DerivedRegions, EmitDerived, EmitStore, Event, EventKind, Regions, counter, emit, verify,
};
use gx_state::journal::Full;
use gx_state::store::d01_store_identity_zones::Slot as StoreSlot;
use gx_state::store::{self, ObjRef, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::PullCx;
use std::collections::BTreeMap;
use tape::Rec;

/// A store layout the engine can build: the empty store of its module. Its
/// views are pulled by `act` (`gx_view::derive`, 07).
pub trait Layout: EmitStore<Derived: gx_view::derive::Buffer> + gx_view::derive::Source {
    /// Slots per store (S).
    const SLOTS: usize;
    /// A boxed empty store.
    fn fresh() -> Box<Self>;
    /// A boxed zero `derived`.
    fn fresh_derived() -> Box<Self::Derived>;
    /// The `Scratch` the derive walk works in (D2).
    type Walk: gx_view::derive::Work + gx_core::control::CoreScratch;
    /// A boxed zero walk `Scratch`.
    fn fresh_walk() -> Box<Self::Walk>;
}

macro_rules! layout {
    ($m:ident) => {
        impl Layout for $m::Store {
            const SLOTS: usize = $m::S;
            fn fresh() -> Box<Self> {
                Box::new($m::Store::EMPTY)
            }
            fn fresh_derived() -> Box<$m::Derived> {
                Box::new($m::Derived::ZERO)
            }
            type Walk = gx_state::scratch::$m::Scratch;
            fn fresh_walk() -> Box<Self::Walk> {
                Box::new(gx_state::scratch::$m::Scratch::ZERO)
            }
        }
    };
}
layout!(n4);
layout!(n8);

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
    /// The last card id given out: one id per setup card (a stub keeps its own).
    cards: u16,
    counters: BTreeMap<String, u8>,
    staged: Box<[Event]>,
    payload: Box<[u16]>,
    mutation: Mutation,
    /// A `start game` scenario: until turn 1 begins, `control::game` deals
    /// and mulligans, and a shuffle may be any seat's (F23).
    dealing: bool,
    /// The scenario's card table.
    prog: ScenarioProgram,
    /// The stub ability each table row names, if any.
    abilities: Vec<Option<String>>,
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
        Zone::Command => zone_code::COMMAND,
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
            _ => return None,
        })
    }

    pub(super) fn emit(&mut self, ev: Event) -> Result<ObjRef, Refusal> {
        let armed = gx_alloc::check::arm();
        let r = emit::<Full, Counts, G>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]);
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
        self.touched(Some(si), None, verify::slot_facets(&before, &after));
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
        let ability = row
            .and_then(|r| self.abilities.get(r).cloned().flatten())
            .unwrap_or_else(|| name.to_string());
        let card = match self.stub_id(&ability) {
            Some(id) => id,
            None => self.next_card()?,
        };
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

    fn new(sc: &Scenario, mutation: Mutation, prog: ScenarioProgram) -> Self {
        // Object counter kinds the checks read (gx-view sba_cand::counter);
        // `CountersKept` files -1/-1 under a kind they do not read.
        use gx_view::sba_cand::counter as obj;
        let minus = if mutation == Mutation::CountersKept {
            9
        } else {
            obj::MINUS_ONE
        };
        let plus = if mutation == Mutation::PlusCountersUnread {
            10
        } else {
            obj::PLUS_ONE
        };
        let counters = [
            ("poison", counter::POISON),
            ("rad", counter::RAD),
            ("energy", counter::ENERGY),
            ("+1/+1", plus),
            ("-1/-1", minus),
            ("loyalty", obj::LOYALTY),
        ];
        Game {
            g: G::fresh(),
            d: G::fresh_derived(),
            walk: G::fresh_walk(),
            log: Counts::default(),
            tape: ScenarioTape::default(),
            seats: sc.seats,
            handles: BTreeMap::new(),
            cards: 0,
            counters: counters
                .iter()
                .map(|(k, v)| (k.to_string(), *v))
                .chain(program::keyword_counters(mutation))
                .collect(),
            staged: vec![Event::ZERO; G::SLOTS / 2].into_boxed_slice(),
            payload: vec![0u16; 1024].into_boxed_slice(),
            mutation,
            dealing: false,
            prog,
            abilities: sc.defs.iter().map(|d| d.item.ability.clone()).collect(),
        }
    }

    /// Builds the game; a refusal carries the line of the setup statement
    /// that caused it, 0 for the header (16 "The run loop"; REVIEW-228 F5).
    fn setup(sc: &Scenario, mutation: Mutation) -> Result<Self, Lined<Refusal>> {
        let defs: Vec<&dsl::Def> = sc.defs.iter().map(|d| &d.item).collect();
        let prog = ScenarioProgram::new(&defs, mutation).map_err(|(i, e)| {
            let line = sc.defs.get(i).map_or(0, |d| d.line);
            at(line)(refused(e))
        })?;
        let mut gm = Self::new(sc, mutation, prog);
        gm.tape.skip_shuffles = mutation == Mutation::ShuffleSkipped;
        for st in &sc.setup {
            if let Setup::Tape(t) = &st.item {
                gm.tape
                    .push(Rec::of(&gm.mutate_tape(t), sc.seats).map_err(at(st.line))?);
            }
        }
        if !(1..=gm.n()).contains(&(sc.seats as usize)) {
            let n = gm.n();
            return Err(at(0)(refused(format!(
                "seats {} on a {n}-seat store",
                sc.seats
            ))));
        }
        // CR 103.4, 119.1: starting life is the format row's (F23).
        let row = format_row(&sc.format).ok_or_else(|| {
            at(0)(refused(format!(
                "format {:?} is not a format row",
                sc.format
            )))
        })?;
        let life = gx_prog::format::format(row).map_or(20, |f| i32::from(f.life(sc.seats)));
        // A written position has no `GameSetup`: its header takes the seat
        // count and format row directly (13-seat-header bytes 0 and 6).
        gm.g.regions().seat_fields[0] = sc.seats;
        if let Some(b) = gm.g.regions().seat_fields.get_mut(6) {
            *b = row;
        }
        gm.touched(None, None, facet::TURN | facet::CONTROL);
        for s in 0..sc.seats as usize {
            gm.set_life(s, life);
        }
        if sc.start == dsl::Start::Game {
            gm.dealing = true;
            gm.start_game(sc, row)?;
        } else {
            gm.position(sc)?;
        }
        gm.log.clear(); // `events` counts from the first action (16)
        Ok(gm)
    }

    /// The `[setup]` statements of a game set up at a position.
    fn position(&mut self, sc: &Scenario) -> Result<(), Lined<Refusal>> {
        let mut priority = None;
        let mut commanders = [0u8; 8];
        for st in &sc.setup {
            let r = match &st.item {
                Setup::Life(s, n) => int32(*n, "life").map(|v| self.set_life(s.0 as usize, v)),
                Setup::Card {
                    owner,
                    zone: z,
                    name,
                    copies,
                    handle,
                    flags,
                } => self.cards(owner.0, *z, name, *copies, handle.as_deref(), flags),
                Setup::Commander {
                    owner,
                    name,
                    handle,
                } => {
                    let k = commanders.get_mut(owner.0 as usize).map_or(3, |k| {
                        *k += 1;
                        *k
                    });
                    self.commander(owner.0, name, handle.as_deref(), k)
                }
                Setup::Turn { seat, step, number } => {
                    self.turn(seat.0, step, *number);
                    Ok(())
                }
                Setup::Priority(s) => {
                    priority = Some(s.0);
                    Ok(())
                }
                Setup::Tape(_) => Ok(()),
                Setup::Mana(s, m) => self.add_mana(s.0, m),
            };
            r.map_err(at(st.line))?;
        }
        // `priority` holds whichever order the lines came in (16 imposes none).
        if let Some(p) = priority {
            self.g.regions().seat_fields[3] = p;
            self.touched(None, None, facet::TURN | facet::CONTROL);
        }
        Ok(())
    }

    /// A starting life total: a write, not a gain or loss (CR 103.4, 119.1),
    /// so it moves no this-turn tally.
    fn set_life(&mut self, seat: usize, life: i32) {
        if let Some(s) = self.g.regions().seats.get_mut(seat) {
            s.life = life;
            self.touched(None, Some(seat), facet::LIFE);
        }
    }

    fn cards(
        &mut self,
        owner: u8,
        z: Zone,
        name: &str,
        copies: u32,
        handle: Option<&str>,
        flags: &[Flag],
    ) -> Result<(), Refusal> {
        // CR 108.4a: only the battlefield and the stack have controllers.
        if !matches!(z, Zone::Battlefield | Zone::Stack)
            && flags.iter().any(|f| matches!(f, Flag::Controller(_)))
        {
            return Err(refused(format!(
                "controller in {z:?}: only a permanent or a stack object has one"
            )));
        }
        let to = self.zone_number(z, owner as usize);
        for i in 0..copies.max(1) {
            let b = self.create(owner, to, name)?;
            if i == 0
                && let Some(h) = handle
            {
                self.handles.insert(h.to_string(), b);
            }
            self.flags(b.obj, flags)?;
        }
        Ok(())
    }

    /// A commander into the command zone with marker `k`: 1 for a seat's first
    /// commander, 2 for its second (CR 903.3, 702.124; glossary `cmdr`).
    fn commander(
        &mut self,
        owner: u8,
        name: &str,
        handle: Option<&str>,
        k: u8,
    ) -> Result<(), Refusal> {
        if k > 2 {
            return Err(refused(format!(
                "p{} has more than two commanders",
                owner + 1
            )));
        }
        let to = self.zone_number(Zone::Command, owner as usize);
        let b = self.create(owner, to, name)?;
        self.write_slot(b.obj.slot as usize, |s| s.cmdr = (s.cmdr & !3) | k);
        if let Some(h) = handle {
            self.handles.insert(h.to_string(), b);
        }
        Ok(())
    }

    fn turn(&mut self, seat: u8, step: &str, number: u32) {
        let cursor = dsl::STEPS.iter().position(|s| *s == step).unwrap_or(0);
        let r = self.g.regions();
        r.turn_plan.turn_no = number.max(1);
        r.turn_plan.active = seat;
        r.turn_plan.cursor = cursor as u8;
        r.seat_fields[1] = seat;
        r.seat_fields[2] = seat;
        r.seat_fields[3] = seat;
        self.touched(None, None, facet::TURN | facet::CONTROL | facet::TURN_PLAN);
    }

    fn flags(&mut self, obj: ObjRef, flags: &[Flag]) -> Result<(), Refusal> {
        let si = obj.slot as usize;
        for f in flags {
            match f {
                Flag::Tapped => {
                    self.emit(Event::tap(0, obj.to_u32()))?;
                }
                Flag::Counter(kind, n) => {
                    let id = self.counter_id(kind)?;
                    if *n > 0xFFFF {
                        return Err(refused(format!("counter {kind} {n}: at most 65535")));
                    }
                    let ev = Event::new(EventKind::AddCounters, 0)
                        .with_a(obj.to_u32())
                        .with_c(u32::from(id) | *n << 8);
                    self.emit(ev)?;
                }
                // Setup writes: no event sets these yet.
                Flag::Sick if !self.sickness_kept() => {}
                Flag::Sick => self.write_slot(si, |s| s.status |= status::SICK),
                Flag::FaceDown if self.mutation == Mutation::FaceDownShown => {}
                Flag::FaceDown => self.write_slot(si, |s| s.status |= status::FACE_DOWN),
                Flag::Controller(c) => self.write_slot(si, |s| s.set_controller(c.0)),
                Flag::Damage(n) => {
                    let n = u16::try_from(*n).map_err(|_| refused("damage past u16"))?;
                    self.write_slot(si, |s| s.damage = n);
                }
                Flag::Deathtouched => self.write_slot(si, |s| s.status |= status::DEATHTOUCHED),
                Flag::Token => self.write_slot(si, |s| s.status |= status::TOKEN),
            }
        }
        Ok(())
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

    /// The slot that holds the handle's card now, wherever it went. A move
    /// keeps the slot (it bumps the incarnation, CR 400.7), so the setup
    /// slot still holding the card is it; after a shuffle permuted library
    /// slots (D20) the card is found by its id, and two cards sharing one
    /// (copies of a stub) are then ambiguous: no answer (REVIEW-228 F10).
    fn follow(&mut self, h: &str) -> Option<usize> {
        let b = self.bound(h)?;
        let r = self.g.regions();
        let held =
            |i: usize| !zone::bit(r.free, i) && r.slots.get(i).is_some_and(|s| s.card == b.card);
        let at = usize::from(b.obj.slot);
        if held(at) {
            return Some(at);
        }
        let mut all = (0..r.slots.len()).filter(|&i| held(i));
        match (all.next(), all.next()) {
            (Some(i), None) => Some(i),
            _ => None,
        }
    }

    /// An `op` action as a one-op routine through `exec`.
    fn op(&mut self, a: &Action) -> Result<u32, Refusal> {
        let Some(Arg::Word(name)) = a.args.first() else {
            return Err(refused("op needs a NAME"));
        };
        let code =
            Opcode::from_name(name).ok_or_else(|| refused(format!("{name} is not an op")))?;
        let objs = a.args.get(1..).unwrap_or(&[]);
        if objs.len() > 1 && objs.iter().all(|x| matches!(x, Arg::Handle(_))) {
            return self.batch_op(a, code, objs);
        }
        let (regs, ops) = self.operands(a, code)?;
        let op = Instr::new(code, ops[0], ops[1], ops[2])
            .encode()
            .map_err(|e| refused(format!("{name}: {e:?}")))?;
        if let Some(n) = self.mutate_op(code, &regs) {
            return Ok(n);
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
            Err(e) => Err(refused(format!("{name}: {e:?}"))),
        }
    }

    /// Runs a routine for `seat`, armed: an allocation refuses the action.
    fn exec(
        &mut self,
        seat: u8,
        regs: [u32; 8],
        ops: &[Op],
    ) -> Result<Result<(), ExecError>, Refusal> {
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
        Ok(r.map(|_| ()))
    }

    fn tape(&mut self, t: &TapeEntry) -> Result<(), Refusal> {
        let seats = self.seats;
        self.tape.push(Rec::of(t, seats)?);
        Ok(())
    }
}

/// gaussian as a scenario [`Engine`]: a four-seat layout for up to four seats,
/// the eight-seat layout above.
#[derive(Default)]
pub struct CoreEngine {
    game: Option<Either>,
    mutation: Mutation,
}

enum Either {
    N4(Game<n4::Store>),
    N8(Game<n8::Store>),
}

macro_rules! each {
    ($self:ident, $g:ident => $e:expr, $none:expr) => {
        match &mut $self.game {
            Some(Either::N4($g)) => $e,
            Some(Either::N8($g)) => $e,
            None => $none,
        }
    };
}

impl CoreEngine {
    /// An engine with no game yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// A deliberately wrong engine, for the mutation check ([`Mutation`]).
    pub fn mutant(mutation: Mutation) -> Self {
        Self {
            game: None,
            mutation,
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
            Some(Either::N4(g)) => Some(&g.log),
            Some(Either::N8(g)) => Some(&g.log),
            None => None,
        }
    }

    /// The seat count of the current scenario.
    pub fn seats(&self) -> u8 {
        match &self.game {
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
}

impl Engine for CoreEngine {
    fn setup(&mut self, sc: &Scenario) -> Result<(), Lined<Refusal>> {
        self.game = None;
        self.game = Some(if sc.seats as usize <= n4::N {
            Either::N4(Game::setup(sc, self.mutation)?)
        } else {
            Either::N8(Game::setup(sc, self.mutation)?)
        });
        Ok(())
    }
    fn tape(&mut self, entry: &TapeEntry) -> Result<(), Refusal> {
        each!(self, g => g.tape(entry), Err(refused("no game")))
    }
    fn apply(&mut self, action: &Action) -> Result<u32, Refusal> {
        if action.verb != Verb::Op {
            return each!(self, g => g.decide(action), Err(refused("no game")));
        }
        each!(self, g => g.op(action), Err(refused("no game")))
    }
    fn observe(&mut self, expect: &Expect) -> Observed {
        each!(self, g => g.observe(expect), Observed::Unknown)
    }
    fn open_decision(&mut self) -> Option<String> {
        // With no frame on the stack (a written position no decision verb
        // entered), nothing is open, and nothing is stepped.
        let depth = each!(self, g => g.g.regions().control.depth, 0);
        if depth == 0 {
            return None;
        }
        let d = each!(self, g => g.pending().ok().flatten(), None)?;
        (d.kind != gx_core::control::DecisionKind::Priority)
            .then(|| format!("p{} {}", d.answerer + 1, observe::kind_name(d.kind)))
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
