//! `gx-scenario::run::engine`: [`CoreEngine`], the [`Engine`] over gaussian's
//! store (`gx-state`) and op interpreter (`gx-core::exec`).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md) ("gaussian
//! implements `Engine`"; LLD, Algorithms: the run loop). The engine:
//!
//! - `setup` builds a store from the `[setup]` block: seats and life, cards by
//!   name into zones through `emit` (`ZoneMove` cause `Create`), and the turn
//!   and priority fields written directly (no `Game` frame runs yet);
//! - `tape` queues random results, read by a `ChanceSource` with `Tape`'s flag;
//! - `apply` runs an `op` action as a one-op routine through `exec`, with the
//!   checking allocator armed, under the `Full` journal whose log counts events;
//! - `observe` reads life, zones, counts, status, counters, damage and event
//!   counts from the store. Facts that need views or frames (power, decisions)
//!   are unknown.
//!
//! Verbs other than `op`, and ops `exec` does not run, are
//! [`Refusal::NotImpl`]: the run stops and the scenario proves nothing.

use super::{Engine, Observed, Refusal};
use crate::dsl::{self, Action, Arg, Expect, Flag, Scenario, Setup, TapeEntry, Verb, Zone};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work, zone_code};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{self as gop, Arg as OpArg, Instr, Opcode, Slot};
use gx_state::event::{EmitStore, Event, EventKind, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{Ask, ChanceError, ChanceSource};
use gx_state::store::{self, ObjRef, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use std::collections::BTreeMap;

/// The `Full` log of a scenario run: event counts by kind since the first action.
#[derive(Clone, Debug)]
pub struct Counts(pub [u32; 128]);

impl FullLog for Counts {
    fn append(&mut self, ev: &Event) {
        self.0[(ev.kind & 0x7f) as usize] += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// One queued random result.
#[derive(Clone, Debug)]
enum Rec {
    Chance { bound: u32, value: u32 },
    Shuffle(Vec<u16>),
}

/// The scenario's tape: results in file order (03 `ChanceSource::Tape`). A
/// result of another kind or bound is a divergence, an empty tape is exhausted
/// (CR 705.1, 706.1: the engine refuses the action, 16 "Failure modes").
#[derive(Clone, Debug, Default)]
pub struct ScenarioTape {
    recs: Vec<Rec>,
    at: usize,
}

impl ScenarioTape {
    fn ask_of(r: &Rec) -> Ask {
        match r {
            Rec::Chance { bound, .. } => Ask::chance(Purpose::Pick, *bound),
            Rec::Shuffle(o) => Ask::shuffle(o.len()),
        }
    }
    /// True when every queued result was read.
    pub fn is_empty(&self) -> bool {
        self.at >= self.recs.len()
    }
}

impl ChanceSource for ScenarioTape {
    const FLAG: SourceFlag = SourceFlag::Tape;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        let expected = Ask::chance(purpose, bound);
        let draw = self.at as u32;
        match self.recs.get(self.at) {
            None => Err(ChanceError::Exhausted { draw, expected }),
            Some(Rec::Chance { bound: b, value }) if *b == bound => {
                self.at += 1;
                Ok(*value)
            }
            Some(r) => Err(ChanceError::Divergence {
                draw,
                expected,
                got: Self::ask_of(r),
            }),
        }
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        let expected = Ask::shuffle(order.len());
        let draw = self.at as u32;
        match self.recs.get(self.at) {
            None => Err(ChanceError::Exhausted { draw, expected }),
            Some(Rec::Shuffle(o)) if o.len() == order.len() => {
                order.copy_from_slice(o);
                self.at += 1;
                Ok(())
            }
            Some(r) => Err(ChanceError::Divergence {
                draw,
                expected,
                got: Self::ask_of(r),
            }),
        }
    }
}

/// A store layout the engine can build: the empty store of its module. Its
/// views are pulled by `act` (`gx_view::derive`, 07).
pub trait Layout: EmitStore<Derived: gx_view::derive::Buffer> + gx_view::derive::Source {
    /// A boxed empty store.
    fn fresh() -> Box<Self>;
    /// A boxed zero `derived`.
    fn fresh_derived() -> Box<Self::Derived>;
}

macro_rules! layout {
    ($m:ident) => {
        impl Layout for $m::Store {
            fn fresh() -> Box<Self> {
                Box::new($m::Store::EMPTY)
            }
            fn fresh_derived() -> Box<$m::Derived> {
                Box::new($m::Derived::ZERO)
            }
        }
    };
}
layout!(n4);
layout!(n8);

/// One scenario's game over a store layout `G`.
pub struct Game<G: Layout> {
    g: Box<G>,
    d: Box<G::Derived>,
    log: Counts,
    tape: ScenarioTape,
    seats: u8,
    handles: BTreeMap<String, ObjRef>,
    cards: BTreeMap<String, u16>,
    counters: BTreeMap<String, u8>,
    staged: Box<[Event]>,
    payload: Box<[u16]>,
}

/// A refusal at setup.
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

fn parse_zone(w: &str) -> Option<Zone> {
    Some(match w {
        "library" => Zone::Library,
        "hand" => Zone::Hand,
        "battlefield" => Zone::Battlefield,
        "graveyard" => Zone::Graveyard,
        "stack" => Zone::Stack,
        "exile" => Zone::Exile,
        "command" => Zone::Command,
        _ => return None,
    })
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

    fn emit(&mut self, ev: Event) -> Result<ObjRef, Refusal> {
        let armed = gx_alloc::check::arm();
        let r = emit::<Full, Counts, G>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]);
        let allocs = armed.disarm();
        if allocs != 0 {
            return Err(refused(format!("emit allocated {allocs} times")));
        }
        r.map_err(|e| refused(format!("{e:?}")))
    }

    fn card_id(&mut self, name: &str) -> u16 {
        if let Some(id) = gx_view::repl_index::stub::by_name(name) {
            return id; // hand-built replacement sources (07), until cards carry them
        }
        let next = self.cards.len() as u16 + 1;
        *self.cards.entry(name.to_string()).or_insert(next)
    }

    fn counter_id(&mut self, kind: &str) -> Result<u8, Refusal> {
        let next = self.counters.len() + 1;
        if next > 255 && !self.counters.contains_key(kind) {
            return Err(refused("more than 255 counter kinds"));
        }
        Ok(*self.counters.entry(kind.to_string()).or_insert(next as u8))
    }

    /// A card into a zone: `ZoneMove` cause `Create` on the lowest free slot.
    fn create(&mut self, owner: u8, to: u8, card: u16) -> Result<ObjRef, Refusal> {
        let slot = {
            let r = self.g.regions();
            (0..r.slots.len()).find(|&i| zone::bit(r.free, i))
        }
        .ok_or_else(|| refused("no free slot"))?;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        self.emit(ev)
    }

    fn setup(sc: &Scenario) -> Result<Self, Refusal> {
        let mut gm = Game {
            g: G::fresh(),
            d: G::fresh_derived(),
            log: Counts([0; 128]),
            tape: ScenarioTape::default(),
            seats: sc.seats,
            handles: BTreeMap::new(),
            cards: BTreeMap::new(),
            counters: BTreeMap::new(),
            staged: vec![Event::ZERO; 256].into_boxed_slice(),
            payload: vec![0u16; 1024].into_boxed_slice(),
        };
        if sc.start == dsl::Start::Game {
            return Err(not_impl("start game needs gx-core::control::game"));
        }
        // CR 119.1, 119.1c: 20 life, 40 in Commander (the format table's rows).
        let life = if sc.format == "commander" { 40 } else { 20 };
        {
            let r = gm.g.regions();
            r.seat_fields[0] = sc.seats;
            for s in 0..sc.seats as usize {
                r.seats[s].life = life;
            }
        }
        for st in &sc.setup {
            match &st.item {
                Setup::Life(s, n) => gm.g.regions().seats[s.0 as usize].life = *n as i32,
                Setup::Card {
                    owner,
                    zone: z,
                    name,
                    copies,
                    handle,
                    flags,
                } => {
                    let card = gm.card_id(name);
                    let to = gm.zone_number(*z, owner.0 as usize);
                    for i in 0..(*copies).max(1) {
                        let obj = gm.create(owner.0, to, card)?;
                        if i == 0
                            && let Some(h) = handle
                        {
                            gm.handles.insert(h.clone(), obj);
                        }
                        gm.flags(obj, flags)?;
                    }
                }
                Setup::Commander {
                    owner,
                    name,
                    handle,
                } => {
                    let card = gm.card_id(name);
                    let to = gm.zone_number(Zone::Command, owner.0 as usize);
                    let obj = gm.create(owner.0, to, card)?;
                    // CR 903.3: the commander marker, a physical field (D20), written at setup.
                    gm.g.regions().slots[obj.slot as usize].cmdr = 1;
                    if let Some(h) = handle {
                        gm.handles.insert(h.clone(), obj);
                    }
                }
                Setup::Turn { seat, step, number } => {
                    let cursor = dsl::STEPS.iter().position(|s| s == step).unwrap_or(0);
                    let r = gm.g.regions();
                    r.turn_plan.turn_no = (*number).max(1);
                    r.turn_plan.active = seat.0;
                    r.turn_plan.cursor = cursor as u8;
                    r.seat_fields[1] = seat.0;
                    r.seat_fields[2] = seat.0;
                    r.seat_fields[3] = seat.0;
                }
                Setup::Priority(s) => gm.g.regions().seat_fields[3] = s.0,
            }
        }
        gm.log = Counts([0; 128]); // `events` counts from the first action (16)
        Ok(gm)
    }

    fn flags(&mut self, obj: ObjRef, flags: &[Flag]) -> Result<(), Refusal> {
        for f in flags {
            match f {
                Flag::Tapped => {
                    self.emit(Event::tap(0, obj.to_u32()))?;
                }
                Flag::Counter(kind, n) => {
                    let id = self.counter_id(kind)?;
                    let ev = Event::new(EventKind::AddCounters, 0)
                        .with_a(obj.to_u32())
                        .with_c(id as u32 | (*n).min(0xFFFF) << 8);
                    self.emit(ev)?;
                }
                // Setup writes: no event sets these yet.
                Flag::Sick => self.g.regions().slots[obj.slot as usize].status |= status::SICK,
                Flag::FaceDown => {
                    self.g.regions().slots[obj.slot as usize].status |= status::FACE_DOWN
                }
                Flag::Controller(s) => {
                    self.g.regions().slots[obj.slot as usize].set_controller(s.0)
                }
            }
        }
        Ok(())
    }

    fn handle(&self, h: &str) -> Result<ObjRef, Refusal> {
        self.handles
            .get(h)
            .copied()
            .ok_or_else(|| refused(format!("@{h} unbound")))
    }

    /// An `op` action as a one-op routine: value operands are loaded into
    /// the register of their position, ids are immediates (16 "Rule-level actions").
    fn op(&mut self, a: &Action) -> Result<u32, Refusal> {
        let Some(Arg::Word(name)) = a.args.first() else {
            return Err(refused("op needs a NAME"));
        };
        let Some(code) = Opcode::from_name(name) else {
            return Err(not_impl(format!(
                "{name} is not an op of gx-prog::op (a routine of ops needs gx-compile)"
            )));
        };
        let slots = code.info().slots;
        let mut regs = [0u32; 8];
        let mut ops: [OpArg; 3] = [OpArg::None; 3];
        let mut args = a.args[1..].iter();
        for (i, slot) in slots.iter().enumerate() {
            let reg = OpArg::Reg(i as u8);
            ops[i] = match slot {
                Slot::None => OpArg::None,
                Slot::Dst => OpArg::Reg(i as u8),
                Slot::Obj | Slot::Val => {
                    regs[i] = match args.next() {
                        Some(Arg::Handle(h)) => self.handle(h)?.to_u32(),
                        Some(Arg::Seat(s)) => s.0 as u32,
                        Some(Arg::Int(v)) => *v as i32 as u32,
                        other => return Err(refused(format!("{name}: operand {other:?}"))),
                    };
                    reg
                }
                Slot::Zone => match args.next() {
                    Some(Arg::Word(w)) => match parse_zone(w) {
                        Some(z) => OpArg::Imm(gop::zone_operand(code_of(z), 0)),
                        None => return Err(refused(format!("{name}: zone {w:?}"))),
                    },
                    other => return Err(refused(format!("{name}: zone operand {other:?}"))),
                },
                // A missing cause is an effect's move (CR 400.6).
                Slot::Cause => OpArg::Imm(Cause::Effect as u16),
                Slot::Counter => match args.next() {
                    Some(Arg::Word(w)) => OpArg::Imm(self.counter_id(w)? as u16),
                    other => return Err(refused(format!("{name}: counter operand {other:?}"))),
                },
                other => {
                    return Err(not_impl(format!(
                        "{name}: a {} operand needs a program table",
                        other.name()
                    )));
                }
            };
        }
        if let Some(extra) = args.next() {
            return Err(not_impl(format!(
                "{name}: extra operand {extra:?} (an optional or chosen action needs gx-core::control::choose)"
            )));
        }
        let ins = Instr::new(code, ops[0], ops[1], ops[2]);
        let op = ins
            .encode()
            .map_err(|e| refused(format!("{name}: {e:?}")))?;
        let routine_ops = [op, Op::ZERO];
        let routine = Routine {
            ops: &routine_ops,
            consts: &[],
        };
        let active = self.g.regions().turn_plan.active;
        let mut ctx = Context::seats(a.seat.0, active);
        ctx.slots[gop::Ctx::Source as usize] = 0;
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut self.staged,
                payload: &mut self.payload,
            },
        );
        ex.regs.r = regs;
        let r = ex.run::<Full, Counts, G, ScenarioTape>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut self.tape,
            &routine,
            10_000,
        );
        let allocs = armed.disarm();
        if allocs != 0 {
            return Err(refused(format!("exec allocated {allocs} times")));
        }
        match r {
            Ok(_) => Ok(1),
            Err(ExecError::Unsupported(op)) => Err(not_impl(format!(
                "gx-core::exec does not run {} yet",
                op.name()
            ))),
            Err(e) => Err(refused(format!("{name}: {e:?}"))),
        }
    }

    fn observe(&mut self, e: &Expect) -> Observed {
        let differs = |got: String| Observed::Differs(got);
        let check = |ok: bool, got: String| if ok { Observed::Holds } else { differs(got) };
        let n = self.n();
        match e {
            Expect::Life(s, v) => {
                let l = self.g.regions().seats[s.0 as usize].life;
                check(l as i64 == *v, format!("life {l}"))
            }
            Expect::Count(s, z, v) => {
                let zn = self.zone_number(*z, s.0 as usize);
                let r = self.g.regions();
                let seg = zone::segment(r.order, r.zones, r.index, zn);
                let c = match z {
                    Zone::Library | Zone::Hand | Zone::Graveyard => seg.len(),
                    // CR 108.4, 110.2: shared zones count what the seat controls.
                    _ => seg
                        .iter()
                        .filter(|&&sl| r.slots[sl as usize].controller() == s.0)
                        .count(),
                };
                check(c as u32 == *v, format!("count {c}"))
            }
            Expect::Zone(h, z) => match self.handle(h) {
                Ok(o) => {
                    let zn = self.g.regions().slots[o.slot as usize].zone;
                    let got = self.zone_name(zn);
                    check(got == Some(*z), format!("zone {got:?}"))
                }
                Err(_) => Observed::Unknown,
            },
            Expect::Stale(h) | Expect::Live(h) => match self.handle(h) {
                Ok(o) => {
                    let live = store::resolve(self.g.regions().slots, o).is_some();
                    check(live == matches!(e, Expect::Live(_)), format!("live {live}"))
                }
                Err(_) => Observed::Unknown,
            },
            Expect::Events(kind, v) => {
                let Some(k) = (0..128u8)
                    .filter_map(EventKind::from_u8)
                    .find(|k| k.name() == kind)
                else {
                    return differs(format!("no event kind {kind}"));
                };
                let c = self.log.0[k as usize];
                check(c == *v, format!("{c} {kind}"))
            }
            Expect::Lost(s) | Expect::Alive(s) => {
                let left = self.g.regions().seat_fields[4] & (1 << s.0) != 0;
                check(left == matches!(e, Expect::Lost(_)), format!("left {left}"))
            }
            Expect::Tapped(h) | Expect::Untapped(h) => match self.live_slot(h) {
                Some(si) => {
                    let t = self.g.regions().slots[si].status & status::TAPPED != 0;
                    check(t == matches!(e, Expect::Tapped(_)), format!("tapped {t}"))
                }
                None => differs("no live object".into()),
            },
            Expect::Damage(h, v) => match self.live_slot(h) {
                Some(si) => {
                    let d = self.g.regions().slots[si].damage as u32;
                    check(d == *v, format!("damage {d}"))
                }
                None => differs("no live object".into()),
            },
            Expect::Counter(h, kind, v) => {
                let (Some(_), Some(&id)) = (self.live_slot(h), self.counters.get(kind)) else {
                    return check(*v == 0, "no counters".into());
                };
                let Ok(o) = self.handle(h) else {
                    return Observed::Unknown;
                };
                // COUNT_COUNTERS through exec, so the reader is the interpreter's.
                let ins = Instr::new(
                    Opcode::CountCounters,
                    OpArg::Reg(0),
                    OpArg::Reg(1),
                    OpArg::Imm(id as u16),
                );
                let Ok(op) = ins.encode() else {
                    return Observed::Unknown;
                };
                let ops = [op, Op::ZERO];
                let mut ex = Exec::new(
                    Context::default(),
                    Work {
                        staged: &mut self.staged,
                        payload: &mut self.payload,
                    },
                );
                ex.regs.r[1] = o.to_u32();
                let r = ex.run::<Full, Counts, G, ScenarioTape>(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut self.tape,
                    &Routine {
                        ops: &ops,
                        consts: &[],
                    },
                    4,
                );
                match r {
                    Ok(_) => check(ex.regs.r[0] == *v, format!("{} {kind}", ex.regs.r[0])),
                    Err(_) => Observed::Unknown,
                }
            }
            Expect::TapeEmpty => check(self.tape.is_empty(), "tape not empty".into()),
            // Views (power, toughness) and frames (decisions) are not built yet.
            Expect::Decision(..) | Expect::Power(..) | Expect::Toughness(..) => {
                let _ = n;
                Observed::Unknown
            }
        }
    }

    /// The slot of the object a handle named, if that object is still live.
    fn live_slot(&mut self, h: &str) -> Option<usize> {
        let o = self.handle(h).ok()?;
        store::resolve(self.g.regions().slots, o).map(|s| s as usize)
    }

    fn tape(&mut self, t: &TapeEntry) -> Result<(), Refusal> {
        let rec = match t {
            TapeEntry::Coin(heads) => Rec::Chance {
                bound: 2,
                value: if *heads { 0 } else { 1 },
            },
            TapeEntry::Die { sides, value } => Rec::Chance {
                bound: *sides,
                value: value.saturating_sub(1),
            },
            TapeEntry::Pick { bound, value } => Rec::Chance {
                bound: *bound,
                value: *value,
            },
            TapeEntry::Shuffle { order, .. } => {
                Rec::Shuffle(order.iter().map(|p| p.saturating_sub(1) as u16).collect())
            }
            TapeEntry::Seating(_) => {
                return Err(not_impl("seating needs gx-core::control::game"));
            }
        };
        self.tape.recs.push(rec);
        Ok(())
    }
}

/// gaussian as a scenario [`Engine`]: a four-seat layout for up to four seats,
/// the eight-seat layout above.
#[derive(Default)]
pub struct CoreEngine {
    game: Option<Either>,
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

    /// Events of `kind` since the first action of the current scenario.
    pub fn events(&mut self, kind: EventKind) -> u32 {
        each!(self, g => g.log.0[kind as usize], 0)
    }

    /// The seat count of the current scenario.
    pub fn seats(&mut self) -> u8 {
        each!(self, g => g.seats, 0)
    }
}

impl Engine for CoreEngine {
    fn setup(&mut self, sc: &Scenario) -> Result<(), Refusal> {
        self.game = None;
        self.game = Some(if sc.seats as usize <= n4::N {
            Either::N4(Game::setup(sc)?)
        } else {
            Either::N8(Game::setup(sc)?)
        });
        Ok(())
    }
    fn tape(&mut self, entry: &TapeEntry) -> Result<(), Refusal> {
        each!(self, g => g.tape(entry), Err(refused("no game")))
    }
    fn apply(&mut self, action: &Action) -> Result<u32, Refusal> {
        if action.verb != Verb::Op {
            return Err(not_impl(format!(
                "the {:?} verb needs gx-core::control frames",
                action.verb
            )));
        }
        each!(self, g => g.op(action), Err(refused("no game")))
    }
    fn observe(&mut self, expect: &Expect) -> Observed {
        each!(self, g => g.observe(expect), Observed::Unknown)
    }
}
