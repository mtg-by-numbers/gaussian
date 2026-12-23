//! `gx-core::control::activate::unit_pick`: which colours the question of one unit of a
//! mana ability lists while a cost is being paid (CR 601.2g, 605.3a, 106.1b; #6840).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana window".
//!
//! "Two mana in any combination of colours" is a choice for each unit. The window lists the
//! ability when some choice pays; each colour is then asked of the payment judge
//! ([`crate::judge`]): with the unit in the pool and the units still to come in any colour, can
//! the payment be finished? A colour is left out only on a clear no. All are listed where every
//! answer is no: the payment is stuck, and the window behind offers to abandon it.

use gx_prog::op::Opcode;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::potential::{each, yield_chosen};
use super::*;
use crate::control::FrameKind;
use crate::control::question;
use crate::judge::{Answer, Plan, Yield};

/// The options, as a mask, of the question the mana ability in frame `f` stopped for that
/// leave its payment payable; `None` when all are to be listed.
#[cold]
#[inline(never)]
pub(crate) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<u32>, StepError> {
    let Some(parent) = cx.frame(f.below) else {
        return Ok(None);
    };
    // Outside a payment every colour is as good (CR 605.3a). A "tapped for mana" row's
    // own question (`stage::FOR_MANA`) is not read here.
    let window = match parent.kind {
        FrameKind::Cast => crate::control::cast::stage::MANA,
        FrameKind::Activate => stage::MANA,
        _ => return Ok(None),
    };
    let paying = parent.pc == window && f.pc == stage::COMMIT;
    if !paying || gx_state::mutant::on("unit-pick-lists-every-colour") {
        return Ok(None);
    }
    let at = usize::from(f.at);
    let flags = cx.read(at + FLAGS, 1) as u8;
    let Some(ab) = frame_ability(cx, f).filter(|_| flags & flag::NO_STACK != 0) else {
        return Ok(None);
    };
    let snow = flags & flag::SOURCE_SNOW != 0;
    let Some(e) = each::shape(&ab, snow) else {
        return Ok(None);
    };
    // `CURSOR` is past the question asked: the choices after it are the units to come, the
    // mana ops up to the next are what each option adds, in option order.
    let next = usize::from(cx.read(at + CURSOR, 1) as u8);
    let rest = ab.effect.ops.get(next..).unwrap_or(&[]);
    let to_come = Yield {
        key: e.key,
        mask: e.mask,
        n: rest.iter().filter(|o| o.is(Opcode::ChooseValue)).count() as u8,
        ..Yield::default()
    };
    let src = (u16::from(unit::NO_TYPE), snow);
    let Ok(q) = question::window(cx, parent, to_come) else {
        return Ok(None);
    };
    let ops = rest.iter().take_while(|o| !o.is(Opcode::ChooseValue));
    let words = ops.filter_map(|&o| yield_chosen(o, ab.effect.consts, src));
    let (mut open, mut all) = (0u32, 0u32);
    for (i, w) in words.enumerate() {
        let mut plan = Plan::NONE;
        let a = q.with(w, &mut plan);
        // Engine point (wrong): what the judge does not know is a no.
        let no = a == Answer::No
            || (a != Answer::Yes && gx_state::mutant::on("unit-pick-in-doubt-hides"));
        all |= 1 << i;
        open |= u32::from(!no) << i;
    }
    Ok(Some(open).filter(|&m| m != 0 && m != all))
}
