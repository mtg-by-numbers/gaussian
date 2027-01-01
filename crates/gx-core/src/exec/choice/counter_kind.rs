//! `gx-core::exec::choice::counter_kind`: `CHOOSE_VALUE dst, #(CHOICE_COUNTER + r), seat`, a
//! kind among the counters on the object or player in register `r` (CR 122.1, 608.2d).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! Two kinds or more are a question to `seat`, one `OPTION` frame that lists them
//! (`control::choose::counter_kind`). One kind is taken unasked, and `dst` stays 0 when there
//! is none (a kind that can't be put or moved where it goes is none, CR 122.5, 614.17b), or when the object is gone (CR 608.2b): `ADD_COUNTERS`, `REMOVE_COUNTERS` and
//! `MOVE_COUNTERS` with `COUNTER_IN + dst` then do nothing.
//!
//! It refuses inside an open batch with [`ExecError::BatchNested`] (D4) and in a mana ability.

use gx_prog::op::{Arg, CHOICE_COUNTER, Instr, REGS};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, Routine};
use crate::control::choose::kind;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};

/// Bit 5 of `ExecError::Choose.kind`: an `OPTION` suspension whose options are counter kinds;
/// `max` holds the register with their object or player.
pub(super) const KIND_ERR: u8 = 0x20;

/// The register `r` of a choice immediate `CHOICE_COUNTER + r`.
pub(in crate::exec) fn register(imm: u16) -> Option<u8> {
    let r = imm.checked_sub(CHOICE_COUNTER)?;
    (r < REGS).then_some(r as u8)
}

/// The register `r` of a choice immediate `CHOICE_NEXT_COUNTER + r`.
pub(super) fn next_of(imm: u16) -> Option<u8> {
    let r = imm.checked_sub(gx_prog::op::CHOICE_NEXT_COUNTER)?;
    (r < REGS).then_some(r as u8)
}

impl Exec<'_> {
    /// Runs `CHOOSE_VALUE dst, #(CHOICE_NEXT_COUNTER + on)`: the kind on `on` with the lowest id above the one in
    /// `dst`, 0 when there is none (CR 122.1).
    pub(super) fn next_counter_kind<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        (dst, on): (Arg, Arg),
        (pc, op): (u16, gx_prog::op::Opcode),
    ) -> Result<(), ExecError> {
        let last = self.val(routine, dst, pc, op)?.unwrap_or(0);
        let mut kinds = [0u8; 256];
        let n = match self.val(routine, on, pc, op)? {
            Some(o) => super::super::counters::kinds_of(g, o, &mut kinds),
            None => 0,
        };
        let mut above = kinds.iter().take(n).filter(|&&k| u32::from(k) > last);
        let next = above.next().copied().unwrap_or(0);
        self.set(dst, u32::from(next));
        Ok(())
    }

    /// Runs `CHOOSE_VALUE dst, #(CHOICE_COUNTER + on), seat` (module docs).
    pub(super) fn choose_counter_kind<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        (on, pc): (u8, u16),
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, _, c] = ins.args;
        let Arg::Reg(reg) = a else {
            return Err(ExecError::Operand { pc, op });
        };
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let holder = self.val(routine, Arg::Reg(on), pc, op)?;
        let seat = self.val(routine, c, pc, op)?;
        self.set(a, 0);
        let (Some(o), Some(s)) = (holder, seat) else {
            return Ok(());
        };
        let mut seat = Self::seat(g, s, pc, op)?;
        let mut kinds = [0u8; 256];
        let n = super::super::counters::kinds_of(g, o, &mut kinds);
        let there = kinds.get(..n).unwrap_or(&[]);
        let barred = if n > 1 || self.work.derive.prog.has_cant_move() {
            self.barred_kinds(g, d, routine, (pc, reg), there)
        } else {
            0
        };
        let mut open = open(there, barred);
        let (first, more) = (open.next().unwrap_or(0), open.count());
        // Engine points: wrong, one kind is asked about too; wrong, the first kind is taken.
        let alone = more == 0 && !gx_state::mutant::on("one-counter-kind-is-asked");
        if first == 0 || alone || gx_state::mutant::on("first-counter-kind-taken-unasked") {
            self.set(a, u32::from(first));
            return Ok(());
        }
        // Engine point: wrong, another player picks the kind (CR 608.2d).
        if gx_state::mutant::on("other-player-picks-the-counter-kind") {
            seat = u8::from(seat == 0);
        }
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::OPTION | KIND_ERR,
            seat,
            min: barred,
            max: on,
            reg,
        })
    }

    /// The kind a counter operand names by a register (`gx_prog::op::COUNTER_IN`): the operand
    /// itself when it names none, and `None` when no kind was there to choose.
    pub(in crate::exec) fn counter_named(
        &self,
        routine: &Routine<'_>,
        raw: u16,
        (pc, op): (u16, gx_prog::op::Opcode),
    ) -> Result<Option<u16>, ExecError> {
        let Some(r) = gx_prog::op::counter_in(raw) else {
            return Ok(Some(raw));
        };
        Ok(self
            .val(routine, Arg::Reg(r), pc, op)?
            .filter(|&k| k != 0)
            .map(|k| k as u16 & 0xff))
    }
}

/// The kinds of `kinds` that can be picked: `barred` holds a bit for each of the first eight that can't (CR 608.2d).
/// Where all eight can't, no kind can: only a ban on every kind reaches so many.
pub(crate) fn open(kinds: &[u8], barred: u8) -> impl Iterator<Item = u8> + '_ {
    let can = move |i: u32| barred != u8::MAX && barred.checked_shr(i).unwrap_or(0) & 1 == 0;
    let numbered = (0..).zip(kinds);
    numbered.filter(move |&(i, _)| can(i)).map(|(_, &k)| k)
}

/// Pushes the `OPTION` frame that asks `seat` for a kind above the suspended frame `f`: the
/// kinds on what register `on` of `f` holds, the answer into register `reg`.
pub(super) fn pose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, on, reg): (u8, u8, u8),
    barred: u8,
) -> Result<Flow, StepError> {
    let spec = crate::control::choose::Spec {
        kind: kind::OPTION,
        seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg,
    };
    let at = crate::control::choose::push(cx, &spec)?;
    crate::control::choose::option::set_counter_kinds(cx, at, on)?;
    crate::control::choose::option::bar(cx, at, barred.into())?;
    Ok(Flow::Continue)
}
