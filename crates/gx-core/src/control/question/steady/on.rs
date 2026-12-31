//! `gx-core::control::question::steady::on`: whether what is on stays on while a cost is paid (CR
//! 601.2g, 602.5b).
//!
//! A cost that gives something up could end the condition of a mana ability. One that counts
//! permanents by what they are ("activate only if you control an artifact") goes on where enough are
//! left without all that any cost in the question could take, and no effect ends with what goes.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::super::activate::question::{leaving, outlasts};
use super::super::super::cast::convoke::spent;
use super::super::super::{Ctx, GameStore};
use super::super::hand::mark;
use super::super::{Asked, Hand, Skip, holding};
use super::turns;

/// Notes which abilities in `a` keep their conditions, whatever a cost in `a` or in `hand` takes;
/// whether all do.
#[cold]
#[inline(never)]
pub(in crate::control::question) fn lasts<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    hand: Option<&Hand>,
    a: &mut Asked,
) -> Result<bool, Skip> {
    // Engine point (wrong): whatever is given up could end any condition.
    if gx_state::mutant::on("judge-condition-ends-with-any-cost") || turns(cx, seat, a) {
        return Ok(false);
    }
    let mut gone = leaving(a);
    if let Some(h) = hand {
        gone.iter_mut().zip(&h.leaves).for_each(|(g, l)| *g |= l);
    }
    // What was tapped to help pay is not relied on: which of its colours it pays for can hang on this
    // very answer.
    if a.spent != 0 {
        let r = cx.g.regions();
        let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
        let spent = |s: &&u16| spent::has(&r, a.spent, usize::from(**s));
        field.iter().filter(spent).for_each(|&s| mark(&mut gone, s));
    }
    // CR 611.3b: with the source of an effect a permanent could stop being what is counted.
    let holding = holding(cx, seat, a.tells())?;
    if gone.iter().zip(&holding).any(|(g, h)| g & h != 0) {
        return Ok(false);
    }
    let mut all = true;
    for i in 0..a.n {
        let (Some(iffy), Some(u)) = (a.iffy.get(i).copied(), a.uses.get(i)) else {
            break;
        };
        let slot = a.objs.get(usize::from(u.obj)).copied();
        if iffy == 0 {
            continue;
        }
        let on = slot.map_or(Ok(false), |s| outlasts(cx, (seat, s), &gone))?;
        all &= on;
        if let Some(to) = a.iffy.get_mut(i).filter(|_| on) {
            *to = 0;
        }
    }
    Ok(all)
}
