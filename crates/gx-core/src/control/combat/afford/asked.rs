//! `gx-core::control::combat::afford::asked`: whether a cost to attack or block can be paid, asked of
//! the packed payment search (CR 508.1h to 508.1j, 509.1d to 509.1f).
//!
//! The one place where combat asks: the attacks of a listing, the blocks, and a payment window that
//! may be given up. The cost is mana alone ([`Of::Mana`]). Declared attackers are tapped before it is
//! paid (CR 508.1f), so the search sees them tapped, on the game itself ([`tapped::once`]).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md), "Flow".

use gx_prog::spell::Pips;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::tapped::{self, Taps};
use super::{Slots, is_zero};
use crate::control::question::packed::{Of, steps};
use crate::control::{Ctx, GameStore, StepError, activate, admit};
use crate::cost::PipCost;
use crate::payment::search::Answer;

/// Whether `seat` can pay `need` once the attackers `taps` are tapped, which means `how` for the board
/// it is paid on. `None` where the search has no answer: it stopped at a limit, does not hold the
/// board, or a replacement effect watches taps and they may stay untapped (CR 614.1).
#[cold]
#[inline(never)]
pub(in crate::control::combat) fn payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (how, taps): (Taps, &Slots),
    need: &Pips,
) -> Result<Option<bool>, StepError> {
    if is_zero(need) {
        return Ok(Some(true));
    }
    // Engine point (wrong): the board is looked at before the attackers tap.
    let before = gx_state::mutant::on("attack-cost-judged-before-the-tap");
    // Every other wrong engine breaks the judge or the count, which answer where the search does not.
    if how == Taps::Watched || gx_state::mutant::any() && !before {
        return Ok(None);
    }
    let admit = admit::combat_tax(cx);
    // What plain sources surely pay needs no search, and no tap while nothing reads one.
    if how == Taps::Unread {
        let bar = activate::Bar::NONE.keeping(taps);
        let (helps, eats) = (activate::Helps::NONE, activate::Eats::default());
        if activate::surely(cx, seat, &bar, helps, (&need.wide(), admit), &eats)? {
            return Ok(Some(true));
        }
    }
    let tap = if before {
        &[0; activate::SLOT_WORDS]
    } else {
        taps
    };
    tapped::once(cx, tap, |cx| {
        let of = Of::Mana {
            total: *need,
            admit,
        };
        let said = steps::ask(cx, seat, of).map(|(said, _)| said.told.answer);
        Ok(match said {
            Ok(Answer::Yes) => Some(true),
            Ok(Answer::No) => Some(false),
            Ok(Answer::Limit(_)) | Err(_) => None,
        })
    })
}
