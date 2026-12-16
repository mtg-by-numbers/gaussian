//! `gx-core::control::cast::divide`: a divided spell whose amount is read as
//! it is cast (CR 601.2d, 208.1; `gx_prog::spell::DIVIDE_MAX_POWER`).
//!
//! "N damage divided as you choose among any number of target creatures,
//! where N is the greatest power among creatures you control": the amount is
//! the greatest power among the creatures the caster controls, read while the
//! targets and shares are announced (nothing changes between 601.2c and
//! 601.2d). Each target takes at least 1 (CR 601.2d), so no more targets are
//! chosen than the amount: at the target stage only `DONE` follows the
//! target that makes their number equal it (an amount of 0 chooses none).
//!
//! Cost: a spell whose `divide` has no [`DIVIDE_READ`] bit pays one test.

use gx_prog::spell::{DIVIDE_MAX_POWER, DIVIDE_READ, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::{Ctx, GameStore, StepError};

/// The amount `spell` divides when `seat` casts it (CR 601.2d): its constant,
/// or the number it reads now.
pub(in crate::control) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<u16, StepError> {
    if spell.divide & DIVIDE_READ == 0 {
        return Ok(spell.divide);
    }
    if spell.divide != DIVIDE_MAX_POWER {
        return Ok(0);
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let mut most = 0i16;
    for (i, s) in r.slots.iter().enumerate() {
        if s.zone == bf
            && s.status & status::PHASED_OUT == 0
            && chars::get(&v, i).is_some_and(|e| e.controller() == seat)
        {
            most = most.max(chars::power(&v, i).unwrap_or(0));
        }
    }
    Ok(u16::try_from(most).unwrap_or(0))
}

/// Whether target `i` of stack object `o` may not be chosen: the spell reads
/// its amount and the targets before `i` already number it (CR 601.2d). Only
/// `DONE` is then offered or taken.
pub(super) fn capped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    o: ObjRef,
    seat: u8,
    i: usize,
) -> Result<bool, StepError> {
    if spell.divide & DIVIDE_READ == 0 || gx_state::mutant::on("divide-read-uncapped") {
        return Ok(false);
    }
    let chosen = super::targets_of(cx.g, o, i.min(8))
        .iter()
        .take(i)
        .filter(|&&t| t != crate::exec::UNCHOSEN)
        .count();
    Ok(chosen >= usize::from(total(cx, spell, seat)?))
}
