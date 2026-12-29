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
        // `chance` refused any x >= sides, so x + 1 <= sides (F24).
        let mut res = if coin { x } else { x.saturating_add(1) };
        if !coin {
            res = wrong_die(res, sides);
        }
        self.set(a, res);
        if !self.open {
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
        }
        // Engine point (CR 100.3): wrong, the drawn result is set aside for a
        // fixed one: heads, or the die's first face.
        if gx_state::mutant::on("chance-not-random") {
            self.set(a, u32::from(!coin));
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
