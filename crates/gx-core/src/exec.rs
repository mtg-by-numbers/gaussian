//! `gx-core::exec`: the op interpreter.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Evaluation model" (D14: flat linear routines, typed registers, constants
//! in the program); event batches from [03 "Event batches"](../../../docs/hld/03-events-journal.md#event-batches)
//! (D4); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`Exec::run`] interprets a routine of 8-byte ops over a register file
//! ([`Regs`]) and a context ([`Context`]). Every event an op proposes is staged
//! in a caller buffer ([`Work`], from `Scratch`, D2) and emitted through
//! [`crate::act::act`], one event batch per op, or one for every op between
//! `BATCH_OPEN` and `BATCH_CLOSE`, under D4's four phases (replacement in
//! phase 1, the observe hook in phases 2 and 4).
//!
//! Covered: the control and register ops, and the ops whose events
//! `gx_state::event::FOLDED` folds (zone moves, life, tap and untap, damage
//! marking, counters, shuffle, coins and dice). Every other op is
//! [`ExecError::Unsupported`]. Nothing here allocates, panics on input or
//! reads ambient state: randomness comes from the `ChanceSource` type
//! parameter, or, for `Rng`, from the store header's own generator (03
//! "Randomness").
//!
//! Operand values are u32. An `obj` operand holds an ObjRef (`slot |
//! incarnation << 16`) or a seat: since incarnation 0 never resolves, every
//! value below [`SEAT_LIMIT`] is free to mean a seat (01, "Decisions").

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx, Instr, Opcode, REGS};
use gx_state::event::{
    EmitStore, Event, EventKind as K, Purpose, SourceFlag, counter, tally, verify,
};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceError, ChanceSource, MAX_SHUFFLE, Rng, Xoshiro256};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, PullCx, Source};

mod attach;
pub(crate) mod choice;
mod discard;
mod each;
mod effect;
mod error;
mod faces;
mod library;
mod mana;
mod pay;
mod route;
mod sets;
pub use error::ExecError;
pub use sets::{cast_flag, set_op};

/// Values below this in an `obj` operand are seats, not ObjRefs.
pub const SEAT_LIMIT: u32 = 0x1_0000;

/// Header byte of the `left` seat mask (13-seat-header.toml).
const LEFT_AT: usize = 4;
/// Header byte of `flags` (13-seat-header.toml; bit 1 `game_over`).
const FLAGS_AT: usize = 7;

/// Zone codes of a `zone` operand's low byte. Programs are seat-count free,
/// so a zone operand names a zone kind, and ops resolve it to the moved
/// card's owner's zone (CR 400.3); the order is 02-signature's `zone` bits.
pub mod zone_code {
    /// The owner's library.
    pub const LIBRARY: u8 = 0;
    /// The owner's hand.
    pub const HAND: u8 = 1;
    /// The battlefield.
    pub const BATTLEFIELD: u8 = 2;
    /// The owner's graveyard.
    pub const GRAVEYARD: u8 = 3;
    /// The stack.
    pub const STACK: u8 = 4;
    /// Exile.
    pub const EXILE: u8 = 5;
    /// The command zone.
    pub const COMMAND: u8 = 6;
}

/// Position codes of a `zone` operand's high byte (02 slot table).
pub mod position {
    /// Top (index 0).
    pub const TOP: u8 = 0;
    /// Bottom.
    pub const BOTTOM: u8 = 1;
    /// Shuffled into the library: the move, then a `Shuffle` (CR 401.3).
    pub const SHUFFLED_IN: u8 = 2;
}

/// The register file: the `Resolve` frame's eight u32 registers (04,
/// 04-frame-resolve) and their dead bits (CR 608.2b: an op that reads a dead
/// register skips). It lives in this struct until frames hold it; then the
/// frame bytes are the register file and writes go through `FrameSet`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Regs {
    /// Register values.
    pub r: [u32; REGS as usize],
    /// Bit `i` set: register `i` is dead.
    pub dead: u8,
}

impl Regs {
    /// Every register zero and live.
    pub const ZERO: Self = Self {
        r: [0; REGS as usize],
        dead: 0,
    };
}

/// The eight context slots of a routine (02, "Op catalogue": `ctx.self` to `ctx.x`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Context {
    /// Slot values by [`Ctx`] number.
    pub slots: [u32; 8],
}

impl Context {
    /// A context with `controller` and `active` set and every other slot zero.
    pub const fn seats(controller: u8, active: u8) -> Self {
        let mut slots = [0u32; 8];
        slots[Ctx::Controller as usize] = controller as u32;
        slots[Ctx::Owner as usize] = controller as u32;
        slots[Ctx::Active as usize] = active as u32;
        Self { slots }
    }
}

/// A routine: its ops and its constant pool (02-routine: `op_first`, `const_first`).
#[derive(Clone, Copy, Debug)]
pub struct Routine<'a> {
    /// The ops, pc 0 first.
    pub ops: &'a [Op],
    /// The constant pool a `k` operand indexes.
    pub consts: &'a [u32],
}

/// Caller-owned working memory for one run (D2): `Scratch.staged`,
/// `Scratch.staging`, and the program and `Scratch` walk regions `act`
/// pulls `repl_index` with (F6). Nothing in it outlives the run.
pub struct Work<'a> {
    /// Staged event rows of the open batch.
    pub staged: &'a mut [Event],
    /// Payload words: shuffle orders, at the offset a `Shuffle` row's `c` names.
    pub payload: &'a mut [u16],
    /// The program and walk regions for derive pulls.
    pub derive: PullCx<'a>,
}

impl<'w> Work<'w> {
    /// The working memory of an [`Env`](crate::control::Env): its staged
    /// rows, payload staging and derive walk (REVIEW-219 F19: exec works in
    /// the caller's `Scratch`, the same regions every control frame uses).
    pub fn from_env<C>(env: &'w mut crate::control::Env<'_, C>) -> Self {
        Self {
            staged: &mut *env.staged,
            payload: &mut *env.staging,
            derive: PullCx {
                prog: env.derive.prog,
                work: gx_view::derive::Work::work(&mut env.derive.work),
            },
        }
    }
}

/// How a run ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Done {
    /// The routine's result: 0 from `RET`, the operand of `RETURN`.
    pub result: u32,
    /// Ops executed.
    pub steps: u32,
    /// Event batches emitted.
    pub batches: u32,
}

/// One interpreter run: registers, context, pc and the open batch.
pub struct Exec<'w> {
    /// The register file.
    pub regs: Regs,
    /// The context slots.
    pub ctx: Context,
    /// The next op.
    pub pc: u16,
    /// Event batches the op at `pc` has emitted. Set it before [`Exec::run`]
    /// to restart a suspended op past the batches it already emitted; after a
    /// [`ExecError::Suspended`] it counts the suspended batch too, which the
    /// `Replace` frame finishes (D4, 04-frame-resolve `iter`; audit W4-7).
    pub iter: u16,
    /// The op's word kept across a suspension (04-frame-resolve `aux`):
    /// a token creation's new object (F7); `DEAL_DAMAGE` needs none since
    /// it became one batch (07 "Damage").
    pub aux: u32,
    /// The byte offset of the `Resolve` frame's set tail, when the routine
    /// has set registers (02 "Set registers"; 04-frame-resolve-sets.toml).
    pub sets: Option<u16>,
    work: Work<'w>,
    staged: usize,
    payload: usize,
    open: bool,
    rng: Option<Xoshiro256>,
    batches: u32,
}

/// An operand value: present, or read from a dead register (the op skips).
type Val = Option<u32>;

/// The game's seat count: the header's `n_seats` when set, else the layout's N.
fn seats<G: EmitStore + ?Sized>(g: &mut G) -> usize {
    let r = g.regions();
    let n = r.seat_fields[0] as usize;
    if (1..=r.n).contains(&n) { n } else { r.n }
}

/// The slot `v` names, if it is a live ObjRef (CR 400.7).
fn live<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<usize> {
    if v < SEAT_LIMIT {
        return None;
    }
    store::resolve(g.regions().slots, ObjRef::from_u32(v)).map(|s| s as usize)
}

/// The zone number of zone code `code` for a card owned by `owner`.
fn zone_of(code: u8, owner: usize, n: usize) -> Option<u8> {
    Some(match code {
        zone_code::LIBRARY => zone::library(owner),
        zone_code::HAND => zone::hand(owner),
        zone_code::BATTLEFIELD => zone::battlefield(n),
        zone_code::GRAVEYARD => zone::graveyard(owner),
        zone_code::STACK => zone::stack(n),
        zone_code::EXILE => zone::exile(n),
        zone_code::COMMAND => zone::command(n),
        _ => return None,
    })
}

/// Counters of kind `id` on slot `si`: the inline cells, then the spill chain (01).
fn counters_on<G: EmitStore + ?Sized>(g: &mut G, si: usize, id: u8) -> u32 {
    let r = g.regions();
    let s = &r.slots[si];
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        if c != 0 && c & 0xff == id as u32 {
            return c >> 8;
        }
    }
    let (mut cell, mut steps) = (s.spill, 0);
    while cell != zone::END
        && (cell as usize) < r.counter_spill.len()
        && steps < r.counter_spill.len()
    {
        let c = r.counter_spill[cell as usize];
        if c.cell != 0 && c.cell & 0xff == id as u32 {
            return c.cell >> 8;
        }
        cell = c.next;
        steps += 1;
    }
    0
}

impl<'w> Exec<'w> {
    /// A run at pc 0 with zeroed registers.
    pub fn new(ctx: Context, work: Work<'w>) -> Self {
        Self {
            regs: Regs::ZERO,
            ctx,
            pc: 0,
            iter: 0,
            aux: 0,
            sets: None,
            work,
            staged: 0,
            payload: 0,
            open: false,
            rng: None,
            batches: 0,
        }
    }

    /// Runs `routine` from `self.pc` until `RET` or `RETURN`, at most
    /// `budget` ops. `J` and `L` are the journal mode and its log (03),
    /// `C` supplies random results (`Tape`, `Search`; with `Rng` the store's
    /// header generator is used, so a live run and its fold agree).
    pub fn run<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        routine: &Routine<'_>,
        budget: u32,
    ) -> Result<Done, ExecError>
    where
        G::Derived: Buffer,
    {
        // A u16 pc addresses 65,535 ops; one more would wrap to pc 0 (F25).
        if routine.ops.len() > usize::from(u16::MAX) {
            return Err(ExecError::Pc(u16::MAX));
        }
        let mut steps = 0u32;
        // The batches the first op already emitted (a restart); every later
        // op starts at none.
        let mut resume = self.iter;
        loop {
            if steps >= budget {
                return Err(ExecError::Budget);
            }
            steps += 1;
            let pc = self.pc;
            let op = *routine.ops.get(pc as usize).ok_or(ExecError::Pc(pc))?;
            let ins = Instr::decode(op).map_err(|err| ExecError::Decode { pc, err })?;
            self.pc = pc.wrapping_add(1);
            self.iter = core::mem::take(&mut resume);
            // `DRAW` counts its own draws in `iter`, so it restarts as itself.
            let r = if self.iter > 0 && ins.op == Opcode::MoveSet {
                // The suspended batch is done; its collect ends (02).
                let zop = Self::imm(ins.args[1]);
                self.end_collect::<J, L, G>(g, d, log, zop, pc)
                    .map(|()| None)
            } else if self.iter > 0 && ins.op != Opcode::Draw {
                self.restart(g, chance, routine, &ins, pc)
            } else {
                self.step::<J, L, G, C>(g, d, log, chance, routine, &ins, pc)
            };
            let r = r.and_then(|done| {
                if done.is_none() && !self.open {
                    self.flush::<J, L, G>(g, d, log, pc)?;
                }
                Ok(done)
            });
            match r {
                Ok(Some(result)) => {
                    if self.open {
                        return Err(ExecError::BatchOpenAtEnd);
                    }
                    return Ok(Done {
                        result,
                        steps,
                        batches: self.batches,
                    });
                }
                Ok(None) => {}
                // The op did not complete: the pc stays on it and `iter`
                // counts its batches, so the run restarts there past them
                // once the `Replace` frame finishes (REVIEW-219 F19,
                // REVIEW-229 F10, REVIEW-main F3; D4).
                Err(e @ (ExecError::Suspended { .. } | ExecError::Cast { .. })) => {
                    self.pc = pc;
                    return Err(e);
                }
                Err(e) => return Err(e),
            }
        }
    }

    // ------------------------------------------------ operands

    fn val(&self, routine: &Routine<'_>, a: Arg, pc: u16, op: Opcode) -> Result<Val, ExecError> {
        Ok(match a {
            Arg::None => Some(0),
            Arg::Reg(r) => {
                if self.regs.dead & (1 << r) != 0 {
                    None
                } else {
                    Some(self.regs.r[r as usize])
                }
            }
            Arg::Imm(v) => Some(v as u32),
            Arg::Const(k) => Some(
                *routine
                    .consts
                    .get(k as usize)
                    .ok_or(ExecError::Operand { pc, op })?,
            ),
            Arg::Ctx(c) => Some(self.ctx.slots[c as usize]),
        })
    }

    /// A `NEXT`'s loop head when it is `FOR_EACH_OBJ` or `FOR_EACH_SEAT`.
    fn each_head(routine: &Routine<'_>, ins: &Instr) -> Option<(Instr, u16)> {
        let head = Self::imm(ins.args[0]);
        let h = Instr::decode(*routine.ops.get(usize::from(head))?).ok()?;
        matches!(h.op, Opcode::ForEachObj | Opcode::ForEachSeat).then_some((h, head))
    }

    fn imm(a: Arg) -> u16 {
        match a {
            Arg::Imm(v) => v,
            _ => 0,
        }
    }

    fn set(&mut self, dst: Arg, v: u32) {
        if let Arg::Reg(r) = dst {
            self.regs.r[r as usize] = v;
            self.regs.dead &= !(1 << r);
        }
    }

    /// A seat operand: below the game's seat count.
    /// Whether slot `si` has indestructible after layer 6 (02 "Keyword bits").
    fn indestructible<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        si: usize,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let _ = self
            .work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars);
        gx_view::chars::get(&d.view(), si)
            .is_some_and(|e| gx_view::chars::has(&e, gx_view::chars::kw::INDESTRUCTIBLE))
    }

    fn seat<G: EmitStore + ?Sized>(
        g: &mut G,
        v: u32,
        pc: u16,
        op: Opcode,
    ) -> Result<u8, ExecError> {
        if (v as usize) < seats(g) {
            Ok(v as u8)
        } else {
            Err(ExecError::Operand { pc, op })
        }
    }

    // ------------------------------------------------ staging

    fn stage(&mut self, ev: Event, pc: u16) -> Result<(), ExecError> {
        let row = self
            .work
            .staged
            .get_mut(self.staged)
            .ok_or(ExecError::Staging(pc))?;
        *row = ev;
        self.staged += 1;
        Ok(())
    }

    /// Emits the staged rows as one event batch (D4 phase 3) and clears them.
    fn flush<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if self.staged == 0 {
            return Ok(());
        }
        let n = self.staged;
        self.staged = 0;
        // This batch is the op's next one, emitted or suspended: either way
        // a restart must not stage it again (W4-7).
        self.iter = self.iter.saturating_add(1);
        let payload = &self.work.payload[..self.payload];
        self.payload = 0;
        // The batch's draws are folded into the header generator now, or the
        // batch failed and they never happened: either way the store's
        // generator is the one to draw from next (F2).
        self.rng = None;
        let rows = self.work.staged.get(..n).unwrap_or(&[]);
        match crate::act::act::<J, L, G>(g, d, log, &mut self.work.derive, rows, &[], payload) {
            Ok(crate::act::Acted::Done { .. }) => {}
            Ok(crate::act::Acted::Suspended { frame, .. }) => {
                return Err(ExecError::Suspended { pc, frame });
            }
            Err(crate::act::ActError::Emit { row, err }) => {
                return Err(ExecError::Emit { pc, row, err });
            }
            Err(err) => return Err(ExecError::Act { pc, err }),
        }
        self.batches += 1;
        Ok(())
    }

    fn need_flush(&self, pc: u16) -> Result<(), ExecError> {
        if self.open {
            Err(ExecError::NeedsFlush(pc))
        } else {
            Ok(())
        }
    }

    // ------------------------------------------------ randomness

    /// Draws a result in `0..bound` from `src`. With an `Rng`-flagged
    /// source, `src`'s generator is first set to the run's (the header's,
    /// or the one the open batch has advanced), so wrappers such as
    /// `Recording<Rng>` see the draw (F1). Returns the value and the
    /// generator after it; the caller commits that only once the row is
    /// staged (F2). A value outside `0..bound` is refused (F24).
    fn chance<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        purpose: Purpose,
        bound: u32,
        pc: u16,
    ) -> Result<(u32, Option<Xoshiro256>), ExecError> {
        let (v, next) = if let Some(mut store) = self.store_draw(g, src, pc)? {
            let v = store
                .chance(purpose, bound)
                .map_err(|err| ExecError::Chance { pc, err })?;
            (v, Some(store.state))
        } else {
            self.sync(g, src, pc)?;
            let v = src
                .chance(purpose, bound)
                .map_err(|err| ExecError::Chance { pc, err })?;
            (v, Self::after(src))
        };
        if v >= bound {
            let err = ChanceError::BadResult { draw: 0 };
            return Err(ExecError::Chance { pc, err });
        }
        Ok((v, next))
    }

    /// For an `Rng`-flagged source that holds no generator of its own
    /// (`StoreRng`), a live [`Rng`] over the run's generator (the header's,
    /// or the one the open batch has advanced): the draw is made from the
    /// store's own state, and the caller commits the state after it.
    fn store_draw<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        pc: u16,
    ) -> Result<Option<Rng>, ExecError> {
        if C::FLAG == SourceFlag::Rng && src.generator().is_none() {
            Ok(Some(Rng::new(self.generator(g, pc)?)))
        } else {
            Ok(None)
        }
    }

    /// Sets an `Rng`-flagged source's generator to the run's.
    fn sync<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        pc: u16,
    ) -> Result<(), ExecError> {
        if C::FLAG == SourceFlag::Rng {
            let start = self.generator(g, pc)?;
            if let Some(st) = src.generator() {
                *st = start;
            }
        }
        Ok(())
    }

    /// An `Rng`-flagged source's generator after a draw.
    fn after<C: ChanceSource>(src: &mut C) -> Option<Xoshiro256> {
        if C::FLAG == SourceFlag::Rng {
            src.generator().map(|s| *s)
        } else {
            None
        }
    }

    /// Commits a staged draw: the payload words it used and the generator.
    fn commit(&mut self, words: usize, next: Option<Xoshiro256>) {
        self.payload += words;
        if next.is_some() {
            self.rng = next;
        }
    }

    fn generator<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        pc: u16,
    ) -> Result<Xoshiro256, ExecError> {
        match self.rng {
            Some(s) => Ok(s),
            None => Xoshiro256::from_bytes(g.regions().rng).ok_or(ExecError::Unseeded(pc)),
        }
    }

    /// Stages a `Shuffle` of `seat`'s library of `len` cards (CR 701.24a).
    fn shuffle<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let len = {
            let r = g.regions();
            zone::segment(r.order, r.zones, r.index, zone::library(seat as usize)).len()
        };
        let at = self.payload;
        if len > MAX_SHUFFLE {
            return Err(ExecError::Staging(pc));
        }
        let store = self.store_draw(g, src, pc)?;
        if store.is_none() {
            self.sync(g, src, pc)?;
        }
        let order = self
            .work
            .payload
            .get_mut(at..at + len)
            .ok_or(ExecError::Staging(pc))?;
        let next = if let Some(mut store) = store {
            store
                .shuffle(order)
                .map_err(|err| ExecError::Chance { pc, err })?;
            Some(store.state)
        } else {
            src.shuffle(order)
                .map_err(|err| ExecError::Chance { pc, err })?;
            Self::after(src)
        };
        self.stage(Event::shuffle(0, seat, at as u32, C::FLAG), pc)?;
        self.commit(len, next);
        Ok(())
    }

    // ------------------------------------------------ ops

    /// Runs one op; `Some(result)` when the routine returns.
    #[allow(clippy::too_many_arguments)]
    fn step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let v = |x: Arg| self.val(routine, x, pc, op);
        // Dead operands skip the op (CR 608.2b); a dst never reads.
        macro_rules! get {
            ($x:expr) => {
                match v($x)? {
                    Some(x) => x,
                    None => return Ok(None),
                }
            };
        }
        let bad = ExecError::Operand { pc, op };
        let source = self.ctx.slots[Ctx::Source as usize];
        match op {
            // ---------------- control
            Opcode::Ret => return Ok(Some(0)),
            Opcode::Return => return Ok(Some(v(a)?.unwrap_or(0))),
            Opcode::Jump => self.pc = Self::imm(a),
            Opcode::JumpIf | Opcode::JumpIfNot => {
                let x = get!(a);
                if (x != 0) == (op == Opcode::JumpIf) {
                    self.pc = Self::imm(b);
                }
            }
            Opcode::BatchOpen => {
                if self.open {
                    return Err(ExecError::BatchNested(pc));
                }
                self.open = true;
            }
            Opcode::BatchClose => {
                if !self.open {
                    return Err(ExecError::BatchNotOpen(pc));
                }
                self.open = false;
            }
            // ---------------- register and amount arithmetic (CR 107.1)
            Opcode::Load => {
                let x = get!(b);
                self.set(a, x);
            }
            Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Div
            | Opcode::DivUp
            | Opcode::Min
            | Opcode::Max
            | Opcode::Eq
            | Opcode::Ne
            | Opcode::Lt
            | Opcode::Le => {
                let (x, y) = (get!(b), get!(c));
                let (sx, sy) = (x as i32, y as i32);
                let r = match op {
                    Opcode::Add => x.wrapping_add(y),
                    Opcode::Sub => x.wrapping_sub(y),
                    Opcode::Mul => x.wrapping_mul(y),
                    Opcode::Div | Opcode::DivUp => {
                        if sy == 0 {
                            return Err(ExecError::DivideByZero(pc));
                        }
                        // CR 107.1a: DIV rounds down (toward -inf), DIV_UP up.
                        let q = sx.wrapping_div(sy);
                        let frac = sx.wrapping_rem(sy) != 0;
                        let same = (sx < 0) == (sy < 0);
                        let r = match op {
                            Opcode::DivUp if frac && same => q.wrapping_add(1),
                            Opcode::Div if frac && !same => q.wrapping_sub(1),
                            _ => q,
                        };
                        r as u32
                    }
                    Opcode::Min => sx.min(sy) as u32,
                    Opcode::Max => sx.max(sy) as u32,
                    Opcode::Eq => (x == y) as u32,
                    Opcode::Ne => (x != y) as u32,
                    Opcode::Lt => (sx < sy) as u32,
                    _ => (sx <= sy) as u32,
                };
                self.set(a, r);
            }
            // ---------------- queries over folded state
            Opcode::CountCounters => {
                let o = get!(b);
                let id = Self::imm(c);
                if id > 0xff {
                    return Err(bad);
                }
                let n = if o < SEAT_LIMIT {
                    let s = Self::seat(g, o, pc, op)? as usize;
                    let seat = &g.regions().seats[s];
                    match id as u8 {
                        counter::POISON => seat.poison as u32,
                        counter::RAD => seat.rad as u32,
                        counter::ENERGY => seat.energy as u32,
                        _ => 0,
                    }
                } else {
                    // CR 107.2: an object that no longer exists has no counters.
                    match live(g, o) {
                        Some(si) => counters_on(g, si, id as u8),
                        None => 0,
                    }
                };
                self.set(a, n);
            }
            Opcode::Mode | Opcode::TargetShare => {
                let v = self.choice_word(g, ins.op, Self::imm(b) as usize);
                self.set(a, v);
            }
            Opcode::GetTally => {
                let s = Self::seat(g, get!(b), pc, op)? as usize;
                let id = Self::imm(c) as usize;
                if id >= tally::COUNT {
                    return Err(bad);
                }
                let n = g.regions().history[s][id];
                self.set(a, n as u32);
            }
            // ---------------- zone moves (CR 400, 701)
            Opcode::Move => {
                let Some(si) = live(g, get!(a)) else {
                    return Ok(None);
                };
                let zop = Self::imm(b);
                let cause = Cause::from_u8(Self::imm(c) as u8).ok_or(bad)?;
                if matches!(cause, Cause::Create | Cause::Cease | Cause::Meld)
                    || Self::imm(c) > 0xff
                {
                    return Err(bad);
                }
                let n = g.regions().n;
                let (obj, owner) = {
                    let r = g.regions();
                    let s = &r.slots[si];
                    (
                        ObjRef {
                            slot: si as u16,
                            incarnation: s.incarnation,
                        },
                        s.owner() as usize,
                    )
                };
                let to = zone_of(zop as u8, owner, n).ok_or(bad)?;
                let pos = match (zop >> 8) as u8 {
                    position::TOP => Pos::Top,
                    position::BOTTOM => Pos::Bottom,
                    position::SHUFFLED_IN if zop as u8 == zone_code::LIBRARY => {
                        self.need_flush(pc)?;
                        Pos::Top
                    }
                    _ => return Err(bad),
                };
                self.stage(
                    Event::zone_move(0, obj.to_u32(), pack_dest(to, pos), cause),
                    pc,
                )?;
                if (zop >> 8) as u8 == position::SHUFFLED_IN {
                    // The move first, then the shuffle of the library it joined.
                    self.flush::<J, L, G>(g, d, log, pc)?;
                    self.shuffle(g, chance, owner as u8, pc)?;
                }
                self.moved::<J, L, G>(g, d, log, a, obj, pc)?;
            }
            // CR 701.9: a player discards (`discard`; the discard family's).
            Opcode::Discard if matches!(v(a), Ok(Some(x)) if x < SEAT_LIMIT) => {
                self.discard_step(g, d, routine, ins, pc)?
            }
            Opcode::Destroy | Opcode::Sacrifice | Opcode::Exile | Opcode::Discard => {
                let Some(si) = live(g, get!(a)) else {
                    return Ok(None);
                };
                let n = g.regions().n;
                let (inc, zn, owner) = {
                    let s = &g.regions().slots[si];
                    (s.incarnation, s.zone, s.owner() as usize)
                };
                // CR 701.21a: the sacrificing seat must control the permanent,
                // by layer 2 (`chars`, D12; REVIEW-main F7).
                let ctl = if op == Opcode::Sacrifice {
                    self.work
                        .derive
                        .pull(&*g, d, gx_view::derive::ViewId::Chars)
                        .map_err(|e| ExecError::Act {
                            pc,
                            err: crate::act::ActError::Trigger(crate::trigger::TrigError::Derive(
                                e,
                            )),
                        })?;
                    gx_view::chars::get(&d.view(), si).map_or(u8::MAX, |e| e.controller())
                } else {
                    0
                };
                let (from_ok, to, cause) = match op {
                    // CR 701.8a, 701.21a: only a permanent is destroyed or sacrificed.
                    Opcode::Destroy => (
                        zn == zone::battlefield(n),
                        zone::graveyard(owner),
                        Cause::Destroy,
                    ),
                    // CR 701.21a: a seat sacrifices only a permanent it
                    // controls; the sacrificing seat is `ctx.controller` (F12).
                    Opcode::Sacrifice => (
                        zn == zone::battlefield(n)
                            && u32::from(ctl) == self.ctx.slots[Ctx::Controller as usize],
                        zone::graveyard(owner),
                        Cause::Sacrifice,
                    ),
                    // CR 701.9a: a discarded card leaves its owner's hand.
                    Opcode::Discard => (
                        zn == zone::hand(owner),
                        zone::graveyard(owner),
                        Cause::Discard,
                    ),
                    _ => (zn != zone::exile(n), zone::exile(n), Cause::Exile),
                };
                // CR 702.12b: an indestructible permanent is not destroyed.
                let from_ok = from_ok && !(op == Opcode::Destroy && self.indestructible(g, d, si));
                if from_ok {
                    let obj = ObjRef {
                        slot: si as u16,
                        incarnation: inc,
                    };
                    self.stage(
                        Event::zone_move(0, obj.to_u32(), pack_dest(to, Pos::Top), cause),
                        pc,
                    )?;
                    self.moved::<J, L, G>(g, d, log, a, obj, pc)?;
                }
            }
            // CR 701.6a, 113.7: a countered spell goes to its owner's
            // graveyard; a countered ability leaves the stack and ceases to
            // exist.
            Opcode::Counter => {
                let Some(si) = live(g, get!(a)) else {
                    return Ok(None);
                };
                let n = g.regions().n;
                let Some((inc, zn, owner, ability)) = g.regions().slots.get(si).map(|s| {
                    (
                        s.incarnation,
                        s.zone,
                        s.owner() as usize,
                        s.stack_source != 0,
                    )
                }) else {
                    return Ok(None);
                };
                if zn == zone::stack(n) {
                    let obj = ObjRef {
                        slot: si as u16,
                        incarnation: inc,
                    };
                    if ability {
                        self.stage(
                            Event::new(K::PopStack, 0)
                                .with_a(obj.to_u32())
                                .with_cause(Cause::Counter as u8),
                            pc,
                        )?;
                    } else {
                        self.stage(
                            Event::zone_move(
                                0,
                                obj.to_u32(),
                                pack_dest(zone::graveyard(owner), Pos::Top),
                                Cause::Counter,
                            ),
                            pc,
                        )?;
                        self.moved::<J, L, G>(g, d, log, a, obj, pc)?;
                    }
                }
            }
            Opcode::Mill => {
                // CR 701.17a: the top N cards, one batch; fewer when the library is short (701.17b).
                let s = Self::seat(g, get!(a), pc, op)?;
                let count = amount(get!(b)) as usize; // CR 107.1b: a negative count mills nothing (F18)
                let mut i = 0;
                while i < count {
                    let obj = {
                        let r = g.regions();
                        let lib =
                            zone::segment(r.order, r.zones, r.index, zone::library(s as usize));
                        match lib.get(i) {
                            Some(&slot) => ObjRef {
                                slot,
                                incarnation: r.slots[slot as usize].incarnation,
                            },
                            None => break,
                        }
                    };
                    let to = pack_dest(zone::graveyard(s as usize), Pos::Top);
                    self.stage(Event::zone_move(0, obj.to_u32(), to, Cause::Mill), pc)?;
                    i += 1;
                }
            }
            Opcode::Draw => {
                // CR 121.2: one at a time, each its own batch; from an empty
                // library a `Draw` with no card sets the seat's flag (121.4, 704.5b).
                let s = Self::seat(g, get!(a), pc, op)?;
                // A count past every slot only repeats drawing from an empty
                // library; capped so a draw loop stays inside the op budget.
                let count = amount(get!(b)).min(g.regions().slots.len() as u32 + 1);
                if count > 0 {
                    self.need_flush(pc)?;
                }
                // One batch per draw, so `iter` counts the draws done; a
                // restart continues from there (W4-7).
                while u32::from(self.iter) < count {
                    let top = {
                        let r = g.regions();
                        zone::segment(r.order, r.zones, r.index, zone::library(s as usize))
                            .first()
                            .map(|&slot| ObjRef {
                                slot,
                                incarnation: r.slots[slot as usize].incarnation,
                            })
                    };
                    self.stage(Event::draw(0, s, top.map_or(0, ObjRef::to_u32)), pc)?;
                    self.flush::<J, L, G>(g, d, log, pc)?;
                }
            }
            Opcode::Shuffle => {
                let s = Self::seat(g, get!(a), pc, op)?;
                // The order is drawn against the library as it is now; rows
                // staged before it in an open batch could change its length (F4).
                self.need_flush(pc)?;
                self.shuffle(g, chance, s, pc)?;
            }
            // ---------------- mana (CR 106.4)
            Opcode::AddMana => {
                // `b` is a mana word (gx-state `event::mana::word`): a key
                // and a count; no count adds nothing (106.5).
                let s = Self::seat(g, get!(a), pc, op)?;
                let w = get!(b);
                if (w >> 16) & 0xff == 0 {
                    return Ok(None);
                }
                self.stage(Event::new(K::AddMana, 0).with_seat(s).with_c(w), pc)?;
            }
            // ---------------- status (CR 701.26)
            Opcode::Tap | Opcode::Untap => {
                let Some(si) = live(g, get!(a)) else {
                    return Ok(None);
                };
                let (inc, zn, st) = {
                    let s = &g.regions().slots[si];
                    (s.incarnation, s.zone, s.status)
                };
                let n = g.regions().n;
                let tapped = st & status::TAPPED != 0;
                // CR 701.26a: only an untapped permanent taps; only a tapped one untaps.
                if zn == zone::battlefield(n) && tapped == (op == Opcode::Untap) {
                    let obj = ObjRef {
                        slot: si as u16,
                        incarnation: inc,
                    }
                    .to_u32();
                    let ev = if op == Opcode::Tap {
                        Event::tap(0, obj)
                    } else {
                        Event::untap(0, obj)
                    };
                    self.stage(ev, pc)?;
                }
            }
            // ---------------- counters (CR 122)
            Opcode::AddCounters | Opcode::RemoveCounters => {
                let o = get!(a);
                let id = Self::imm(b);
                // CR 107.1b: a negative count does nothing (REVIEW-main F18).
                let count = amount(get!(c));
                if id == 0 || id > 0xff || count > 0xFFFF {
                    return Err(bad);
                }
                if count == 0 {
                    return Ok(None);
                }
                let kind = if op == Opcode::AddCounters {
                    K::AddCounters
                } else {
                    K::RemoveCounters
                };
                let cw = id as u32 | count << 8;
                let ev = if o < SEAT_LIMIT {
                    let s = Self::seat(g, o, pc, op)?;
                    Event::new(kind, 0).with_seat(s).with_c(cw)
                } else {
                    match live(g, o) {
                        Some(_) => Event::new(kind, 0).with_a(o).with_c(cw),
                        None => return Ok(None),
                    }
                };
                self.stage(ev, pc)?;
            }
            Opcode::MoveCounters => {
                // CR 122.5: every counter of the kind moves; one batch.
                let (from, to) = (get!(a), get!(b));
                let id = Self::imm(c);
                if id == 0 || id > 0xff {
                    return Err(bad);
                }
                let (Some(fs), Some(ts)) = (live(g, from), live(g, to)) else {
                    return Ok(None);
                };
                // CR 122.5: counters cannot move from an object onto itself.
                if fs == ts {
                    return Ok(None);
                }
                let n = counters_on(g, fs, id as u8).min(0xFFFF);
                if n > 0 {
                    let cw = id as u32 | n << 8;
                    self.stage(Event::new(K::RemoveCounters, 0).with_a(from).with_c(cw), pc)?;
                    self.stage(Event::new(K::AddCounters, 0).with_a(to).with_c(cw), pc)?;
                }
            }
            // ---------------- life (CR 119)
            Opcode::GainLife | Opcode::LoseLife | Opcode::PayLife => {
                let s = Self::seat(g, get!(a), pc, op)?;
                let n = amount(get!(b)) as i32;
                if n <= 0 {
                    return Ok(None);
                }
                if op == Opcode::PayLife && g.regions().seats[s as usize].life < n {
                    return Err(ExecError::CannotPay(pc));
                }
                let ev = if op == Opcode::GainLife {
                    Event::gain_life(0, s, n as u32, source)
                } else {
                    Event::lose_life(0, s, n as u32, source)
                };
                self.stage(ev, pc)?;
            }
            Opcode::SetLife => {
                // CR 119.5: one loss or one gain of the difference, never a "set" event.
                let s = Self::seat(g, get!(a), pc, op)?;
                // A life total is signed (CR 107.1b allows a negative total);
                // the difference is taken wide, so it never wraps.
                let total = i64::from(get!(b) as i32);
                let life = i64::from(g.regions().seats[s as usize].life);
                let diff = total - life;
                let n = u32::try_from(diff.unsigned_abs()).unwrap_or(u32::MAX);
                if diff > 0 {
                    self.stage(Event::gain_life(0, s, n, source), pc)?;
                } else if diff < 0 {
                    self.stage(Event::lose_life(0, s, n, source), pc)?;
                }
            }
            Opcode::ExchangeLife => {
                // CR 701.12a with 119.5: the lower total gains, the higher loses, at once.
                let (x, y) = (
                    Self::seat(g, get!(a), pc, op)?,
                    Self::seat(g, get!(b), pc, op)?,
                );
                let (lx, ly) = {
                    let r = g.regions();
                    (r.seats[x as usize].life, r.seats[y as usize].life)
                };
                if lx != ly {
                    let (lo, hi) = if lx < ly { (x, y) } else { (y, x) };
                    let d = ly.abs_diff(lx);
                    self.stage(Event::gain_life(0, lo, d, source), pc)?;
                    self.stage(Event::lose_life(0, hi, d, source), pc)?;
                }
            }
            // ---------------- damage marking (CR 120.3)
            Opcode::DealDamage => {
                let (src, to) = (get!(a), get!(b));
                let n = amount(get!(c)).min(0xFF_FFFF);
                if n == 0 {
                    return Ok(None); // CR 120.8: 0 damage is not dealt
                }
                self.deal_damage(g, [src, to, n], pc)?;
            }
            Opcode::RemoveDamage => {
                let o = get!(a);
                let Some(si) = live(g, o) else {
                    return Ok(None);
                };
                let n = amount(get!(b));
                let have = g.regions().slots[si].damage as u32;
                // Removing no damage (or a negative amount, CR 107.1b) is nothing.
                if have == 0 || n == 0 {
                    return Ok(None);
                }
                // `ClearDamage` b: the amount removed, 0 for all (F18).
                let b = if n >= have { 0 } else { n };
                self.stage(Event::new(K::ClearDamage, 0).with_a(o).with_b(b), pc)?;
            }
            // ---------------- coins and dice (CR 705, 706)
            Opcode::Flip => {
                let s = Self::seat(g, get!(b), pc, op)?;
                let (x, next) = self.chance(g, chance, Purpose::Coin, 2, pc)?;
                self.stage(
                    Event::chance(0, Purpose::Coin, 2, x, C::FLAG).with_seat(s),
                    pc,
                )?;
                self.commit(0, next);
                self.set(a, x);
            }
            Opcode::Roll => {
                let sides = get!(b);
                let s = Self::seat(g, get!(c), pc, op)?;
                if sides == 0 {
                    return Err(bad);
                }
                let (x, next) = self.chance(g, chance, Purpose::Die, sides, pc)?;
                self.stage(
                    Event::chance(0, Purpose::Die, sides, x, C::FLAG).with_seat(s),
                    pc,
                )?;
                self.commit(0, next);
                // `chance` refused any x >= sides, so x + 1 <= sides (F24).
                self.set(a, x.saturating_add(1));
            }
            Opcode::LoseGame => {
                let s = Self::seat(g, get!(a), pc, op)?;
                self.lose_game(g, d, s, pc)?;
            }
            Opcode::ForEachObj | Opcode::ForEachSeat | Opcode::Count | Opcode::Get => {
                self.each_step(g, d, routine, ins, pc)?
            }
            Opcode::Next if Self::each_head(routine, ins).is_some() => {
                if let Some((h, head)) = Self::each_head(routine, ins) {
                    self.next_each(g, d, routine, &h, head, pc)?
                }
            }
            Opcode::ForEachIn
            | Opcode::Next
            | Opcode::CountSet
            | Opcode::InSet
            | Opcode::SetAdd
            | Opcode::SetOp
            | Opcode::MoveSet
            | Opcode::Cast => self.set_step::<J, L, G>(g, d, log, routine, ins, pc)?,
            // CR 111, 707, 708, 712: tokens, copies and faces (`faces`).
            Opcode::CreateToken
            | Opcode::CreateTokenCopy
            | Opcode::CopyStackObject
            | Opcode::TurnFaceUp
            | Opcode::SetFace => self.face_step::<J, L, G>(g, d, log, routine, ins, pc)?,
            // CR 701.3: attach and unattach (`attach`).
            Opcode::AttachTo | Opcode::Unattach => self.attach_step(g, d, routine, ins, pc)?,
            // CR 608.2c, 608.2d: a test or a choice inside a resolution
            // (`choice`; the flow family's).
            Opcode::Test | Opcode::ChooseMay => self.choice_step(g, d, routine, ins, pc)?,
            // CR 701.23, 701.22: library instructions (`library`; the
            // library family's).
            Opcode::Search | Opcode::Scry | Opcode::Surveil | Opcode::PutOntoBattlefield => {
                self.library_step(g, d, routine, ins, pc)?
            }
            // CR 611.2: a continuous effect from a resolution (`effect`).
            Opcode::AddEffect => self.effect_step(g, routine, ins, pc)?,
            // CR 118.1: a payment an instruction makes (`pay`; the pay family's).
            Opcode::PayCost => self.pay_step(g, d, routine, ins, pc)?,
            // Any op no arm names: its family's (`route`), else `mana`'s.
            _ => self.family_step::<J, _, _, _>(g, d, log, chance, route::at(routine, ins, pc))?,
        }
        Ok(None)
    }

    /// Restarts the op at `pc` after a suspension, past the `self.iter`
    /// batches it already emitted (D4, audit W4-7, REVIEW-main F3; `DRAW`
    /// restarts through `step`, which continues its draws): a shuffle-in
    /// shuffles, a zone op leaves the
    /// new object in its register (the `Replace` frame's result, 400.7), and
    /// every other op, a single batch, is done.
    fn restart<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        chance: &mut C,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<Option<u32>, ExecError> {
        let [a, b, _] = ins.args;
        match ins.op {
            Opcode::Move
            | Opcode::Destroy
            | Opcode::Sacrifice
            | Opcode::Exile
            | Opcode::Discard
            | Opcode::Counter => {
                if let (Arg::Reg(_), Some(v)) = (a, self.val(routine, a, pc, ins.op)?) {
                    self.follow(g, a, v);
                }
                let zop = Self::imm(b);
                let shuffle_in = ins.op == Opcode::Move
                    && zop as u8 == zone_code::LIBRARY
                    && (zop >> 8) as u8 == position::SHUFFLED_IN;
                if shuffle_in && self.iter == 1 {
                    // The move is done; its library is shuffled next (401.3).
                    let v = self
                        .val(routine, a, pc, ins.op)?
                        .filter(|&v| v >= SEAT_LIMIT);
                    let slot = v.map(|v| ObjRef::from_u32(v).slot as usize);
                    let owner = slot.and_then(|si| g.regions().slots.get(si).map(|s| s.owner()));
                    if let Some(seat) = owner {
                        self.shuffle(g, chance, seat, pc)?;
                    }
                }
            }
            // A creation the `Replace` frame finished: the token in its
            // slot (`aux` is `slot + 1`, 0 none; CR 111.1) goes to register
            // `a` at the slot's incarnation now (400.7; F7, REVIEW-338 F2);
            // a creation replaced away leaves the slot free and the
            // register alone.
            Opcode::CreateToken | Opcode::CreateTokenCopy if self.aux != 0 => {
                let slot = self.aux - 1;
                let now = {
                    let r = g.regions();
                    let i = slot as usize;
                    r.slots
                        .get(i)
                        .filter(|_| !zone::bit(r.free, i))
                        .map(|s| s.incarnation)
                };
                if let (Arg::Reg(_), Some(incarnation)) = (a, now) {
                    let o = ObjRef {
                        slot: slot as u16,
                        incarnation,
                    };
                    self.set(a, o.to_u32());
                }
            }
            _ => {}
        }
        Ok(None)
    }

    /// Points register `a`, holding `v`, at its slot's object now: a zone
    /// move the `Replace` frame finished left a new incarnation (CR 400.7).
    fn follow<G: EmitStore + ?Sized>(&mut self, g: &mut G, a: Arg, v: u32) {
        if v < SEAT_LIMIT {
            return;
        }
        let o = ObjRef::from_u32(v);
        let now = g
            .regions()
            .slots
            .get(o.slot as usize)
            .map(|s| s.incarnation);
        if let Some(now) = now.filter(|&n| n != o.incarnation) {
            let new = ObjRef {
                slot: o.slot,
                incarnation: now,
            };
            self.set(a, new.to_u32());
        }
    }

    // ------------------------------------------------ op helpers

    /// W3-11: a zone op whose object operand is a register leaves the new
    /// object there (CR 400.7). Outside a batch the move is emitted now and
    /// the slot read back, so a replaced or refused move leaves the register
    /// alone; inside one, the new object is the slot's next incarnation.
    fn moved<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        a: Arg,
        obj: ObjRef,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let Arg::Reg(_) = a else {
            return Ok(());
        };
        let now = if self.open {
            obj.incarnation.wrapping_add(1)
        } else {
            self.flush::<J, L, G>(g, d, log, pc)?;
            let slot = obj.slot as usize;
            g.regions()
                .slots
                .get(slot)
                .map_or(obj.incarnation, |s| s.incarnation)
        };
        if now != obj.incarnation {
            let new = ObjRef {
                slot: obj.slot,
                incarnation: now,
            };
            self.set(a, new.to_u32());
        }
        Ok(())
    }

    /// `DEAL_DAMAGE` of `n` (after CR 120.8) from `src` to `to`: one
    /// `DamageDealt` row (CR 120.4), staged in the op's batch or the open
    /// one (CR 120.9: damage dealt at once is one batch). `act` prevents or
    /// replaces it, drops it where it cannot be dealt (CR 120.1a, 400.7), and
    /// stages its results after it (CR 120.3; 07 "Damage"), so the row that
    /// is emitted reports what was really dealt. A stale object is nothing.
    fn deal_damage<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        [src, to, n]: [u32; 3],
        pc: u16,
    ) -> Result<(), ExecError> {
        if to < SEAT_LIMIT {
            Self::seat(g, to, pc, Opcode::DealDamage)?;
        } else if live(g, to).is_none() {
            return Ok(());
        }
        self.stage(damage(src, to, n, false), pc)
    }

    /// `MODE` (CR 601.2b: the mode word, a bit per chosen mode) or
    /// `TARGET_SHARE` of target `i` (601.2d) of the resolving object,
    /// `ctx.self`; 0 for a stale object or one with no choice run (02 "Op
    /// catalogue").
    fn choice_word<G: EmitStore + ?Sized>(&self, g: &mut G, op: Opcode, i: usize) -> u32 {
        let me = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        if me < SEAT_LIMIT || live(g, me).is_none() {
            return 0;
        }
        let o = ObjRef::from_u32(me);
        if op == Opcode::Mode {
            crate::control::cast::mode_of(g, o)
        } else {
            u32::from(crate::control::cast::share_of(g, o, i))
        }
    }

    /// `LOSE_GAME` (CR 104.3, 800.4a): the seat leaves, with the first
    /// batch of 800.4a's steps as rows of the op's batch
    /// (`control::leave::stage_first`). When they hold the whole departure
    /// and one seat or none is left, the game is over, the last one winning
    /// (CR 104.2a) or a draw (CR 104.4a); otherwise the batch sets the
    /// tail-owed bit, `control::step` runs the rest once the op's batch is
    /// done, and `GameOver` follows its last batch (#584). A seat already
    /// gone, or a game already over, is nothing.
    fn lose_game<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        s: u8,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let all = (1u32 << seats(g)) - 1;
        let (left, flags) = {
            let r = g.regions();
            let at = |i: usize| r.seat_fields.get(i).copied().unwrap_or(0);
            (u32::from(at(LEFT_AT)), at(FLAGS_AT))
        };
        let me = 1u32 << s;
        if flags & verify::GAME_OVER != 0 || left & me != 0 {
            return Ok(());
        }
        let rest = self
            .work
            .staged
            .get_mut(self.staged..)
            .ok_or(ExecError::Staging(pc))?;
        let (n, whole) =
            crate::control::leave::stage_first(g, d, &mut self.work.derive, me as u8, rest)
                .map_err(|_| ExecError::Staging(pc))?;
        self.staged += n;
        let over = crate::control::game::game_over_row((all & !left & !me) as u8);
        if let Some(ev) = over.filter(|_| whole) {
            self.stage(ev, pc)?;
        }
        Ok(())
    }
}

/// A `DamageDealt` row (03 catalogue, kind 25): `n` damage from `src` to
/// `to` (a seat below [`SEAT_LIMIT`], else an ObjRef), `combat` for combat
/// damage (CR 510.2, 903.10a). Combat damage proposes one batch of these,
/// one per source and recipient, through [`crate::act::act`] (07 "Damage");
/// `c` keeps 24 bits, so callers clamp `n`.
pub const fn damage(src: u32, to: u32, n: u32, combat: bool) -> Event {
    let n = if n > 0xFF_FFFF { 0xFF_FFFF } else { n };
    Event::new(K::DamageDealt, 0)
        .with_a(src)
        .with_b(to)
        .with_c(n)
        .with_flags(combat as u8)
}

/// An amount operand (damage, life, a count): read as i32, and a negative
/// amount is 0 (CR 107.1b).
fn amount(x: u32) -> u32 {
    (x as i32).max(0) as u32
}
