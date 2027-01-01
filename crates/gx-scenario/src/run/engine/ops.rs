//! `gx-scenario::run::engine::ops`: an `op` over several objects as one
//! event batch, and the scenario's mana pool (docs/hld/16-scenarios.md,
//! Data: the verb shapes; `mana` setup and the `pool` expectation).

use super::{Game, Layout, Mutation, code_of, int32, not_impl, parse_cause, program, refused};
use crate::dsl::{self, Action, Arg, Verb};
use crate::run::Refusal;
use gx_core::exec::ExecError;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{self as gop, Arg as OpArg, Instr, Opcode, Slot};
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};

/// A scenario integer as an immediate operand: refused past 16 bits.
fn imm(v: i64, name: &str) -> Result<u16, Refusal> {
    u16::try_from(v).map_err(|_| refused(format!("{name}: immediate {v} is past 16 bits")))
}

/// The id of a seat designation word (gx-state `event::designation`).
fn designation(w: &str) -> Option<u8> {
    use gx_state::event::designation as d;
    Some(match w {
        "monarch" => d::MONARCH,
        "initiative" => d::INITIATIVE,
        "citys-blessing" => d::CITYS_BLESSING,
        "enduring-story" => d::ENDURING_STORY,
        "exerted" => gx_core::control::combat::require::OBJ_EXERT,
        "monstrous" => gx_core::control::combat::require::OBJ_MONSTROUS,
        "prepared" => gx_core::control::combat::require::OBJ_PREPARED,
        "renowned" => gx_core::control::combat::require::OBJ_RENOWNED,
        _ => return None,
    })
}

impl<G: Layout> Game<G> {
    /// `op NAME @a @b ...`: the op once per object, all in one event batch
    /// (03 "Event batches"); the batch-split mutation emits one per object.
    pub(super) fn batch_op(
        &mut self,
        a: &Action,
        code: Opcode,
        objs: &[Arg],
    ) -> Result<u32, Refusal> {
        let name = code.name();
        if objs.len() > 6 {
            return Err(refused(format!("{name}: at most 6 objects in one batch")));
        }
        let split = self.mutation == Mutation::BatchSplit;
        let mut regs = [0u32; 8];
        let mut ops = vec![];
        if !split {
            ops.push(Instr::new(
                Opcode::BatchOpen,
                OpArg::None,
                OpArg::None,
                OpArg::None,
            ));
        }
        for (k, h) in objs.iter().enumerate() {
            let one = Action {
                seat: a.seat,
                verb: Verb::Op,
                args: vec![Arg::Word(name.to_string()), h.clone()],
            };
            let (r, mut o, _) = self.operands(&one, code)?;
            if o[1..].iter().any(|x| matches!(x, OpArg::Reg(_))) || o[0] != OpArg::Reg(0) {
                return Err(not_impl(format!(
                    "{name} over several objects: one object operand only"
                )));
            }
            regs[k] = r[0];
            o[0] = OpArg::Reg(k as u8);
            ops.push(Instr::new(code, o[0], o[1], o[2]));
        }
        if !split {
            ops.push(Instr::new(
                Opcode::BatchClose,
                OpArg::None,
                OpArg::None,
                OpArg::None,
            ));
        }
        let mut enc = ops
            .iter()
            .map(|i| i.encode().map_err(|e| refused(format!("{name}: {e:?}"))))
            .collect::<Result<Vec<Op>, Refusal>>()?;
        enc.push(Op::ZERO);
        let before = self.before(Some(code), &regs);
        let r = self.exec(a.seat.0, regs, &enc);
        self.after(before)?;
        match r? {
            Ok(()) | Err(ExecError::Suspended { .. }) => Ok(1),
            Err(ExecError::Unsupported(op)) => Err(not_impl(format!(
                "gx-core::exec does not run {} yet",
                op.name()
            ))),
            Err(e) => {
                let why = self.tape.unmet().unwrap_or_else(|| format!("{e:?}"));
                Err(refused(format!("{name}: {why}")))
            }
        }
    }

    /// `mana SEAT MANA`: one `AddMana` per type, `{N}` as N colourless
    /// (CR 106.4: mana is added to a player's pool).
    pub(super) fn add_mana(&mut self, seat: u8, m: &str) -> Result<(), Refusal> {
        let p = program::pips(m, true).map_err(not_impl)?;
        self.add_mana_units(seat, [p[0], p[1], p[2], p[3], p[4], p[5]])
    }

    /// Adds `[W, U, B, R, G, C]` unrestricted generic-capable mana units to
    /// `seat`'s pool (CR 106.4).
    pub(super) fn add_mana_units(
        &mut self,
        seat: u8,
        units: [u8; gx_state::event::mana::TYPES],
    ) -> Result<(), Refusal> {
        use gx_state::event::mana;
        for (ty, &n) in units.iter().enumerate() {
            if n == 0 {
                continue;
            }
            let key = mana::key(0, ty as u8, mana::GENERIC);
            let ev = Event::new(EventKind::AddMana, 0)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            self.emit(ev)?;
        }
        Ok(())
    }

    /// The `ObjRef` of the top stack object (the first slot of the stack zone).
    fn stack_top(&mut self) -> Result<u32, Refusal> {
        let r = self.g.regions();
        let slot = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
            .first()
            .copied()
            .ok_or_else(|| refused("stack-top: the stack is empty".to_string()))?;
        let inc = r.slots.get(usize::from(slot)).map_or(0, |s| s.incarnation);
        Ok(gx_state::store::ObjRef {
            slot,
            incarnation: inc,
        }
        .to_u32())
    }

    /// Mana units in `seat`'s pool.
    pub(super) fn pool_units(&mut self, seat: usize) -> u32 {
        use gx_state::event::mana;
        let r = self.g.regions();
        r.seats.get(seat).map_or(0, |s| {
            (0..mana::CELLS)
                .map(|i| u32::from(mana::count(mana::cell(&s.mana_pool, i))))
                .sum()
        })
    }

    /// The object a handle names now (CR 400.7): the object it was bound to
    /// while that is live, else the object now in the slot that holds its card,
    /// a new incarnation after a zone change. Without either, the bound
    /// reference, which no longer resolves.
    fn current(&mut self, h: &str) -> Result<ObjRef, Refusal> {
        let bound = self.handle(h)?;
        if self.live_slot(h).is_some() {
            return Ok(bound);
        }
        Ok(self.follow(h).map_or(bound, |i| {
            let r = self.g.regions();
            ObjRef {
                slot: i as u16,
                incarnation: r.slots.get(i).map_or(0, |s| s.incarnation),
            }
        }))
    }

    /// One operand of an `op` action for `slot`: an immediate, or a register value.
    fn operand<'a>(
        &mut self,
        (name, at): (&str, usize),
        slot: Slot,
        args: &mut std::iter::Peekable<impl Iterator<Item = &'a Arg>>,
    ) -> Result<(OpArg, Option<u32>), Refusal> {
        let bad = |what: &str, a: Option<&Arg>| refused(format!("{name}: {what} operand {a:?}"));
        Ok(match slot {
            Slot::None => (OpArg::None, None),
            Slot::Dst => (OpArg::None, Some(0)),
            Slot::Obj => match args.next() {
                // A gone object read by last known information is named by its prior
                // reference (CR 111.12, 608.2h).
                Some(Arg::Handle(h)) if names_prior(name, at) => {
                    (OpArg::None, Some(self.handle(h)?.to_u32()))
                }
                Some(Arg::Handle(h)) => (OpArg::None, Some(self.current(h)?.to_u32())),
                Some(Arg::Seat(s)) => (OpArg::None, Some(u32::from(s.0))),
                Some(Arg::Word(w)) if w == "stack-top" => (OpArg::None, Some(self.stack_top()?)),
                other => return Err(bad("object or seat", other)),
            },
            Slot::Val => match args.next() {
                Some(Arg::Handle(h)) => (OpArg::None, Some(self.handle(h)?.to_u32())),
                Some(Arg::Seat(s)) => (OpArg::None, Some(u32::from(s.0))),
                Some(Arg::Int(v)) => (OpArg::None, Some(int32(*v, name)? as u32)),
                other => return Err(bad("value", other)),
            },
            // An operand the op may leave out: where the rules put the object (CR 701.6a), or
            // that the op's own player taps it (CR 701.26a).
            s if s.optional() && args.peek().is_none() => (OpArg::None, None),
            Slot::Zone | Slot::ZoneOr => match args.next() {
                Some(Arg::Word(w)) => match dsl::Zone::parse(w) {
                    Some(z) => (OpArg::Imm(gop::zone_operand(code_of(z), 0)), None),
                    None => return Err(bad("zone", Some(&Arg::Word(w.clone())))),
                },
                other => return Err(bad("zone", other)),
            },
            // An optional cause word; without one, an effect's move (CR 400.6).
            Slot::Cause => {
                let cause = match args.peek() {
                    Some(Arg::Word(w)) => parse_cause(w),
                    _ => None,
                };
                if cause.is_some() {
                    args.next();
                }
                (OpArg::Imm(cause.unwrap_or(Cause::Effect) as u16), None)
            }
            Slot::Counter => match args.next() {
                Some(Arg::Word(w)) => (OpArg::Imm(u16::from(self.counter_id(w)?)), None),
                other => return Err(bad("counter", other)),
            },
            // A small code (target index, face, flags, duration): an integer.
            Slot::Index | Slot::IndexOr => match args.next() {
                Some(Arg::Int(v)) => (OpArg::Imm(imm(*v, name)?), None),
                other => return Err(bad("index", other)),
            },
            // A seat designation (CR 724.1, 726, 727, 702.131): its word or id.
            Slot::Designation => match args.next() {
                Some(Arg::Word(w)) => match designation(w) {
                    Some(id) => (OpArg::Imm(u16::from(id)), None),
                    None => return Err(bad("designation", Some(&Arg::Word(w.clone())))),
                },
                Some(Arg::Int(v)) => (OpArg::Imm(imm(*v, name)?), None),
                other => return Err(bad("designation", other)),
            },
            // A step (CR 500.1): its `turn` word (16 STEP, ids in that order),
            // or the packed integer the op reads.
            Slot::Step => match args.next() {
                Some(Arg::Word(w)) => match dsl::STEPS.iter().position(|s| s == w) {
                    Some(id) => (OpArg::Imm(id as u16), None),
                    None => return Err(bad("step", Some(&Arg::Word(w.clone())))),
                },
                Some(Arg::Int(v)) => (OpArg::Imm(imm(*v, name)?), None),
                other => return Err(bad("step", other)),
            },
            other => {
                return Err(not_impl(format!(
                    "{name}: a {} operand needs a program table",
                    other.name()
                )));
            }
        })
    }

    /// The registers and operands of an `op` action: values are loaded into
    /// the register of their position, ids are immediates (16 "Rule-level
    /// actions"); and whether a trailing `may` a lane took makes it optional.
    pub(super) fn operands(
        &mut self,
        a: &Action,
        code: Opcode,
    ) -> Result<([u32; 8], [OpArg; 3], bool), Refusal> {
        let name = code.name();
        let mut regs = [0u32; 8];
        let mut ops = [OpArg::None; 3];
        let mut args = a.args.get(1..).unwrap_or(&[]).iter().peekable();
        for (i, slot) in code.info().slots.iter().enumerate() {
            let (arg, reg) = self.operand((name, i), *slot, &mut args)?;
            ops[i] = arg;
            if let Some(v) = reg {
                regs[i] = v;
                ops[i] = OpArg::Reg(i as u8);
            }
        }
        match args.next() {
            None => Ok((regs, ops, false)),
            Some(Arg::Word(w)) if w == "may" => match self.ext_op_word(code, w) {
                Some(taken) => taken.map(|()| (regs, ops, true)),
                None => Err(not_impl(format!(
                    "{name} ... may: an optional action needs gx-core::control::choose"
                ))),
            },
            Some(extra) => Err(refused(format!("{name}: extra operand {extra:?}"))),
        }
    }
}

/// Whether operand `at` of `op` names the object as it was: a copy of a gone
/// object (CR 111.12) and a source of damage that left (CR 608.2h) read its
/// last known information, so they keep the handle's prior reference.
fn names_prior(op: &str, at: usize) -> bool {
    op == "CREATE_TOKEN_COPY" || (op == "DEAL_DAMAGE" && at == 0)
}
