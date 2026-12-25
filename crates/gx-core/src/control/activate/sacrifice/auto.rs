//! `gx-core::control::activate::sacrifice::auto`: what automatic payment does in place of a step of
//! its rules that surely loses the payment (CR 601.2g, 601.2h, 118.3; #6746).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! The rules pick one costly source at a time and count the rest with one walk, which can give one
//! object to two costs. So the payment judge is asked whether the payment survives the pick. Only a
//! sure no changes it: nothing the player could do after it would pay, so any other step is better.
//! Yes or not known, the pick stands. One that takes the player's last life never does.

use gx_prog::spell::{Ability, Leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Bar, SLOT_WORDS, chosen, costs::Who};
use super::judged::{after, asked, dead};
use crate::control::question::{Change, hand::has};
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::cost::WidePips;
use crate::judge::{Answer, Yield};

/// The part of what one question may spend that a step of automatic payment has: a payment has many
/// steps.
const PART: u32 = 8;

/// Engine point (wrong): what automatic payment's rules pick stands, though the payment is undone.
fn unasked() -> bool {
    gx_state::mutant::on("autopay-judge-unasked")
}

/// The step automatic payment takes for the payment of the top frame, of which its rules pick `pick`:
/// that one, or the first of the judge's plan where nothing pays after `pick` or it takes the last
/// of the player's life. `None` leaves it to the player: the plan begins with help that is no mana
/// ability, or every plan takes the last point of life (CR 119.4, 704.5a).
#[cold]
#[inline(never)]
pub(crate) fn instead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (u8, &WidePips, u128),
    pick: (u16, u8),
) -> Result<Option<(u16, u8)>, StepError> {
    let Some(f) = cx.top().filter(|_| !unasked()) else {
        return Ok(Some(pick));
    };
    let Some(a) = asked(cx, f, who, Yield::default()).map(|a| a.share(PART)) else {
        return Ok(Some(pick));
    };
    // Engine point (wrong): automatic payment takes the last point of life.
    let takes = gx_state::mutant::on("autopay-spends-the-last-life");
    let ends = |(slot, i): (u16, u8)| !takes && a.takes_all_life(slot, i);
    if !ends(pick) && after(cx, &a, (who.0, pick.0, pick.1), 1)? != Answer::No {
        return Ok(Some(pick));
    }
    let keep = Change {
        life: a.has().1.min(u32::from(!takes)),
        ..Change::default()
    };
    if let Ok(way) = a.way(&keep) {
        let late = |s: &crate::judge::Step| {
            let u = a.facts().uses.get(usize::from(s.by));
            u.is_some_and(|u| u.late)
        };
        let first = way.plan().steps().first().filter(|s| !late(s));
        let first = first.and_then(|_| way.act(0));
        return Ok(first.map(|n| (n.slot, n.ability)).filter(|&n| !ends(n)));
    }
    let last = ends(pick) || keep.life != 0 && a.way(&Change::default()).is_ok();
    Ok((!last).then_some(pick))
}

/// The object automatic payment gives up for leg `l` of the cost of the mana ability `ab` in frame
/// `f`, of which its rules pick `pick`: that one, or the best by the same rules of those the judge
/// does not refuse, where it refuses `pick` ([`dead`], CR 601.2g, 118.3).
#[cold]
#[inline(never)]
pub(in super::super) fn object<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    (who, bar): (Who, &Bar),
    pick: u16,
) -> Result<u16, StepError> {
    if unasked() {
        return Ok(pick);
    }
    let dead: Option<[u32; SLOT_WORDS]> = dead(cx, f, (ab, l), None)?;
    let Some(dead) = dead.filter(|d| has(d, pick)) else {
        return Ok(pick);
    };
    let other = chosen::victim_but(cx, l, who, bar, (0, Some(&dead)))?;
    Ok(other.map_or(pick, |p| p.slot))
}
