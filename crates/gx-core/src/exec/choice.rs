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
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode, choose_hand};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, Source, ViewId};

use super::{Exec, ExecError, Regs, Routine, SEAT_LIMIT, derive_err, live};
use crate::control::choose::{ALL_SEATS, APNAP, kind};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

pub(crate) mod counter_kind;
mod library;
pub(crate) use forbidden::{leave_out, sift};
pub(in crate::exec) use library::posed_instr;
pub(crate) use library::{posed_choice, posed_filter, set_filled, set_source};
mod barred;
mod forbidden;
pub(crate) use forbidden::own_pick_later;
mod gone;
mod name;
mod objs;
pub(crate) use objs::{
    Pose, hand_bounds, mixed_bounds, mixed_flag, mixed_owner_mode, obj_bounds, pose_mixed,
    pose_object,
};
pub mod option;
mod random;
mod random_among;

impl Exec<'_> {
    /// Whether `CHOOSE_MAY` at `pc` guards a `DRAW` from an empty library:
    /// the first `DRAW` of the next ops, its seat set by a `LOAD` just before.
    fn guards_empty_draw<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
        pc: u16,
    ) -> bool {
        let op = |k: usize| Instr::decode(*routine.ops.get(usize::from(pc) + k)?).ok();
        let Some((k, d)) =
            (1..5).find_map(|k| op(k).filter(|i| i.op == Opcode::Draw).map(|i| (k, i)))
        else {
            return false;
        };
        let seat = match op(k - 1).filter(|l| l.op == Opcode::Load && l.args[0] == d.args[0]) {
            Some(l) => Some(u32::from(Self::imm(l.args[1]))),
            None => self.val(routine, d.args[0], pc, d.op).ok().flatten(),
        };
        let r = g.regions();
        let lib = seat
            .filter(|&s| (s as usize) < r.n)
            .map(|s| zone::library(s as usize));
        lib.is_some_and(|z| {
            zone::cards(r.order, r.zones, r.index, r.slots, (z, r.n))
                .next()
                .is_none()
        })
    }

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
                // No answer yet is "no": a seat that leaves first declines.
                self.set(a, 0);
                // CR 608.2b: a dead register (the controller of a target that
                // is gone) names nobody to ask, so the instruction is not done.
                let Some(s) = self.val(routine, b, pc, op)? else {
                    if gx_state::mutant::on("may-of-dead-seat-errors") {
                        self.set(a, 1);
                    }
                    return Ok(());
                };
                // Bits 28 to 31 say where the picks of the players before are ([`tell_earlier`]).
                let seat = Self::seat(g, s & 0x0FFF_FFFF, pc, op)?;
                // Engine point (CR 121.3, 121.3a): wrong, a draw from an empty
                // library is not offered.
                if gx_state::mutant::on("empty-draw-not-offered")
                    && self.guards_empty_draw(g, routine, pc)
                {
                    return Ok(());
                }
                // CR 118.12, 119.7, 121.3, 122.5, 608.2d, 701.14b, 702.58a: skip posing
                // a `may` choice when its guarded action cannot happen.
                if self.skip_impossible_move_counters(g, d, routine, a, pc)
                    || self.skip_barred_put(g, d, routine, a, pc)
                    || self.skip_impossible_fight(g, d, routine, a, pc)
                    || self.skip_stopped(g, d, routine, a, pc)
                    || self.skip_barred_search(g, d, routine, a, seat, pc)?
                {
                    return Ok(());
                }
                return Err(ExecError::Choose {
                    pc: pc.wrapping_add(1),
                    kind: kind::FLOW,
                    seat,
                    min: 1,
                    max: 1,
                    reg,
                });
            }
            Opcode::ChooseValue => self.choose_value_step(g, d, routine, ins, pc)?,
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
        let reg = swapped(reg, from_hand);
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            self.clear_set::<J, L, G>(g, d, log, reg, pc)?;
            return Ok(());
        };
        // A hand choice is one seat's own cards, never an APNAP round: operand
        // `c` carries `(seat, min, max, mode)` (`gx_prog::op::choose_hand`,
        // CR 608.2d, 609.3). `max == 0` clears `reg` and skips without
        // suspending.
        if from_hand {
            let (seat_raw, _, max, _) = choose_hand::unpack(s);
            let seat = Self::seat(g, u32::from(seat_raw), pc, op)?;
            if max == 0 {
                self.clear_set::<J, L, G>(g, d, log, reg, pc)?;
                return Ok(());
            }
            let (min, max, mode) = objs::hand_bounds(s);
            // CR 700.3, 608.2d: a pile, or a pick, is of the register's objects,
            // in any zone; the pick replaces the register (`choose/set.rs`).
            if mode == choose_hand::PILE || mode == choose_hand::AMONG {
                return Err(ExecError::Choose {
                    pc: pc.wrapping_add(1),
                    kind: if mode == choose_hand::PILE {
                        kind::PILE
                    } else {
                        kind::SET
                    },
                    seat,
                    min,
                    max,
                    reg,
                });
            }
            let zone = match mode {
                choose_hand::HAND => kind::HAND_ZONE,
                choose_hand::GRAVE => kind::GRAVE_ZONE,
                choose_hand::SET => kind::SET_ZONE,
                _ => return Err(ExecError::Operand { pc, op }),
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
        // `ALL_SEATS`, high byte bits 0-6 = `n` permanents per chooser (0 or
        // 1 is one pick), bit 7 (`0x8000` in the word) = "up to" (`min` 0,
        // `DONE` offered immediately so the chooser may decline: CR 608.2d).
        // A chooser with fewer candidates than `min` picks all it can
        // (CR 701.21a, 101.3, 101.4).
        let (min, max) = objs::obj_bounds(s);
        let s = one_seat(s & 0xFF);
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
                let active = self.round_start(routine, pc, op, active);
                Self::seat(g, active, pc, op)?
            }
        } else {
            Self::seat(g, s, pc, op)?
        };
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::OBJECT | if all { APNAP } else { 0 },
            seat,
            min,
            max,
            reg,
        })
    }

    /// The seat an every-seat round starts at: the active seat `active`.
    /// Engine point (CR 101.4d): wrong, the round a seat's pick raises starts
    /// at that seat, not the active one.
    #[inline(always)]
    fn round_start(&self, routine: &Routine<'_>, pc: u16, op: Opcode, active: u32) -> u32 {
        if gx_state::mutant::on("raised-choice-after-picker") {
            self.walk_seat(routine, pc, op).unwrap_or(active)
        } else {
            active
        }
    }

    /// The seat a `FOR_EACH_SEAT` walk before `pc` is at (the engine point
    /// `raised-choice-after-picker`, CR 101.4d).
    #[cold]
    fn walk_seat(&self, routine: &Routine<'_>, pc: u16, op: Opcode) -> Option<u32> {
        let walk = routine.ops.get(..usize::from(pc))?.iter().find_map(|&w| {
            Instr::decode(w)
                .ok()
                .filter(|i| i.op == Opcode::ForEachSeat)
        })?;
        self.val(routine, walk.args[0], pc, op).ok().flatten()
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
                crate::act::lki::attached_for_filter(g, self.group, source)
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
        self.fill_names(g, d, f, &mut cx);
        // CR 607.2, 608.2d: the choice made as it resolves, else the ability's
        // source's own, read only for an atom that asks for it.
        crate::chosen::fill_resolving(g, f, &mut cx, self.stack_obj);
        self.fill_event(g, f, &mut cx); // CR 603.2
        // CR 608.2h: the values the routine computed before this op.
        crate::filter_cx::regs::fill(&mut cx, f, &self.regs.r, self.regs.dead);
        // CR 608.2b, 115.3: the targets the resolving object holds.
        crate::filter_cx::targets::fill_resolving(g, d, f, &mut cx, self.stack_obj);
        if let Some(si) = self.here(g, o) {
            let slot = g.regions().slots.get(si);
            if slot.is_none_or(|s| s.status & status::PHASED_OUT != 0) {
                return Ok(false);
            }
            self.work
                .derive
                .pull(&*g, d, ViewId::Chars)
                .map_err(derive_err(pc))?;
            self.blocked_known(g, f, pc)?; // CR 608.2h
            let prog = self.work.derive.prog;
            let v = d.view();
            return Ok(gx_view::chars::get(&v, si).is_some_and(|e| {
                let r = g.regions();
                let mut c = gx_view::chars::candidate(prog, &e, o, f, r.slots.get(si));
                if f.reads_defender() {
                    c.defender =
                        crate::control::combat::defender_code(&r, &v, si, cx.controller, f);
                    c.blocked_by =
                        crate::control::combat::blocked_by_bits(&r, f, o, &cx, self.stack_obj);
                    crate::facts::fill_object_facts(&mut c, &r, si);
                }
                crate::facts::fill_damage_pair(&mut c, f, &r, &cx, o);
                // CR 122.1: the count of counters on the live object.
                gx_view::chars::fill_counters(&mut c, f, r.counter_spill, r.slots.get(si));
                // CR 700.9: the attachment state of the live object.
                let st = (&*r.slots, &*r.counter_spill);
                gx_view::chars::fill_worn(&mut c, f, (&v, prog), st, (si, cx.controller));
                gx_view::chars::fill_printed(&mut c, f, prog, r.patches, r.slots.get(si)); // CR 702.29b
                gx_view::chars::fill_family(&mut c, f, (v.chars_spill, &*r.patches), prog, &e); // CR 702.51a
                crate::trigger::suspend::fill_given(&mut c, f, &r, si); // CR 702.62a
                crate::filter_cx::shared::fill(&mut c, f, g, (&v, prog), (si, &cx)); // CR 109.3
                pf::test(f, &c, &cx)
            }));
        }
        let Some(e) = crate::act::held_lki(g, self.group, o) else {
            return Ok(false);
        };
        let prog = self.work.derive.prog;
        // Wrong engine `was-attacking-read-now`: the combat status as it is
        // after the move, which holds none (CR 603.10a, 608.2h).
        let mut e = e;
        if gx_state::mutant::on("was-attacking-read-now") {
            let combat = (1u128 << pf::status::ATTACKING) | (1u128 << pf::status::BLOCKING);
            let gone = combat << gx_view::chars::sig::STATUS;
            e.signature = (u128::from_le_bytes(e.signature) & !gone).to_le_bytes();
        }
        let slot = crate::act::lki_card_slot(g.regions().slots, &e, o);
        let mut c = gx_view::chars::candidate(prog, &e, o, f, slot);
        self.fill_lki_host(g, d, (&mut c, f), (o, cx.controller), pc)?;
        crate::facts::fill_turn_history_obj(&mut c, f, g, self.group, o);
        crate::facts::fill_damage_pair(&mut c, f, &g.regions(), &cx, o);
        // CR 700.9, 608.2h: what was attached to it, and its counters, as it left.
        c.worn |= crate::act::lki::kept_worn(&e);
        // CR 702.51a: a departed member has the face it had.
        gx_view::chars::fill_family(&mut c, f, (&[][..], &*g.regions().patches), prog, &e);
        crate::filter_cx::shared::fill_departed(&mut c, f, g, (&d.view(), prog), (&e, &cx)); // CR 109.3
        Ok(pf::test(f, &c, &cx))
    }

    /// CR 301.5, 303.4, 608.2h: the host a departed object last had, read as that
    /// permanent is now—or as it last existed if it also left—for a filter that
    /// tests the host's characteristics; and whom the object was attacking as it left.
    fn fill_lki_host<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (c, f): (&mut pf::Candidate, &pf::Filter),
        (o, you): (u32, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.fill_departed_attack(g, (c, f), (o, you));
        if !f.reads_host() {
            return Ok(());
        }
        if let Some(host) = crate::act::lki::held_lki_host(g, self.group, o) {
            self.work
                .derive
                .pull(&*g, d, ViewId::Chars)
                .map_err(derive_err(pc))?;
            let slots = g.regions().slots;
            let prog = self.work.derive.prog;
            gx_view::chars::fill_host_of(c, f, (&d.view(), prog), slots, (host, you));
            return Ok(());
        }
        if let Some(host) =
            crate::act::lki::held_lki_host_for(g, self.group, o, gx_prog::filter::prop::ATTACHED)
            && let Some(he) = crate::act::held_lki(g, self.group, host)
        {
            gx_view::chars::fill_host_entry(c, f, &he, you);
        }
        Ok(())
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
            let w = crate::control::cast::mode_of(g, o);
            // Engine point `entwine-one-mode` (CR 702.42b): wrong, a spell
            // with several chosen modes follows only the first written.
            if gx_state::mutant::on("entwine-one-mode") {
                w.isolate_lowest_one()
            } else {
                w
            }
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
        } => library::library_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::MODAL, ..
        } => modal_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose { kind: k, .. } if k & 0x0f == kind::OBJECT => {
            objs::object_resolve(cx, f, e, regs, kept, last)
        }
        ExecError::Choose {
            kind: kind::SET | kind::PILE,
            ..
        } => library::set_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::PAY, ..
        } => super::pay::pay_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose {
            kind: kind::NAME | kind::TYPE,
            ..
        } => name::name_resolve(cx, f, e, regs, kept, last),
        ExecError::Choose { kind: k, .. } if k & 0x0f == kind::OPTION => {
            option::option_resolve(cx, f, e, regs, kept, last)
        }
        // CR 614.17b: what can't be sacrificed leaves the set before anybody picks from it.
        ExecError::Sift { pc, reg } => {
            crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
            forbidden::sift(cx, f, reg)
        }
        // CR 707.10d, 707.10e: whether the object is a legal target for the copy.
        ExecError::Legal { .. } => {
            crate::control::resolve::copy_legal::answer(cx, f, e, regs, kept)
        }
        // CR 707.10d: the copies go on the stack in the order their controller chooses.
        ExecError::Order { .. } => {
            crate::control::resolve::copy_order::answer(cx, f, e, regs, kept)
        }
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
        } => library::library_activate(cx, f, e, pc),
        ExecError::Choose {
            kind: kind::MODAL, ..
        } => modal_activate(cx, f, e, pc),
        ExecError::Choose {
            kind: kind::PAY, ..
        } => super::pay::pay_activate(cx, f, e, pc),
        ExecError::Choose { kind: k, .. } if k & 0x0f == kind::OPTION => {
            option::option_activate(cx, f, e, pc)
        }
        _ => Err(exec_error(e, pc)),
    }
}

/// Notes on the `Choose` frame at `frame` where the players before this one left their picks or votes, for a
/// `CHOOSE_HAND`, `CHOOSE_OBJ`, `CHOOSE_MAY` or `CHOOSE_VALUE` at `last` of frame `f` that says so (CR 101.4b;
/// `gx_view::seat_view::round_picks` and `word_votes` read it).
fn tell_earlier<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, last): (FrameRef, u16),
    frame: u16,
    regs: &Regs,
) -> Result<(), StepError> {
    let set = match library::posed_instr(cx, f, last).map(|i| (i.op, i.args)) {
        Some((Opcode::ChooseHand | Opcode::ChooseObj, [_, _, Arg::Reg(k)]))
        | Some((Opcode::ChooseMay, [_, Arg::Reg(k), _])) => {
            choose_hand::earlier(regs.r.get(usize::from(k)).copied().unwrap_or(0))
        }
        Some((Opcode::ChooseValue, [_, Arg::Imm(i), _]))
            if i & gx_prog::op::choose_option::MULTI == 0 =>
        {
            (i >> gx_prog::op::OPTION_VOTES) as u8
        }
        _ => 0,
    };
    // Engine point (CR 101.4b): wrong, a player isn't told what was picked before in a loop over the players.
    if set == 0 || gx_state::mutant::on("loop-picks-untold") {
        return Ok(());
    }
    cx.set(
        usize::from(frame) + core::mem::offset_of!(FrameChoose, earlier),
        1,
        u64::from(set),
    )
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
    // CR 608.2d, 614.17b: nobody is asked whether to do what can't happen; the register reads no.
    if kind == crate::control::choose::kind::FLOW
        && forbidden::only_a_forbidden_move(cx, f, pc, reg)
    {
        return Ok(Flow::Continue);
    }
    // CR 608.2d, 702.75a: "you may play the exiled card" is one pick list of
    // that card with `DONE` declining, never `YES` / `NO` first.
    if kind == crate::control::choose::kind::FLOW
        && let Some((slot, flags)) = super::route::hidden_pick_slot(cx, f, last, reg)
    {
        // CR 608.2d, 601.2c: a card that cannot be played is not asked about.
        if super::route::hidden_unplayable(cx, seat, (slot, flags))? {
            return Ok(Flow::Continue);
        }
        let spec = crate::control::choose::Spec {
            kind: crate::control::choose::kind::SET | crate::control::choose::set::BOOL_REG,
            seat,
            min: 0,
            max: 1,
            apnap: false,
            dest: f.at,
            reg,
        };
        let frame = crate::control::choose::push(cx, &spec)?;
        crate::control::choose::set::begin_one(cx, frame, slot)?;
        return Ok(Flow::Continue);
    }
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
    let frame = crate::control::choose::push(cx, &spec)?;
    if kind == crate::control::choose::kind::FLOW {
        tell_earlier(cx, (f, last), frame, regs)?;
    }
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

/// The register a choice writes, `reg`. Engine point (CR 101.4c): wrong, a
/// seat's first two object choices land in each other's register.
#[inline(always)]
fn swapped(reg: u8, from_hand: bool) -> u8 {
    if gx_state::mutant::on("choices-swapped") && !from_hand && reg < 2 {
        1 - reg
    } else {
        reg
    }
}

/// The seat operand `s` of an object choice. Engine point (CR 101.4a): wrong,
/// an every-seat choice asks the first seat alone.
#[inline(always)]
fn one_seat(s: u32) -> u32 {
    if gx_state::mutant::on("apnap-one-seat") && s == ALL_SEATS {
        0
    } else {
        s
    }
}
