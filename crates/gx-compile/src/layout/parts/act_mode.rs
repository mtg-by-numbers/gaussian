//! `gx-compile::layout::parts::act_mode`: the activation conditions that ride
//! in a `leg::REQUIRES_CONTROL` leg's `n` as mode bits (CR 602.5b):
//! a this-turn tally against a constant (`tally::ACT_HISTORY`, CR 500.4),
//! "activate only during your turn" (`leg::YOUR_TURN`, CR 102.1) and a count
//! of every card in the activator's graveyard or hand (`leg::CARDS_IN`, with
//! `leg::IN_HAND` and `leg::EXACT`; CR 404.1, 402.1). The engine tests them
//! as the ability is offered (`gx-core::control::activate::costs::requires`).

use super::Refusal;
use gx_ir::ability::ActCond;
use gx_ir::filter::Zone;
use gx_prog::spell::{self, leg, tally};

/// The leg of a turn or card-count condition `c`; any other condition is
/// `act_cond`'s own arm, refused here as a program error.
pub(super) fn leg(c: &ActCond) -> Result<spell::Leg, Refusal> {
    // CR 602.5b, 500.4: a this-turn tally against a constant; the tally id
    // and comparison ride in the filter slot.
    if let ActCond::TurnHistory {
        who,
        history,
        cmp,
        n,
    } = c
    {
        let id = crate::routine::m1p::history::activation_tally(who, *history)?;
        return Ok(spell::Leg {
            kind: leg::REQUIRES_CONTROL,
            n: tally::ACT_HISTORY | u16::from(*n),
            filter: tally::history_filter(id, crate::routine::m1p::history::code(*cmp)),
        });
    }
    let n = match *c {
        ActCond::YourTurn => leg::YOUR_TURN,
        ActCond::YourUpkeep => leg::YOUR_TURN | leg::YOUR_UPKEEP,
        ActCond::CombatWindow(w) => {
            leg::YOUR_TURN | leg::COMBAT_WINDOW | u16::from(crate::casting::combat_window_code(w))
        }
        ActCond::MaxSpeed => leg::MAX_SPEED,
        ActCond::CardsIn { zone, n, exact } => {
            let z = match zone {
                Zone::Graveyard => 0,
                Zone::Hand => leg::IN_HAND,
                _ => return Err("engine:activation count zone".into()),
            };
            leg::CARDS_IN | z | if exact { leg::EXACT } else { 0 } | u16::from(n)
        }
        _ => return Err("compile:activation mode".into()),
    };
    Ok(spell::Leg {
        kind: leg::REQUIRES_CONTROL,
        n,
        filter: gx_prog::filter::Filter::ANY,
    })
}
