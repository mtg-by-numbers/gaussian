//! `gx-core::exec` `COLLECT_NEXT` and `FIGHT_EACH` (CR 701.14a, 701.14b,
//! 111.1, 120.3, 120.8): "each of those tokens fights a different one of
//! those creatures".
//!
//! `COLLECT_NEXT sA` empties set register `A` and makes it collect the next
//! event batch (the stale-slot sweep sets the bit of every object that
//! batch gives a new incarnation, here the tokens a creation batch makes).
//! `FIGHT_EACH sA, sB` ends that collect, then pairs the members of `A`
//! with the members of `B`, both in slot order: each pair fights, each of
//! the two dealing damage equal to its power to the other. All the damage of
//! the op is staged and dealt as one batch (CR 701.14a, 120.9); a member
//! left over because the sets differ in size does not fight, and a pair
//! with an object that is gone or no longer a creature deals none (CR
//! 701.14b). Zero power deals none (CR 120.8).
//!
//! Cost: runs only when a routine holds these ops; nothing on the priority path.

use gx_prog::op::Instr;
use gx_state::event::emit::act_kind;
use gx_state::event::emit::{COLLECT_NONE, set_tail};
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Source, ViewId};

use crate::exec::{Exec, ExecError, Opcode, Routine, derive_err, live};
use gx_prog::op::Arg;

/// The powers of two objects that can fight: both live, on the battlefield
/// and creatures (CR 701.14b), read from the pulled `Chars` view; `None` when
/// either test fails. `fight_step` and the `may` skip share it so they cannot
/// drift.
fn fight_powers<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    x: u32,
    y: u32,
) -> Option<(i32, i32)>
where
    G::Derived: Buffer,
{
    let (sx, sy) = (live(g, x)?, live(g, y)?);
    let bf = zone::battlefield(g.regions().n);
    let on = |g: &mut G, si: usize| g.regions().slots.get(si).is_some_and(|s| s.zone == bf);
    if !on(g, sx) || !on(g, sy) {
        return None;
    }
    let v = d.view();
    let (ex, ey) = (chars::get(&v, sx)?, chars::get(&v, sy)?);
    // CR 701.14b: both must be creatures.
    if chars::types(&ex) & crate::control::combat::ty::CREATURE == 0
        || chars::types(&ey) & crate::control::combat::ty::CREATURE == 0
    {
        return None;
    }
    Some((i32::from(ex.power), i32::from(ey.power)))
}

impl Exec<'_> {
    /// Whether `CHOOSE_MAY reg, seat` at `pc` guards solely one `Effect::Fight`
    /// body (the five ops `gx-compile::routine::m1p_fight` emits) that cannot
    /// happen: a dead register or an object that is gone, off the battlefield
    /// or no creature (CR 608.2d, 701.14b). A creature told to fight itself
    /// (701.14c) or with no power (701.14d) is still a legal choice.
    pub(in crate::exec) fn skip_impossible_fight<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        reg: Arg,
        pc: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        if gx_state::mutant::on("may-fight-always-asks") {
            return false;
        }
        let at = |n: u16| {
            routine
                .ops
                .get(usize::from(pc.wrapping_add(n)))
                .and_then(|&w| Instr::decode(w).ok())
        };
        let Some(jump) = at(1) else { return false };
        if jump.op != Opcode::JumpIfNot
            || jump.args[0] != reg
            || jump.args[1] != Arg::Imm(pc.wrapping_add(7))
        {
            return false;
        }
        let ops: [Option<Instr>; 5] = [at(2), at(3), at(4), at(5), at(6)];
        let [Some(o0), Some(o1), Some(o2), Some(o3), Some(o4)] = ops else {
            return false;
        };
        let (Arg::Imm(sa), Arg::Imm(sb)) = (o0.args[0], o2.args[0]) else {
            return false;
        };
        let shape = o0.op == Opcode::SetOp
            && o1.op == Opcode::SetAdd
            && o2.op == Opcode::SetOp
            && o3.op == Opcode::SetAdd
            && o4.op == Opcode::FightEach
            && o1.args[0] == Arg::Imm(sa)
            && o3.args[0] == Arg::Imm(sb)
            && o4.args[0] == Arg::Imm(sa)
            && o4.args[1] == Arg::Imm(sb);
        if !shape {
            return false;
        }
        let (Ok(Some(x)), Ok(Some(y))) = (
            self.val(routine, o1.args[1], pc, Opcode::SetAdd),
            self.val(routine, o3.args[1], pc, Opcode::SetAdd),
        ) else {
            return true;
        };
        if self.work.derive.pull(&*g, d, ViewId::Chars).is_err() {
            return false;
        }
        fight_powers(g, d, x, y).is_none()
    }

    /// `Act(FOUGHT)` for each creature of a pair that fought (CR 701.14a, 701.14b):
    /// one for each, a creature that fights itself only one (CR 701.14c). Staged
    /// with the pair's damage, so a creature that dies of it still fought.
    fn stage_fought<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (x, y): (u32, u32),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        // Engine point (CR 701.14a): a fight is never heard.
        if gx_state::mutant::on("fight-not-an-act") {
            return Ok(());
        }
        let who = if x == y { [x, 0] } else { [x, y] };
        for o in who.into_iter().filter(|&o| o != 0) {
            let Some(si) = live(g, o) else { continue };
            let Some(e) = chars::get(&d.view(), si) else {
                continue;
            };
            let ev = Event::new(EventKind::Act, 0)
                .with_a(o)
                .with_seat(e.controller())
                .with_cause(act_kind::FOUGHT);
            self.stage(ev, pc)?;
        }
        Ok(())
    }

    /// Empties the set registers `first` to `last` and has the last of them collect the objects the batch
    /// staged next moves or makes, as the byte `raw` says (`set_tail::COLLECT`).
    pub(in crate::exec) fn collect_from_next<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + ?Sized,
    >(
        &self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (first, last, raw): (u16, u16, u8),
        pc: u16,
        op: Opcode,
    ) -> Result<(), ExecError> {
        for index in first..=last {
            let (t, reg) = self.set_reg(g, Arg::Imm(index), pc, op)?;
            for w in (0..t.len).step_by(8) {
                Self::put_word::<J, L, G>(g, d, log, reg + w, 0, pc)?;
            }
        }
        let (t, _) = self.set_reg(g, Arg::Imm(last), pc, op)?;
        // The batch `act` takes next is the header's `batch_next`.
        let batch = u64::from(g.regions().header.batch_next);
        let sh = 8 * set_tail::COLLECT;
        let bb = 8 * set_tail::BATCH;
        let keep = !((0xffu64 << sh) | (0xffff_ffffu64 << bb));
        let head = (Self::word(g, t.at) & keep) | u64::from(raw) << sh | batch << bb;
        Self::put_word::<J, L, G>(g, d, log, t.at, head, pc)
    }

    /// One op of this module.
    pub(in crate::exec) fn fight_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, _] = ins.args;
        match op {
            Opcode::CollectNext => {
                // Bit 7 (`COLLECT_NO_EXTRA`) tells the set sweep to skip
                // replacement-added extra tokens (`CREATE_EXTRA`, CR 614.1a);
                // bit 6 (`COLLECT_SPLIT_EXTRA`) collects them into the next one. Bits 3 to 5
                // (`COLLECT_WHAT`) say what is collected: a kind the engine does not know is refused.
                self.need_flush(pc)?;
                let raw = Self::imm(a);
                let flag = u16::from(gx_state::event::emit::COLLECT_NO_EXTRA);
                let split = u16::from(gx_state::event::emit::COLLECT_SPLIT_EXTRA);
                let what = raw & u16::from(gx_state::event::emit::COLLECT_WHAT);
                let index = raw & u16::from(gx_state::event::emit::COLLECT_REG);
                if raw != flag & raw | split & raw | what | index
                    || what > u16::from(gx_state::event::emit::COLLECT_COUNTERED)
                {
                    return Err(ExecError::Operand { pc, op });
                }
                let last = index + u16::from(raw & split != 0);
                if what == u16::from(gx_state::event::emit::COLLECT_DAMAGED) {
                    // The seats hurt and the sum start anew; the run beside them stays.
                    let (t, _) = self.set_reg(g, Arg::Imm(last), pc, op)?;
                    let run = Self::word(g, t.at + 8) & 0xffff;
                    Self::put_word::<J, L, G>(g, d, log, t.at + 8, run, pc)?;
                }
                self.collect_from_next::<J, L, G>(g, d, log, (index, last, raw as u8), pc, op)
            }
            Opcode::FightEach => {
                let (t, ra) = self.set_reg(g, a, pc, op)?;
                let (_, rb) = self.set_reg(g, b, pc, op)?;
                // The collect of `COLLECT_NEXT` ends here.
                let sh = 8 * set_tail::COLLECT;
                let head = (Self::word(g, t.at) & !(0xffu64 << sh)) | u64::from(COLLECT_NONE) << sh;
                Self::put_word::<J, L, G>(g, d, log, t.at, head, pc)?;
                self.work
                    .derive
                    .pull(&*g, d, ViewId::Chars)
                    .map_err(derive_err(pc))?;
                let (mut fa, mut fb) = (0usize, 0usize);
                while let (Some(x), Some(y)) = (
                    Self::member_from(g, t, ra, fa),
                    Self::member_from(g, t, rb, fb),
                ) {
                    fa = usize::from(ObjRef::from_u32(x).slot) + 1;
                    fb = usize::from(ObjRef::from_u32(y).slot) + 1;
                    let Some((px, py)) = fight_powers(g, d, x, y) else {
                        continue;
                    };
                    let (px, py) = (px.max(0) as u32, py.max(0) as u32);
                    if px > 0 {
                        self.stage(crate::exec::damage(x, y, px, false), pc)?;
                    }
                    if py > 0 {
                        self.stage(crate::exec::damage(y, x, py, false), pc)?;
                    }
                    self.stage_fought(g, d, (x, y), pc)?;
                }
                Ok(())
            }
            _ => Err(ExecError::Unsupported(op)),
        }
    }
}
