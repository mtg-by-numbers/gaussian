//! `gx-core::exec::choice::random_among`: `CHOOSE_RANDOM rS, #0, word` with the word's mode
//! `AMONG`, objects picked at random from set register `sS` (CR 608.2c, 608.2d, 609.3).
//!
//! The word is `CHOOSE_HAND`'s own (`gx_prog::op::choose_hand`): `max` members are picked, or
//! all of them when there are not as many (CR 609.3), and the picks replace the register, as an
//! `AMONG` choice's do. The members are counted in slot order, whatever zone they are in. Each
//! pick but a certain one is one draw among the members still left (`Purpose::Pick`), staged as
//! one `Chance` row, so a replay, an undo and a fork give the same picks. Nobody chooses, so
//! nothing suspends.
//!
//! Cost: none when absent (only that mode routes here); present, one pass over the register a
//! draw and one frame write per 64 slots that changed.
//!
//! Design: [03 "Randomness"](../../../../../docs/hld/03-events-journal.md#randomness) and the op
//! catalogue in [02](../../../../../docs/hld/02-ir-program-filters.md).

use gx_prog::op::{Arg, Opcode};
use gx_state::event::{EmitStore, Event, Purpose};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};

/// Words of 64 slots a set register can have.
const WORDS: usize = gx_state::store::n8::S.div_ceil(64);

impl Exec<'_> {
    /// Leaves `n` members of set register `reg`, picked at random, in it (module docs).
    pub(super) fn random_among<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (log, chance): (&mut L, &mut C),
        (reg, seat, n): (u8, u8, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = Opcode::ChooseRandom;
        self.need_flush(pc)?;
        let (t, base) = self.set_reg(g, Arg::Imm(u16::from(reg)), pc, op)?;
        let mut left = [0u64; WORDS];
        let mut h = 0u32;
        for (w, x) in left.iter_mut().enumerate().take(t.len.div_ceil(8)) {
            *x = Self::word(g, base + 8 * w);
            h += x.count_ones();
        }
        if u32::from(n) >= h {
            return Ok(());
        }
        let mut picked = [0u64; WORDS];
        for i in 0..u32::from(n) {
            if self.staged + 2 >= self.work.staged.len() {
                self.flush::<J, L, G>(g, d, log, pc)?;
            }
            let bound = h - i;
            let (x, next) = self.chance(g, chance, Purpose::Pick, bound, pc)?;
            let row = Event::chance(0, Purpose::Pick, bound, x, C::FLAG).with_seat(seat);
            self.stage(row, pc)?;
            self.commit(0, next);
            // Engine point (CR 608.2d): wrong, the first member left is taken, whatever was drawn.
            let x = if gx_state::mutant::on("random-pick-takes-first") {
                0
            } else {
                x
            };
            let (w, bit) = nth(&left, x).ok_or(ExecError::Operand { pc, op })?;
            if let (Some(l), Some(p)) = (left.get_mut(w), picked.get_mut(w)) {
                *p |= bit;
                // Engine point (CR 608.2c): wrong, a member already picked can be drawn again.
                if !gx_state::mutant::on("random-pick-repeats") {
                    *l &= !bit;
                }
            }
        }
        self.flush::<J, L, G>(g, d, log, pc)?;
        for (w, x) in picked.iter().enumerate().take(t.len.div_ceil(8)) {
            Self::put_word::<J, L, G>(g, d, log, base + 8 * w, *x, pc)?;
        }
        Ok(())
    }
}

/// The word and the bit of the `x`-th slot of `set`, counted from 0.
fn nth(set: &[u64; WORDS], mut x: u32) -> Option<(usize, u64)> {
    for (w, &bits) in set.iter().enumerate() {
        let n = bits.count_ones();
        if x >= n {
            x -= n;
            continue;
        }
        let mut bits = bits;
        for _ in 0..x {
            bits &= bits - 1;
        }
        return Some((w, bits.isolate_lowest_one()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{WORDS, nth};

    #[test]
    fn the_nth_slot_is_counted_across_words() {
        let mut set = [0u64; WORDS];
        set[0] = 0b1010;
        set[1] = 0b1;
        assert_eq!(nth(&set, 0), Some((0, 0b10)));
        assert_eq!(nth(&set, 1), Some((0, 0b1000)));
        assert_eq!(nth(&set, 2), Some((1, 1)));
        assert_eq!(nth(&set, 3), None);
    }
}
