//! `gx-core::exec` tests and choices inside a resolution (CR 608.2c,
//! 608.2d): the ops `TEST dst, filter, obj` and `CHOOSE_MAY dst, seat`, and
//! where a choice an op asks for ([`ExecError::Choose`]) goes.
//!
//! - `TEST dst, filter, obj`: 1 when the object passes the filter (the
//!   routine's constant pool, as `COUNT` reads it) on its `chars` entry for
//!   the ability's controller and source, else 0. A dead register (an
//!   illegal target), a player, a gone object (CR 608.2b) or a phased-out
//!   one (702.26b) gives 0.
//! - `CHOOSE_MAY dst, seat`: zeroes `dst` and stops the run with
//!   [`ExecError::Choose`] of kind `FLOW` (one pick, yes or no) at the op
//!   after it. The `Resolve` frame ([`resolve`], `flow_resolve`) suspends
//!   there with the registers and pushes a `FLOW` `Choose` frame whose
//!   answer lands in `dst` (`control::choose::flow`): 1 yes, 0 no; a seat
//!   that left first leaves it 0 (CR 608.2d, 800.4a). It refuses inside an
//!   open batch, which a suspension would split (D4).
//!
//! A `Choose` that reaches the `Resolve` frame ([`resolve`]) or a mana
//! ability's activation ([`activate`]) goes to the handler of its kind's
//! family (`control::choose::kind::{FLOW, LIBRARY, MODAL}`): one function
//! per family and site, so no two families write the same arm. A "you
//! may" inside a mana ability is not built (today's refusal). Every other
//! error maps as it did before.
//!
//! Cost: none when absent; these ops run only when a routine names them,
//! and the routing runs only on a run's error path. `TEST` is one `chars`
//! pull and one filter test; `CHOOSE_MAY` one frame push and one decision.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::derive::{Buffer, Source, ViewId};

use super::{Exec, ExecError, Regs, Routine, SEAT_LIMIT, derive_err, live};
use crate::control::choose::{ALL_SEATS, APNAP, kind};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

mod name;
mod objs;
pub mod option;

impl Exec<'_> {
    /// Runs `TEST` or `CHOOSE_MAY`.
    pub(super) fn choice_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        match op {
            Opcode::Test => {
                let k = usize::from(Self::imm(b));
                let f = routine
                    .consts
                    .get(k..)
                    .and_then(pf::Filter::decode)
                    .ok_or(ExecError::Operand { pc, op })?;
                // A dead register (CR 608.2b) reads as no object.
                let o = self.val(routine, c, pc, op)?.unwrap_or(0);
                let yes = self.passes(g, d, &f, o, pc)?;
                self.set(a, u32::from(yes));
            }
            Opcode::ChooseMay => {
                let Arg::Reg(reg) = a else {
                    return Err(ExecError::Operand { pc, op });
                };
                // A suspension inside an open batch would split it (D4).
                if self.open {
                    return Err(ExecError::BatchNested(pc));
                }
                let s = self
                    .val(routine, b, pc, op)?
                    .ok_or(ExecError::Operand { pc, op })?;
                let seat = Self::seat(g, s, pc, op)?;
                // No answer yet is "no": a seat that leaves first declines.
                self.set(a, 0);
                return Err(ExecError::Choose {
                    pc: pc.wrapping_add(1),
                    kind: kind::FLOW,
                    seat,
                    min: 1,
                    max: 1,
                    reg,
                });
            }
            Opcode::ChooseValue => self.choose_value_step(g, routine, ins, pc)?,
            other => return Err(ExecError::Unsupported(other)),
        }
        Ok(())
    }

    /// Runs `CHOOSE_OBJ` (CR 608.2b, 101.4, 701.21) or `CHOOSE_HAND`
    /// (CR 608.2d, 400.3): when the player operand reads from a dead register
    /// (an illegal target), clears set register `reg` and skips without
    /// suspending.
    pub(super) fn choose_obj_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let from_hand = op == Opcode::ChooseHand;
        let [a, _, c] = ins.args;
        let Arg::Reg(reg) = a else {
            return Err(ExecError::Operand { pc, op });
        };
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            self.clear_set::<J, L, G>(g, d, log, reg, pc)?;
            return Ok(());
        };
        // A hand choice is one seat's own cards, never an APNAP round. The
        // seat operand's count word (gx-compile `put_from_hand`): `n` in bits
        // 8-12, "up to" in bit 13, the graveyard in bit 14; a word of 0 is
        // one card "you may" choose or not, "up to" alone any number
        // (CR 608.2d). A chooser with fewer
        // candidates than `n` picks them all (CR 609.3).
        if from_hand {
            let word = s >> 8;
            let seat = Self::seat(g, s & 0xFF, pc, op)?;
            let n = (word & 0x1F) as u8;
            let (min, max) = match (n, word & 0x20 != 0) {
                // "Up to" with no count is any number of the candidates.
                (0, true) => (0, u8::MAX),
                (0, false) => (0, 1),
                (n, true) => (0, n),
                (n, false) => (n, n),
            };
            let zone = if word & 0x80 != 0 {
                kind::SET_ZONE
            } else if word & 0x40 != 0 {
                kind::GRAVE_ZONE
            } else {
                kind::HAND_ZONE
            };
            return Err(ExecError::Choose {
                pc: pc.wrapping_add(1),
                kind: kind::OBJECT | zone,
                seat,
                min,
                max,
                reg,
            });
        }
        // The seat operand packs the pick count in its high byte (the
        // convention `GET` uses for pips): low byte = the seat or
        // `ALL_SEATS`, high byte `n` = each chooser picks `n` permanents (0 or
        // 1 is one pick). A chooser with fewer candidates picks all it can
        // (CR 701.21a, 101.3, 101.4).
        let n = ((s >> 8) as u8).max(1);
        let s = s & 0xFF;
        // `ALL_SEATS`: every live seat chooses, the active seat
        // first (CR 101.4); else the one seat named.
        let all = s == ALL_SEATS;
        let seat = if all {
            {
                let active = self
                    .ctx
                    .slots
                    .get(Slot::Active as usize)
                    .copied()
                    .unwrap_or(0);
                Self::seat(g, active, pc, op)?
            }
        } else {
            Self::seat(g, s, pc, op)?
        };
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::OBJECT | if all { APNAP } else { 0 },
            seat,
            min: n,
            max: n,
            reg,
        })
    }

    /// Whether object `o` exists now (CR 400.7), is phased in (702.26b), or
    /// has held last-known information (CR 608.2h), and passes `f` for the
    /// ability's controller and source; a player or a gone object without held
    /// LKI does not (608.2b).
    fn passes<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &pf::Filter,
        o: u32,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        if o < SEAT_LIMIT {
            return Ok(false);
        }
        let slot = |k: Slot| self.ctx.slots.get(k as usize).copied().unwrap_or(0);
        let source = slot(Slot::Source);
        let mut cx = FilterCx {
            controller: slot(Slot::Controller) as u8,
            source,
            attached: if f.reads_attached() {
                crate::trigger::attached_of(g.regions().slots, source)
            } else {
                0
            },
            source_card: if f.reads_source_card() {
                crate::act::lki::source_card_for_resolving(g, source)
            } else {
                0
            },
            protector: crate::chosen::protector_cx(g, f, source),
            // CR 510.2: the source's damage seats, read only for the history atom.
            mark: crate::target::mark_of(g, f, source),
            // CR 107.3a: the X the spell or ability announced.
            x: gx_prog::filter::x_i16(slot(Slot::X)),
            ..FilterCx::default()
        };
        // CR 607.2, 608.2d: the choice made as it resolves, else the ability's
        // source's own, read only for an atom that asks for it.
        crate::chosen::fill_resolving(g, f, &mut cx, self.stack_obj);
        // CR 608.2h: the values the routine computed before this op.
        crate::filter_cx::regs::fill(&mut cx, f, &self.regs.r, self.regs.dead);
        // CR 608.2b, 115.3: the targets the resolving object holds.
        crate::filter_cx::targets::fill_resolving(g, f, &mut cx, self.stack_obj);
        if let Some(si) = live(g, o) {
            if g.regions()
                .slots
                .get(si)
                .is_none_or(|s| s.status & status::PHASED_OUT != 0)
            {
                return Ok(false);
            }
            self.work
                .derive
                .pull(&*g, d, ViewId::Chars)
                .map_err(derive_err(pc))?;
            let prog = self.work.derive.prog;
            let v = d.view();
            return Ok(gx_view::chars::get(&v, si).is_some_and(|e| {
                let r = g.regions();
                let mut c = gx_view::chars::candidate(prog, &e, o, f, r.slots.get(si));
                // CR 122.1: the count of counters on the live object.
                gx_view::chars::fill_counters(&mut c, f, r.counter_spill, r.slots.get(si));
                gx_view::chars::fill_printed(&mut c, f, prog, r.slots.get(si)); // CR 702.29b
                pf::test(f, &c, &cx)
            }));
        }
        let Some(e) = crate::act::held_lki(g, self.group, o) else {
            return Ok(false);
        };
        let prog = self.work.derive.prog;
        let slot = crate::act::lki_card_slot(g.regions().slots, &e, o);
        Ok(pf::test(
            f,
            &gx_view::chars::candidate(prog, &e, o, f, slot),
            &cx,
        ))
    }

    /// `MODE` (CR 601.2b: the mode word, a bit per chosen mode) or
    /// `TARGET_SHARE` of target `i` (601.2d) of the resolving object,
    /// `ctx.self`; 0 for a stale object or one with no choice run (02 "Op
    /// catalogue").
    pub(super) fn choice_word<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        op: Opcode,
        i: usize,
    ) -> u32 {
        // CR 603.3c, 700.2a: the resolving stack object holds the choice run —
        // for a triggered ability `ctx.source` is its permanent on the
        // battlefield, which is not the object the mode word sits on. A direct
        // `Exec` run that names no object (`stack_obj == 0`) reads the source.
        let me = if self.stack_obj != 0 {
            self.stack_obj
        } else {
            self.ctx_of(Slot::Source)
        };
        if me < SEAT_LIMIT || live(g, me).is_none() {
            return 0;
        }
        let o = ObjRef::from_u32(me);
        if op == Opcode::Mode {
            crate::control::cast::mode_of(g, o)
        } else {
            // Mutant `divided-shares-swapped`: the neighbour target's share.
            let i = if gx_state::mutant::on("divided-shares-swapped") {
                i ^ 1
            } else {
                i
            };
            u32::from(crate::control::cast::share_of(g, o, i))
        }
    }
}

/// The `Resolve` frame's run stopped with `e` (`control::resolve`): a
/// `Choose` goes to its family's handler, any other error maps as before.
/// `regs` and `kept` (`[iter, aux]`) are what a suspension saves; `last`
/// is the pc an error names.
pub(crate) fn resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    match e {
        // A `HAND` choice (the discard instruction's, CR 701.9b) suspends
        // the frame the same way; its picks are delivered as discard rows.
        ExecError::Choose {
            kind: kind::FLOW | kind::HAND,
            ..
        } => flow_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::LIBRARY,
            ..
        } => library_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::MODAL, ..
        } => modal_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose { kind: k, .. } if k & 0x0f == kind::OBJECT => {
            objs::object_resolve(cx, f, e, regs, kept, last)
        }
        ExecError::Choose {
            kind: kind::SET, ..
        } => set_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::PAY, ..
        } => super::pay::pay_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::NAME | kind::TYPE,
            ..
        } => name::name_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::OPTION, ..
        } => option::option_resolve(cx, f, e, regs, kept, last),
        _ => Err(exec_error(e, last)),
    }
}

/// A mana ability's routine stopped with `e` at `pc` (`control::activate`):
/// a `Choose` goes to its family's handler, any other error maps as before.
pub(crate) fn activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    match e {
        ExecError::Choose {
            kind: kind::FLOW, ..
        } => flow_activate(cx, f, e, pc),
        ExecError::Choose {
            kind: kind::LIBRARY,
            ..
        } => library_activate(cx, f, e, pc),
        ExecError::Choose {
            kind: kind::MODAL, ..
        } => modal_activate(cx, f, e, pc),
        ExecError::Choose {
            kind: kind::PAY, ..
        } => super::pay::pay_activate(cx, f, e, pc),
        _ => Err(exec_error(e, pc)),
    }
}

// ---------------------------------------------------------------- flow

/// The flow family's choice in a resolution ("you may", CR 608.2d): the
/// `Resolve` frame suspends at the op after `CHOOSE_MAY` with its
/// registers, and a `FLOW` `Choose` frame above it asks the seat; its
/// answer goes into register `reg` of this frame (`choose::flow::deliver`)
/// and the routine runs on from there.
fn flow_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        kind,
        seat,
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    // A `HAND` choice with a `reg` is an each-player discard: every seat
    // chooses in APNAP order from `seat` (CR 101.4).
    let spec = crate::control::choose::Spec {
        kind,
        seat,
        min,
        max,
        apnap: kind == crate::control::choose::kind::HAND && reg != 0,
        dest: f.at,
        reg,
    };
    crate::control::choose::push(cx, &spec)?;
    Ok(Flow::Continue)
}

/// The flow family's choice in a mana ability's activation: today's refusal.
fn flow_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}

// ---------------------------------------------------------------- library

/// The library family's choice in a resolution (a search's finds, CR
/// 701.23; a scry's or surveil's cards, CR 701.22, 701.25; `exec::library`):
/// the `Resolve` frame suspends at the op after `SEARCH` (at the `SCRY` or
/// `SURVEIL` itself, which restarts), the set
/// register `reg` is emptied, and a `LIBRARY` `Choose` frame above it asks
/// the searcher to pick among the cards of its library that pass the
/// search's filter (`choose::library::begin`). The `SEARCH` op, at `last`,
/// names the filter in the routine's constants; the picks go into set
/// register `reg` and the routine runs on from there.
fn library_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        kind,
        seat,
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    // What the choice offers: a search's cards that pass the filter its op
    // names, or a scry's or surveil's top cards still to place (the op's
    // own state, kept in `aux`).
    let (filter, mask, source, ctl, within) = match posed_op(cx, f, last) {
        Some(op @ (Opcode::Scry | Opcode::Surveil)) => {
            let st = crate::exec::library::ScryState::decode(kept[1] as u32);
            let mask = if st.ordering {
                st.pending(op == Opcode::Surveil).unwrap_or(0)
            } else {
                st.full()
            };
            (None, mask, 0, 0, None)
        }
        // CR 701.62a: manifest dread offers the top two cards of the library.
        Some(Opcode::Manifest) => (None, 0b11, 0, 0, None),
        _ => {
            let Some((filter, source, ctl, x)) = posed_filter(cx, f, last, Opcode::Search) else {
                return Err(exec_error(e, last));
            };
            let Ok(within) = look_set(cx, f, last, regs) else {
                return Err(exec_error(e, last));
            };
            (Some((filter, x)), 0, source, ctl, within)
        }
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    let spec = crate::control::choose::Spec {
        kind,
        seat,
        min,
        max,
        apnap: false,
        dest: f.at,
        reg,
    };
    let frame = crate::control::choose::push(cx, &spec)?;
    crate::control::resolve::put_set(cx, f.at, reg, None)?;
    if let Some((filter, x)) = filter {
        let mut fcx = FilterCx {
            controller: ctl,
            source,
            attached: if filter.reads_attached() {
                crate::trigger::attached_of(cx.g.regions().slots, source)
            } else {
                0
            },
            source_card: if filter.reads_source_card() {
                crate::act::lki::source_card_for_resolving(cx.g, source)
            } else {
                0
            },
            protector: crate::chosen::protector_cx(cx.g, &filter, source),
            // CR 510.2: the source's damage seats, read only for the history atom.
            mark: crate::target::mark_of(cx.g, &filter, source),
            // CR 107.3a: the X the resolving spell or ability announced.
            x,
            ..FilterCx::default()
        };
        // CR 607.2: the ability's source's own choice, read only for an atom
        // that asks for it.
        if filter.reads_chosen() {
            crate::chosen::fill_cx(cx.g, &mut fcx);
        }
        crate::control::choose::library::begin(cx, frame, seat, &filter, &fcx, within)?;
    } else {
        crate::control::choose::library::begin_top(cx, frame, seat, mask)?;
    }
    Ok(Flow::Continue)
}

/// The opcode of the instruction at `last` of the `Resolve` frame `f`'s routine.
fn posed_op<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
) -> Option<Opcode> {
    posed_instr(cx, f, last).map(|i| i.op)
}

/// For a look's choice (`SEARCH` with `exec::library::SEARCH_LOOK` in its
/// counts register, CR 701.20e), the frame byte offset of the `Resolve`
/// frame `f`'s set register `LOOK_SET`, whose cards it offers; `None` for a
/// search. A look in a frame with no such register is malformed (`Err`).
fn look_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    regs: &Regs,
) -> Result<Option<usize>, ()> {
    use crate::exec::library::{LOOK_SET, SEARCH_LOOK};
    use gx_state::event::emit::set_tail;
    use gx_state::store::d04_control_stack::FrameResolve;
    let Some(Instr {
        op: Opcode::Search,
        args: [Arg::Reg(k), _, _],
    }) = posed_instr(cx, f, last)
    else {
        return Ok(None);
    };
    if regs
        .r
        .get(usize::from(k))
        .is_none_or(|&c| c & SEARCH_LOOK == 0)
    {
        return Ok(None);
    }
    let tail = usize::from(f.at) + FrameResolve::SIZE;
    if cx.read(tail + set_tail::K, 1) <= u64::from(LOOK_SET) {
        return Err(());
    }
    let len = cx.g.regions().slots.len() / 8;
    Ok(Some(tail + set_tail::SETS + usize::from(LOOK_SET) * len))
}

/// The instruction at `last` of the `Resolve` frame `f`'s routine.
fn posed_instr<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
) -> Option<Instr> {
    use gx_state::store::d04_control_stack::FrameResolve;
    let at = usize::from(f.at);
    let o = ObjRef::from_u32(cx.read(at + core::mem::offset_of!(FrameResolve, obj), 4) as u32);
    let prog = cx.env.derive.prog;
    let fl = cx.read(at + core::mem::offset_of!(FrameResolve, flags), 1) as u8;
    let r = cx.g.regions();
    let si = gx_state::store::resolve(r.slots, o)?;
    let s = r.slots.get(usize::from(si))?;
    let spell = crate::control::resolve::fused::effect_in(prog, s, fl)?;
    let word = spell.ops.get(usize::from(last))?;
    gx_prog::op::Instr::decode(*word).ok()
}

/// The filter the instruction `op` at `last` of the `Resolve` frame `f`'s
/// routine names, with the ability's source (a spell is its own source, an
/// ability's is its source: CR 113.7a) and controller.
fn posed_filter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    op: Opcode,
) -> Option<(pf::Filter, u32, u8, i16)> {
    use gx_state::store::d04_control_stack::FrameResolve;
    let at = usize::from(f.at);
    let o = ObjRef::from_u32(cx.read(at + core::mem::offset_of!(FrameResolve, obj), 4) as u32);
    let ctl = cx.read(at + core::mem::offset_of!(FrameResolve, ctl), 1) as u8;
    let prog = cx.env.derive.prog;
    let fl = cx.read(at + core::mem::offset_of!(FrameResolve, flags), 1) as u8;
    let found = {
        let r = cx.g.regions();
        gx_state::store::resolve(r.slots, o)
            .and_then(|si| r.slots.get(usize::from(si)))
            .map(|s| {
                (
                    crate::control::resolve::fused::effect_in(prog, s, fl),
                    s.stack_source,
                )
            })
    };
    let x = {
        let n = cx.layout_seats();
        crate::target::stack_x(cx.g.regions().slots, n, o.to_u32())
    };
    let (Some(spell), src) = found? else {
        return None;
    };
    let ins = spell
        .ops
        .get(usize::from(last))
        .and_then(|x| gx_prog::op::Instr::decode(*x).ok());
    let Some(Instr {
        op: found_op,
        args: [_, Arg::Imm(k), _],
    }) = ins
    else {
        return None;
    };
    if found_op != op {
        return None;
    }
    let filter = spell
        .consts
        .get(usize::from(k)..)
        .and_then(pf::Filter::decode)?;
    let source = if src != 0 { src } else { o.to_u32() };
    Some((filter, source, ctl, x))
}

// ---------------------------------------------------------------- object

/// The set family's choice in a resolution (`CAST` with `ONE`, CR 608.2g):
/// the `Resolve` frame suspends at the `CAST` op itself, since the op runs
/// again once the pick lands, and a `SET` `Choose` frame above it offers the
/// castable candidates the op left in set register `reg` (`choose::set`).
/// The delivery replaces that register, so the re-run casts exactly the
/// picked card; the register is left alone here.
fn set_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        kind,
        seat,
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    let spec = crate::control::choose::Spec {
        kind: kind & !crate::control::choose::APNAP,
        seat,
        min,
        max,
        apnap: false,
        dest: f.at,
        reg,
    };
    let frame = crate::control::choose::push(cx, &spec)?;
    crate::control::choose::set::begin(cx, frame, f.at, reg)?;
    Ok(Flow::Continue)
}

/// The library family's choice in a mana ability's activation: today's
/// refusal.
fn library_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}

// ---------------------------------------------------------------- modal

/// The modal family's choice in a resolution (a mode, CR 700.2a): today's
/// refusal.
fn modal_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f, regs, kept);
    Err(exec_error(e, last))
}

/// The modal family's choice in a mana ability's activation: today's
/// refusal.
fn modal_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}
