//! `gx-core::control::combat::afford::first`: a cost paid with the plain sources first, so that what
//! their taps turn on pays the rest (CR 508.1i, 509.1e, 602.5b, 605.3a, 611.3a).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_prog::op::Opcode;
use gx_prog::spell::{Ability, Pips};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Slots, tap_slot, tapped};
use crate::control::{Ctx, GameStore, StepError, activate, admit};
use crate::mana::{self, Supply};

/// Whether `seat` could pay `need` if it first taps, for mana, every permanent that does nothing
/// else for it. The board is the one it pays on. A no is not certain: it may be right to tap only
/// some of them.
#[cold]
#[inline(never)]
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    need: &Pips,
) -> Result<bool, StepError> {
    let plain = sources(cx, seat)?;
    if plain.iter().all(|&w| w == 0) {
        return Ok(false);
    }
    let rest = plain.map(|w| !w);
    let mut made = Supply::of([0; unit::CELLS]);
    activate::try_potential_into_without(cx, seat, (rest, None), &mut made)?;
    let pool = mana::pool(cx.g, seat);
    let said = tapped::once(cx, &plain, |cx| {
        let mut s = Supply::of([0; unit::CELLS]);
        activate::try_potential_into(cx, seat, &mut s)?;
        add(&mut s, &made, &pool);
        Ok(Some(mana::pays(&s, need, admit::combat_tax(cx))))
    })?;
    Ok(said == Some(true))
}

/// Adds the units of `made` to `s`, but not those of `pool`, which both have.
fn add(s: &mut Supply, made: &Supply, pool: &[u32; unit::CELLS]) {
    for &w in made.cells.iter().filter(|&&w| unit::count(w) != 0) {
        let key = unit::key_of(w);
        let mut had = pool.iter().filter(|&&c| unit::key_of(c) == key);
        let had = had.next().map_or(0, |&c| unit::count(c));
        let more = unit::count(w).saturating_sub(had).min(0xff);
        mana::merge(&mut s.cells, u32::from(key) | u32::from(more) << 16);
    }
    let of = &made.flex;
    let units = of.keys.iter().zip(&of.masks).zip(&of.counts);
    for ((&key, &mask), &n) in units.take(usize::from(of.len)) {
        for _ in 0..n {
            s.flex.push_counted(key & 0x00ff, mask);
        }
    }
}

/// The untapped permanents of `seat` whose mana abilities can all be activated, cost `{T}` alone and
/// do no more than add printed mana.
fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Slots, StepError> {
    let mut plain = [0; activate::SLOT_WORDS];
    activate::each(cx, seat, true, |cx, slot| {
        let mut want = activate::mana_mask(cx, slot)?;
        let mut all = want != 0;
        while want != 0 && all {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
            all = match ab.filter(|ab| ab.mana) {
                Some(ab) => only_adds(&ab) && activate::try_ready(cx, seat, slot, &ab, true)?,
                None => true,
            };
        }
        if all {
            tap_slot(&mut plain, slot);
        }
        Ok(true)
    })?;
    Ok(plain)
}

/// Whether `ab` costs `{T}` alone and does no more than add printed mana.
fn only_adds(ab: &Ability<'_>) -> bool {
    use gx_prog::op::{Arg, Instr};
    let printed = |op| {
        let Ok(i) = Instr::decode(op) else {
            return false;
        };
        let adds = i.op == Opcode::AddMana && !matches!(i.args.get(1), Some(Arg::Reg(_)));
        adds || matches!(i.op, Opcode::ChooseValue | Opcode::Ret)
    };
    let free = ab.costs.is_empty() && ab.cost == [0; 8];
    ab.tap && free && ab.effect.ops.iter().all(|&op| printed(op))
}
