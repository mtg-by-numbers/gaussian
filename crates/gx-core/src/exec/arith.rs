//! `gx-core::exec::arith`: register arithmetic and comparison ops (CR 107.1, 608.2b).
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Evaluation model" (D14).

use gx_prog::op::{Arg, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K, Purpose};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

/// Tag in `FrameResolve::aux` marking a suspended `FLIP`/`ROLL` destination register.
pub(crate) const CHANCE_TAG: u32 = 0x2000_0000;
/// Tag in `FrameResolve::aux` marking a batched multi-die `ROLL` descriptor offset in `words`.
pub(crate) const CHANCE_BATCH_TAG: u32 = 0x1000_0000;

/// Streaming summary accumulator for a batched multi-die roll (`CHANCE_BATCH_TAG`, CR 706.1, 706.2b, 706.6).
pub(crate) struct ChanceBatchObs {
    best_reg: u8,
    flags: u8,
    seen: u32,
    best: i32,
    count: usize,
    specs: [u32; 7],
    acc: [u32; 7],
    nth_hit: u8,
}

impl ChanceBatchObs {
    /// Builds an accumulator from the descriptor at `words[off..]`.
    pub(crate) fn new(words: &[u32], off: usize) -> Self {
        let hdr = words.get(off).copied().unwrap_or(0);
        let best_reg = (hdr & 7) as u8;
        let count = (((hdr >> 8) & 7) as usize).min(7);
        let flags = ((hdr >> 16) & 15) as u8;
        let mut specs = [0u32; 7];
        for (dst, &w) in specs
            .iter_mut()
            .zip(words.get(off + 1..off + 1 + count).unwrap_or(&[]))
        {
            *dst = w;
        }
        Self {
            best_reg,
            flags,
            seen: 0,
            best: 0,
            count,
            specs,
            acc: [0; 7],
            nth_hit: 0,
        }
    }

    /// Incorporates one emitted event if it is a live (non-superseded) die roll.
    pub(crate) fn push_event(&mut self, ev: &Event) {
        if ev.event_kind() != Some(K::Chance)
            || ev.cause != Purpose::Die as u8
            || ev.c() & gx_view::repl_index::chance::SUPERSEDED != 0
        {
            return;
        }
        let v = wrong_die(gx_view::repl_index::chance::result(ev), ev.a);
        let sv = v as i32;
        self.best = if self.seen == 0 || self.flags & 1 != 0 {
            sv
        } else {
            self.best.max(sv)
        };
        for (j, (&spec, acc)) in self
            .specs
            .iter()
            .zip(self.acc.iter_mut())
            .take(self.count)
            .enumerate()
        {
            if step_kept(spec, acc, v, self.flags, self.seen) {
                self.nth_hit |= 1 << j;
            }
        }
        self.seen = self.seen.saturating_add(1);
    }

    /// Writes the settled summary into `regs` (synchronous `BATCH_CLOSE`).
    pub(crate) fn write_regs(&self, regs: &mut super::Regs) {
        if self.seen > 0
            && let Some(slot) = regs.r.get_mut(usize::from(self.best_reg))
        {
            *slot = self.best as u32;
            regs.dead &= !(1 << self.best_reg);
        }
        for (j, (&spec, &acc)) in self
            .specs
            .iter()
            .zip(self.acc.iter())
            .take(self.count)
            .enumerate()
        {
            let reg = (spec & 7) as u8;
            let kind = ((spec >> 3) & 15) as u8;
            if kind == 4 && self.nth_hit & (1 << j) == 0 {
                regs.dead |= 1 << reg;
                continue;
            }
            let val = if kind == 1 { acc.count_ones() } else { acc };
            if let Some(slot) = regs.r.get_mut(usize::from(reg)) {
                *slot = val;
                regs.dead &= !(1 << reg);
            }
        }
    }

    /// Writes the settled summary into `FrameResolve` at `at` (after a `Replace` frame).
    pub(crate) fn write_frame<
        J: Journal,
        L: FullLog + ?Sized,
        G: crate::control::GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
        at: usize,
    ) -> Result<(), crate::control::StepError> {
        use core::mem::offset_of;
        use gx_state::store::d04_control_stack::FrameResolve;
        let dead_at = at + offset_of!(FrameResolve, dead);
        let mut dead = cx.read(dead_at, 1) as u8;
        if self.seen > 0 {
            let reg_at = at + offset_of!(FrameResolve, regs) + 4 * usize::from(self.best_reg);
            cx.set(reg_at, 4, u64::from(self.best as u32))?;
            dead &= !(1 << self.best_reg);
        }
        for (j, (&spec, &acc)) in self
            .specs
            .iter()
            .zip(self.acc.iter())
            .take(self.count)
            .enumerate()
        {
            let reg = (spec & 7) as u8;
            let kind = ((spec >> 3) & 15) as u8;
            if kind == 4 && self.nth_hit & (1 << j) == 0 {
                dead |= 1 << reg;
                continue;
            }
            let val = if kind == 1 { acc.count_ones() } else { acc };
            let reg_at = at + offset_of!(FrameResolve, regs) + 4 * usize::from(reg);
            cx.set(reg_at, 4, u64::from(val))?;
            dead &= !(1 << reg);
        }
        cx.set(dead_at, 1, u64::from(dead))
    }
}

impl crate::act::observe::Observe for ChanceBatchObs {
    fn look_back(
        &mut self,
        ev: &Event,
        _: Option<&gx_state::store::d01_store_identity_zones::Slot>,
    ) {
        self.push_event(ev);
    }
    fn after_write(&mut self, _: &Event) {}
}

/// Applies one live die result `v` to kept-summary entry `spec` / `acc`; returns `true` when
/// an `Nth` entry matched `seen`.
fn step_kept(spec: u32, acc: &mut u32, v: u32, flags: u8, seen: u32) -> bool {
    let sv = v as i32;
    let kind = ((spec >> 3) & 15) as u8;
    match kind {
        0 if flags & 2 != 0 => {
            *acc = if seen == 0 {
                v
            } else {
                (*acc as i32).max(sv) as u32
            };
        }
        0 => *acc = acc.wrapping_add(v),
        // Wrong compile (`equal-results-are-different`, CR 706.3b): each die is a result of its own.
        1 if flags & 8 != 0 => *acc |= 1u32 << (seen & 31),
        1 if v < 32 => *acc |= 1u32 << v,
        2 | 3 => {
            let want_odd = (kind == 3) ^ (flags & 4 != 0);
            if (v & 1 == 1) == want_odd {
                *acc = acc.wrapping_add(1);
            }
        }
        4 => {
            if seen == ((spec >> 8) & 0xFF) {
                *acc = v;
                return true;
            }
        }
        5..=10 => {
            let rhs = i32::from((spec >> 16) as i16);
            let ok = match kind {
                5 => sv == rhs,
                6 => sv != rhs,
                7 => sv < rhs,
                8 => sv <= rhs,
                9 => sv > rhs,
                _ => sv >= rhs,
            };
            if ok {
                *acc = acc.wrapping_add(1);
            }
        }
        _ => {}
    }
    false
}

#[derive(Default)]
pub(crate) struct ChanceObs(Option<Event>);
impl ChanceObs {
    /// The last roll that no reroll replaced.
    pub(crate) fn last(&self) -> Option<Event> {
        self.0
    }
}
impl crate::act::observe::Observe for ChanceObs {
    fn look_back(
        &mut self,
        ev: &Event,
        _: Option<&gx_state::store::d01_store_identity_zones::Slot>,
    ) {
        if ev.event_kind() == Some(K::Chance)
            && ev.c() & gx_view::repl_index::chance::SUPERSEDED == 0
        {
            self.0 = Some(*ev);
        }
    }
    fn after_write(&mut self, _: &Event) {}
}

/// `op` over `x` and `y`: wrapping for `ADD`, `SUB` and `MUL`, signed for `MIN`, `MAX`, `LT` and
/// `LE` (CR 107.1); `None` for any other op, a division included.
#[inline]
pub(crate) fn simple(op: Opcode, x: u32, y: u32) -> Option<u32> {
    let (sx, sy) = (x as i32, y as i32);
    Some(match op {
        Opcode::Add => x.wrapping_add(y),
        Opcode::Sub => x.wrapping_sub(y),
        Opcode::Mul => x.wrapping_mul(y),
        Opcode::Min => sx.min(sy) as u32,
        Opcode::Max => sx.max(sy) as u32,
        Opcode::Eq => u32::from(x == y),
        Opcode::Ne => u32::from(x != y),
        Opcode::Lt => u32::from(sx < sy),
        Opcode::Le => u32::from(sx <= sy),
        _ => return None,
    })
}

impl Exec<'_> {
    /// Executes `Add | Sub | Mul | Div | DivUp | Min | Max | Eq | Ne | Lt | Le`
    /// (CR 107.1). A dead input propagates deadness to destination `a` (CR 608.2b).
    pub(super) fn arith_op(
        &mut self,
        routine: &Routine<'_>,
        op: Opcode,
        [a, b, c]: [Arg; 3],
        pc: u16,
    ) -> Result<(), ExecError> {
        let (x, y) = match (self.val(routine, b, pc, op)?, self.val(routine, c, pc, op)?) {
            (Some(x), Some(y)) => (x, y),
            _ => {
                self.kill(a);
                return Ok(());
            }
        };
        let (sx, sy) = (x as i32, y as i32);
        let r = match op {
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
                    // Engine point (CR 107.1a): wrong, DIV rounds up.
                    Opcode::Div if frac && gx_state::mutant::on("quotient-rounds-up") => {
                        q.wrapping_add(1)
                    }
                    _ => q,
                };
                r as u32
            }
            _ => simple(op, x, y).unwrap_or(0),
        };
        self.set(a, r);
        Ok(())
    }

    /// Executes `Flip | Roll` (CR 705.1, 706.1): a coin or a die for a seat. A
    /// dead operand is information about an illegal target that cannot be
    /// determined, so nothing is flipped or rolled and the destination `a`
    /// goes dead (CR 608.2b).
    pub(super) fn dice_op<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        (g, d, log, chance): (&mut G, &mut G::Derived, &mut L, &mut C),
        routine: &Routine<'_>,
        (op, [a, b, c], pc): (Opcode, [Arg; 3], u16),
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let coin = op == Opcode::Flip;
        // CR 705.2: `FLIP rD, seat, #1`: only heads and tails count, and nobody wins or loses it.
        let uncalled = match c {
            _ if !coin => 0,
            Arg::None | Arg::Imm(0) => 0,
            Arg::Imm(1) => gx_view::repl_index::chance::UNCALLED,
            _ => return Err(ExecError::Operand { pc, op }),
        };
        let (who, sides) = if coin {
            (b, Some(2))
        } else {
            (c, self.val(routine, b, pc, op)?)
        };
        let (Some(who), Some(sides)) = (self.val(routine, who, pc, op)?, sides) else {
            self.kill(a);
            return Ok(());
        };
        let s = Self::seat(g, who, pc, op)?;
        // CR 107.1b: a negative number of sides is 0, a die nobody can roll.
        let sides = if coin { sides } else { super::amount(sides) };
        if sides == 0 {
            return Err(ExecError::Operand { pc, op });
        }
        let purpose = if coin { Purpose::Coin } else { Purpose::Die };
        let (x, next) = self.chance(g, chance, purpose, sides, pc)?;
        self.stage(
            Event::chance(0, purpose, sides, x, C::FLAG)
                .with_seat(s)
                .with_c(uncalled),
            pc,
        )?;
        self.commit(0, next);
        if self.open && !coin {
            if let Some(off) = self.val(routine, a, pc, op)? {
                self.aux = CHANCE_BATCH_TAG | (off & 0xFFFF);
            }
            return Ok(());
        }
        // `chance` refused any x >= sides, so x + 1 <= sides (F24).
        let mut res = if coin { x } else { x.saturating_add(1) };
        if !coin {
            res = wrong_die(res, sides);
        }
        self.set(a, res);
        if !self.open {
            self.flush_chance::<J, L, G, C>((g, d, log, chance), (a, pc, coin, sides))?;
        }
        // Engine point (CR 100.3): wrong, the drawn result is set aside for a
        // fixed one: heads, or the die's first face.
        if gx_state::mutant::on("chance-not-random") {
            self.set(a, u32::from(!coin));
        }
        Ok(())
    }

    fn flush_chance<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        (g, d, log, chance): (&mut G, &mut G::Derived, &mut L, &mut C),
        (a, pc, coin, sides): (Arg, u16, bool, u32),
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if let Arg::Reg(r) = a {
            self.aux = CHANCE_TAG | u32::from(r);
        }
        let mut obs = ChanceObs(None);
        let via = crate::act::shuffle::Via::new(chance);
        self.flush_by::<J, L, G>(g, d, log, pc, Some(&via), &mut obs)?;
        self.aux = 0;
        if let Some(ev) = obs.0 {
            let mut v = gx_view::repl_index::chance::result(&ev);
            if !coin {
                v = wrong_die(v, sides);
            }
            self.set(a, v);
        } else if self.result & crate::replace::result::SKIPPED != 0 {
            self.kill(a);
        }
        Ok(())
    }
}

/// The result `res` of a die of `sides` as a wrong engine reads it (CR 706.1a:
/// outcomes 1 to N; 706.3a: a range "N+" holds every higher result; 706.4:
/// the effect reads the result rolled). Debug builds only.
#[cfg(debug_assertions)]
#[cold]
#[inline(never)]
fn wrong_die(res: u32, sides: u32) -> u32 {
    if gx_state::mutant::on("die-numbered-from-zero") {
        res - 1
    } else if gx_state::mutant::on("die-reads-its-sides") {
        sides
    } else if gx_state::mutant::on("die-top-range-unreachable") {
        res.min(sides - sides / 3)
    } else {
        res
    }
}

/// The result as rolled: no wrong engine outside debug builds.
#[cfg(not(debug_assertions))]
#[inline(always)]
fn wrong_die(res: u32, _sides: u32) -> u32 {
    res
}
