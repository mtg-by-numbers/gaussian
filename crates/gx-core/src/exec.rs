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

use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Xoshiro256};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

pub(crate) mod arith;
mod attach;
pub(crate) mod attraction;
pub(crate) mod choice;
mod codes;
pub(crate) mod copy_order;
pub(crate) mod copy_original;
mod copy_to;
pub(crate) mod counters;
mod damage;
mod discard;
pub mod each;
mod each_enchanted;
pub(crate) mod effect;
mod entry_mutant;
mod error;
pub(crate) mod faces;
mod follow;
mod library;
mod sticker;
pub(crate) use library::ScryState;
pub use library::aura_stays_unattached;
pub(crate) use library::put_flag;
pub(crate) use library::zones_head;
pub(crate) use library::{Onto, entering_barred};
mod mana;
mod mid_sba;
mod obj_ops;
pub(crate) mod party_size;
pub(crate) mod pay;
pub use pay::entry_key;
mod rand;
mod route;
pub(crate) use route::prepare::copy_rows as prepared_copy_rows;
pub(crate) use route::prepare::remake as remake_prepared_copy;
pub(crate) use route::{
    asked_before, chosen_by, crown_can_be_barred, entered_attacker, entered_blocker,
};
pub(crate) use route::{exiled_by, is_over, origin, origin_is_over, origin_mark};
mod seat_ops;
mod sets;
mod shield;
pub(crate) mod tally;
mod types;
mod votes;
mod zone_move;
mod zone_ops;
pub(crate) use choice::counter_kind::open as open_kinds;
use codes::zone_of;
pub use codes::{position, zone_code};
use counters::counters_on;
pub(crate) use counters::kinds_of;
pub use error::ExecError;
use error::derive_err;
pub(crate) use library::mill_asked;
use obj_ops::live_existing;
pub use seat_ops::{EACH_KIND_COUNTER, ENTERING_COUNTER, KINDS_OF_COUNTER};
pub use sets::{cast_flag, set_op};
pub(crate) use sets::{face_fits, face_value};
pub use types::{Context, Done, Regs, Routine, Work};
use zone_move::{exile_from, spares_indestructible};

/// Values below this in an `obj` operand are seats, not ObjRefs.
pub const SEAT_LIMIT: u32 = 0x1_0000;

/// A targets-run entry no target was written to (CR 601.2c): never a seat,
/// never a live object.
pub use gx_state::event::stack_word::UNCHOSEN;

/// Header byte of the `left` seat mask (13-seat-header.toml).
const LEFT_AT: usize = 4;
/// Header byte of `flags` (13-seat-header.toml; bit 1 `game_over`).
const FLAGS_AT: usize = 7;

/// One interpreter run: registers, context, pc and the open batch.
pub struct Exec<'w> {
    /// The register file.
    pub regs: Regs,
    /// The context slots.
    pub ctx: Context,
    /// The next op.
    pub pc: u16,
    /// Event batches the op at `pc` has emitted: set it before [`Exec::run`] to
    /// restart a suspended op past them; after an [`ExecError::Suspended`] it
    /// counts the suspended batch too, which `Replace` finishes (D4, W4-7).
    pub iter: u16,
    /// The op's word kept across a suspension (04-frame-resolve `aux`): a token
    /// creation's new object (F7); `DEAL_DAMAGE` needs none (07 "Damage").
    pub aux: u32,
    /// The byte offset of the `Resolve` frame's set tail, when the routine
    /// has set registers (02 "Set registers"; 04-frame-resolve-sets.toml).
    pub sets: Option<u16>,
    /// The timestamp the resolving activated or triggered ability took when it
    /// was put on the stack (CR 613.7e); a transform or convert of its own
    /// source since is ignored (CR 701.27g, 701.28f); `None` for a spell.
    pub since: Option<u32>,
    /// Event-group targets-pool handle of a resolving batch trigger (CR 603.2c).
    pub group: Option<u16>,
    /// The resolving stack object, 0 for none: `Opcode::Mode` reads its mode.
    pub(crate) stack_obj: u32,
    /// The running routine's id when it is not the stack object's own: a
    /// fused split spell's resolving half (CR 702.102d), or a non-stack mana
    /// ability (CR 605.3b, 605.4a), whose effect parts, delayed triggers and
    /// shields belong to that routine.
    pub(crate) explicit_routine: Option<u16>,
    /// Pre-captured Snow supertype of a mana ability's source (CR 107.4h,
    /// 205.4g, 113.7a), so `ADD_MANA` neither re-pulls `chars` after `{T}`
    /// nor loses the supertype after a self-sacrifice cost.
    pub(crate) source_snow: Option<bool>,
    /// What the source of a mana ability answered as its costs were paid (`mana::spent::answers`, CR 113.7a).
    pub(crate) source_from: Option<u8>,
    work: Work<'w>,
    staged: usize,
    payload: usize,
    create_floor: usize,
    open: bool,
    rng: Option<Xoshiro256>,
    batches: u32,
    /// The card the last `DRAW` drew and no replacement touched (CR 121.6c).
    drawn: Option<u32>,
    /// The `replace::result` bits of the last flushed batch.
    result: u8,
    /// Copies left without the objects paid for the original, the links pool full
    /// (`copy_to`); the caller adds them to `env.stalls`.
    pub(crate) unlinked: u32,
    /// The player a `CAST` with `cast_flag::BY` names, while it runs or stands stopped (CR 608.2g).
    pub(crate) caster: Option<u8>,
    /// The next flushed batch's entering objects lose all abilities as they enter (CR 614.12).
    arrival_no_abilities: bool,
    /// The batch the next flushed rows are more of (`move_rest`), `None` for a batch of their own.
    goes_on: Option<u16>,
    /// The staged rows hold a removal of counters that goes only with another event ([`counters::TIED`]).
    tied: bool,
    /// What the objects the next batches bring onto the battlefield attack as they enter (CR 508.4): a
    /// marker of `act::joins`, `Event::ZERO` for none. A run that waits for a choice drops it: the plain
    /// `ENTER_ATTACKING` that follows puts them onto the attack.
    arriving: Event,
}

/// An operand value: present, or read from a dead register (the op skips).
type Val = Option<u32>;

/// The game's seat count: the header's `n_seats` when set, else the layout's N.
pub(crate) fn seats<G: EmitStore + ?Sized>(g: &mut G) -> usize {
    let r = g.regions();
    let n = r.header.seat_fields[0] as usize;
    if (1..=r.n).contains(&n) { n } else { r.n }
}

/// The slot `v` names, if it is a live ObjRef (CR 400.7).
fn live<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<usize> {
    if v < SEAT_LIMIT {
        return None;
    }
    store::resolve(g.regions().slots, ObjRef::from_u32(v)).map(|s| s as usize)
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
            since: None,
            group: None,
            stack_obj: 0,
            explicit_routine: None,
            source_snow: None,
            source_from: None,
            work,
            staged: 0,
            payload: 0,
            create_floor: 0,
            open: false,
            rng: None,
            batches: 0,
            drawn: None,
            unlinked: 0,
            caster: None,
            result: 0,
            arrival_no_abilities: false,
            goes_on: None,
            tied: false,
            arriving: Event::ZERO,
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
        // The pc of the `ADD_EFFECT` that ends a batch the wrong engine opened.
        let mut auto_close = None;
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
            if self.becomes_opens(routine, ins.op, pc) {
                auto_close = Some(pc.wrapping_add(1));
            }
            // `DRAW`, `MANIFEST` and the turn enders resume as themselves (`route`).
            let r = if self.iter == 0 || route::resumes_itself(ins.op) {
                self.step::<J, L, G, C>(g, d, log, chance, routine, &ins, pc)
            } else if ins.op == Opcode::MoveSet {
                // The suspended batch is done; what is left of its event moves and its collect ends (02).
                self.move_rest::<J, L, G, C>(g, d, log, chance, &ins, pc)
                    .map(|()| None)
            } else {
                self.restart(g, chance, routine, &ins, pc)
            };
            let closing = auto_close == Some(pc) && r.is_ok();
            if closing {
                auto_close = None;
                self.open = false;
                self.unmade_watch(g);
            }
            let r = r.and_then(|done| {
                if done.is_none() && !self.open {
                    self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
                    if closing {
                        self.unmade_settle(g);
                    }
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
                // once the `Replace` frame finishes (D4).
                Err(
                    e @ (ExecError::Suspended { .. }
                    | ExecError::Cast { .. }
                    | ExecError::Legal { .. }
                    | ExecError::Order { .. }),
                ) => {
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
                let &v = self
                    .regs
                    .r
                    .get(usize::from(r))
                    .ok_or(ExecError::Operand { pc, op })?;
                (self.regs.dead & (1 << r) == 0).then_some(v)
            }
            Arg::Imm(v) => Some(v as u32),
            Arg::Const(k) => Some(
                *routine
                    .consts
                    .get(k as usize)
                    .ok_or(ExecError::Operand { pc, op })?,
            ),
            Arg::Ctx(c) => Some(
                *self
                    .ctx
                    .slots
                    .get(c as usize)
                    .ok_or(ExecError::Operand { pc, op })?,
            ),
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

    pub(crate) fn set(&mut self, dst: Arg, v: u32) {
        if let Arg::Reg(r) = dst
            && let Some(slot) = self.regs.r.get_mut(usize::from(r))
        {
            *slot = v;
            self.regs.dead &= !(1 << r);
        }
    }

    /// A seat operand: below the game's seat count.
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

    // Staging and flushing (`stage`, `flush`, `need_flush`) live in `follow.rs`.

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
        let source = self.ctx_of(Ctx::Source);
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
                self.create_floor = 0;
            }
            Opcode::BatchClose => {
                if !self.open {
                    return Err(ExecError::BatchNotOpen(pc));
                }
                self.open = false;
                if self.aux & !0xFFFF == arith::CHANCE_BATCH_TAG {
                    let mut obs =
                        arith::ChanceBatchObs::new(routine.consts, (self.aux & 0xFFFF) as usize);
                    let via = crate::act::shuffle::Via::new(chance);
                    self.flush_by::<J, L, G>(g, d, log, pc, Some(&via), &mut obs)?;
                    self.aux = 0;
                    obs.write_regs(&mut self.regs);
                } else {
                    self.unmade_watch(g);
                    self.arrival_no_abilities = self.arrival_removes_abilities(g, routine);
                    self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
                    self.unmade_settle(g);
                }
            }
            // ---------------- register and amount arithmetic (CR 107.1)
            Opcode::Load => match v(b)? {
                Some(x) => self.set(a, x),
                None => {
                    if let (Arg::Reg(dst), Arg::Reg(src)) = (a, b)
                        && let Some(&raw) = self.regs.r.get(usize::from(src))
                        && let Some(slot) = self.regs.r.get_mut(usize::from(dst))
                    {
                        *slot = raw;
                    }
                    self.kill(a);
                }
            },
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
            | Opcode::Le => self.arith_op(routine, op, [a, b, c], pc)?,
            // ---------------- queries over folded state
            Opcode::CountCounters => self.count_counters(g, routine, ins, pc)?,
            Opcode::Mode | Opcode::TargetShare => {
                let v = self.choice_word(g, ins.op, Self::imm(b) as usize);
                self.set(a, v);
            }
            Opcode::GetTally => self.get_tally(g, routine, ins, pc)?,
            // ---------------- zone moves (CR 400, 701)
            Opcode::Move => {
                if !self.sacrifice_rechecked(g, d, routine, ins, pc)?
                    && let Some((obj, shuffle)) = self.move_stage(g, routine, ins, pc)?
                {
                    if let Some(owner) = shuffle {
                        self.flush::<J, L, G>(g, d, log, pc)?;
                        self.shuffle(g, chance, owner, pc)?;
                    }
                    self.moved_via::<J, L, G, C>(g, d, log, (a, obj), (pc, chance))?;
                }
            }
            // CR 701.9: a player discards (`discard`; the discard family's).
            Opcode::Discard if matches!(v(a), Ok(Some(x)) if x < SEAT_LIMIT) => {
                self.discard_step(g, d, chance, routine, ins, pc)?
            }
            Opcode::Destroy | Opcode::Sacrifice | Opcode::Exile | Opcode::Discard => {
                let Some(si) = (if op == Opcode::Exile {
                    self.find_for_action(g, get!(a))
                } else {
                    live_existing(g, get!(a))
                }) else {
                    return Ok(None);
                };
                let n = g.regions().n;
                let Some(&s) = g.regions().slots.get(si) else {
                    return Ok(None);
                };
                let (inc, zn, owner) = (s.incarnation, s.zone, usize::from(s.owner()));
                // CR 701.21a: the sacrificing seat must control the permanent,
                // by layer 2 (`chars`, D12).
                let ctl = if op == Opcode::Sacrifice {
                    self.work
                        .derive
                        .pull(&*g, d, gx_view::derive::ViewId::Chars)
                        .map_err(derive_err(pc))?;
                    gx_view::chars::get(&d.view(), si).map_or(u8::MAX, |e| e.controller())
                } else {
                    0
                };
                let (from_ok, to, cause) = match op {
                    // CR 701.8a, 701.21a: only a permanent is destroyed or sacrificed.
                    Opcode::Destroy => (
                        zn == zone::battlefield(n) && !token_spared(g, si),
                        zone::graveyard(owner),
                        Cause::Destroy,
                    ),
                    // CR 701.21a: a seat sacrifices only a permanent it
                    // controls; the sacrificing seat is `ctx.controller` (F12).
                    Opcode::Sacrifice => (
                        zn == zone::battlefield(n)
                            && u32::from(ctl) == self.ctx_of(Ctx::Controller),
                        zone::graveyard(owner),
                        Cause::Sacrifice,
                    ),
                    // CR 701.9a: a discarded card leaves its owner's hand.
                    Opcode::Discard => (
                        zn == zone::hand(owner) && !zone::no_card(&s, n),
                        zone::graveyard(owner),
                        Cause::Discard,
                    ),
                    _ => (exile_from(zn, n), zone::exile(n), Cause::Exile), // CR 406.7
                };
                // CR 702.12b: an indestructible permanent is not destroyed.
                // CR 702.26b: phased-out permanents were already excluded by
                // `live_existing` / `find_for_action`.
                let from_ok =
                    from_ok && !(spares_indestructible(op) && self.indestructible(g, d, si, pc)?);
                if from_ok {
                    let obj = ObjRef {
                        slot: si as u16,
                        incarnation: inc,
                    };
                    self.stage(
                        Event::zone_move(0, obj.to_u32(), pack_dest(to, Pos::Top), cause),
                        pc,
                    )?;
                    self.moved_via::<J, L, G, C>(g, d, log, (a, obj), (pc, chance))?;
                }
            }
            // CR 701.6a, 113.7, 702.34a: `counter_op`.
            Opcode::Counter => {
                self.counter_op::<J, L, G, C>(g, d, log, chance, (get!(a), a, b), pc)?
            }
            Opcode::Mill => {
                // CR 701.17a: the top N cards, one batch; fewer when the library is short (701.17b).
                let s = Self::seat(g, get!(a), pc, op)?;
                let count = amount(get!(b)) as usize; // CR 107.1b: a negative count mills nothing (F18)
                self.mill(g, s as usize, count, pc)?;
            }
            Opcode::Draw => {
                self.draw::<J, L, G>(g, d, log, routine, ins, pc)?;
                // CR 104.1: a win in place of a draw ends the game, and the routine.
                if !self.open && Self::game_over(g) {
                    return Ok(Some(0));
                }
            }
            Opcode::Drawn => self.drawn_op(ins),
            Opcode::Shuffle => self.shuffle_op(g, d, chance, routine, ins, pc)?,
            // ---------------- mana (CR 106.4)
            Opcode::AddMana => self.add_mana(g, d, routine, ins, pc)?,
            // ---------------- status (CR 701.26)
            Opcode::Tap | Opcode::Untap => self.tap_untap(g, routine, ins, pc)?,
            // ---------------- counters (CR 122)
            Opcode::AddCounters | Opcode::RemoveCounters => self.counters(g, routine, ins, pc)?,
            Opcode::MoveCounters => self.move_counters(g, routine, ins, pc)?,
            // ---------------- life (CR 119)
            Opcode::GainLife | Opcode::LoseLife | Opcode::PayLife => {
                let s = Self::seat(g, get!(a), pc, op)?;
                let n = amount(get!(b)) as i32;
                if n <= 0 || each::left(g, s) {
                    return Ok(None);
                }
                if op == Opcode::PayLife
                    && g.regions()
                        .seats
                        .get(s as usize)
                        .is_none_or(|st| st.life < n)
                {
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
                // CR 119.5, 800.4i (`exec/game_end.rs`).
                let s = Self::seat(g, get!(a), pc, op)?;
                self.set_life(g, s, get!(b), source, pc)?;
            }
            Opcode::ExchangeLife => {
                // CR 701.12a with 119.5, 119.7, 119.8 (`exec/game_end.rs`).
                if c != Arg::None {
                    self.exchange_life_for(g, d, routine, ins, pc)?;
                    return Ok(None);
                }
                let (x, y) = (
                    Self::seat(g, get!(a), pc, op)?,
                    Self::seat(g, get!(b), pc, op)?,
                );
                self.exchange_life(g, d, [x, y], source, pc)?;
            }
            // ---------------- damage marking (CR 120.3, 120.4a)
            Opcode::DealDamage | Opcode::DealDamageUnpreventable | Opcode::DealDamageExcess => {
                return self.damage_step(g, d, routine, ins, pc);
            }
            Opcode::RemoveDamage => self.remove_damage(g, routine, ins, pc)?,
            // ---------------- coins and dice (CR 705, 706)
            Opcode::Flip | Opcode::Roll => {
                self.dice_op::<J, L, G, C>((g, d, log, chance), routine, (op, [a, b, c], pc))?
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
            // CR 701.24a: a member of a shuffled pile, drawn (`sets::random`).
            Opcode::ForEachIn if Self::imm(ins.args[1]) & gx_prog::op::RANDOM_ORDER != 0 => {
                self.take_at_random::<J, L, G, C>(g, d, log, chance, ins, pc)?
            }
            Opcode::ForEachIn
            | Opcode::Next
            | Opcode::CountSet
            | Opcode::InSet
            | Opcode::SetAdd
            | Opcode::SetOp
            | Opcode::Cast => self.set_step::<J, L, G>(g, d, log, routine, ins, pc)?,
            // CR 111, 707, 708, 712: tokens, copies and faces (`faces`).
            Opcode::CreateToken
            | Opcode::CreateTokenCopy
            | Opcode::CreateTokenCopyTapped
            | Opcode::CreateTokenCopyExcept
            | Opcode::CreateTokenSized
            | Opcode::CopyStackObject
            | Opcode::ChangeTargets
            | Opcode::MustChangeTarget
            | Opcode::TurnFaceUp
            | Opcode::SetFace => self.face_step::<J, L, G>(g, d, log, routine, ins, pc)?,
            // CR 701.3: attach and unattach (`attach`).
            Opcode::AttachTo | Opcode::Unattach => self.attach_step(g, d, routine, ins, pc)?,
            Opcode::OrderCopies => self.copy_order(routine, ins, pc)?,
            Opcode::CopyStackObjectSame
            | Opcode::CopyStackObjectTo
            | Opcode::CopyStackObjectFor
            | Opcode::CopyStackObjectExcept => {
                self.copy_stack::<J, L, G>(g, d, log, routine, ins, pc)?
            }
            // CR 608.2c, 608.2d: a test or a choice inside a resolution
            // (`choice`; the flow family's).
            Opcode::Test | Opcode::ChooseMay => self.choice_step(g, d, routine, ins, pc)?,
            // CR 701.23, 701.22: library instructions (`library`).
            Opcode::Search
            | Opcode::Scry
            | Opcode::Surveil
            | Opcode::PutOntoBattlefield
            | Opcode::PutAttached => self.library_step::<J, L, G>(g, d, log, routine, ins, pc)?,
            // CR 611.2, 614.1: continuous effect or created shield (`effect`).
            Opcode::AddEffect | Opcode::Shield => self.effect_step(g, d, routine, ins, pc)?,
            // CR 118.1: a payment an instruction makes (`pay`; the pay family's).
            Opcode::PayCost => self.pay_step(g, d, routine, ins, pc)?,
            // Any op no arm names: its family's (`route`), else `mana`'s.
            _ => {
                return self.family_step::<J, _, _, _>(
                    g,
                    d,
                    log,
                    chance,
                    route::at(routine, ins, pc),
                );
            }
        }
        Ok(None)
    }

    /// `COUNT_COUNTERS` (CR 122.1): the counters of one kind on an object or a seat.
    #[inline]
    fn count_counters<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (op, [a, b, c]) = (ins.op, ins.args);
        let Some(o) = self.val(routine, b, pc, op)? else {
            self.kill(a);
            return Ok(());
        };
        let id = Self::imm(c);
        if id > 0xff {
            return Err(ExecError::Operand { pc, op });
        }
        // CR 122.1: a kind a register names; with none there, there are none of it.
        let Some(id) = self.counter_named(routine, id, (pc, op))? else {
            self.set(a, 0);
            return Ok(());
        };
        let n = if o < SEAT_LIMIT {
            let s = Self::seat(g, o, pc, op)? as usize;
            counters::seat_counter(g, s, id as u8)
        } else {
            // CR 107.2: an object that no longer exists has no counters;
            // CR 608.2h: its ability reads the count it last had, from
            // the last-known row it holds (zero when it holds none).
            match self.here(g, o) {
                Some(si) if gx_state::mutant::on("mana-amount-counters-fixed-at-one") => {
                    counters_on(g, si, id as u8).min(1)
                }
                Some(si) => counters_on(g, si, id as u8),
                None => {
                    crate::act::held_lki_counters(g, self.group, o, id as u8).unwrap_or_else(|| {
                        u32::from(gx_state::mutant::on("undetermined-count-is-one"))
                    })
                }
            }
        };
        self.set(a, n);
        Ok(())
    }

    /// `GET_TALLY`: what a seat did this turn, by its tally.
    #[inline]
    fn get_tally<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (op, [a, b, c]) = (ins.op, ins.args);
        let Some(raw) = self.val(routine, b, pc, op)? else {
            self.kill(a);
            return Ok(());
        };
        // A sum of damage is the permanent's, every other tally a player's.
        let sum = raw >= SEAT_LIMIT
            && gx_prog::spell::tally::sum_of(self.work.derive.prog.history_watches(), Self::imm(c))
                .is_some();
        let s = match sum {
            true => raw as usize,
            false => Self::seat(g, raw, pc, op)? as usize,
        };
        gx_prog::spell::tally::assert_read(self.work.derive.prog.tally_reads(), Self::imm(c));
        let source = self.ctx_of(gx_prog::op::Ctx::Source);
        let n = tally::read_for(g, self.work.derive.prog, (s, Self::imm(c)), source)
            .ok_or(ExecError::Operand { pc, op })?;
        self.set(a, n);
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

/// [`damage`] that can't be prevented (CR 615.12): the row carries
/// `DEALT_UNPREVENTABLE`.
pub const fn damage_unpreventable(src: u32, to: u32, n: u32) -> Event {
    let ev = damage(src, to, n, false);
    ev.with_flags(ev.flags() | gx_state::event::emit::DEALT_UNPREVENTABLE)
}

/// An amount operand (damage, life, a count): read as i32, and a negative
/// amount is 0 (CR 107.1b).
pub(crate) fn amount(x: u32) -> u32 {
    (x as i32).max(0) as u32
}

/// Engine point (CR 111.6): wrong, a destroy passes over a token, as if a
/// token were not a permanent that effects on permanents affect.
fn token_spared<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> bool {
    gx_state::mutant::on("token-not-destroyed")
        && g.regions()
            .slots
            .get(si)
            .is_some_and(|s| s.status & zone::status::TOKEN != 0)
}
