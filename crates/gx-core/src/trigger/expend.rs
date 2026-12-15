//! `gx-core::trigger::expend`: expending (CR 700.14). Paying a spell's mana
//! cost adds the mana spent to the seat's `CAST_MANA` tally and observes one
//! `Act` row of action `EXPEND` with the total before and after; an `Expend(n)`
//! trigger hears it when the total passes `n` ([`super::program`]). Mana an
//! ability costs is not counted. The write is inside the cast's undo mark, so
//! a cast that is abandoned leaves no tally. Design:
//! [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").

use gx_prog::spell::tally::CAST_MANA;
use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, GameStore, StepError};

/// Counts the `spent` units paid for a spell by `seat` (CR 601.2h, 700.14),
/// for a program that reads the tally.
pub(crate) fn record<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    spent: u32,
) -> Result<(), StepError> {
    if spent == 0 || cx.env.derive.prog.tally_clamp().of(usize::from(CAST_MANA)) == 0 {
        return Ok(());
    }
    let before = crate::exec::tally::read(cx.g, usize::from(seat), CAST_MANA).unwrap_or(0);
    super::becomes_target::tally::<J, L, G>(cx.g, cx.d, cx.log, (seat, CAST_MANA), spent)
        .map_err(super::step_error)?;
    let row = Event::new(K::Act, 0)
        .with_b(before)
        .with_c(before.saturating_add(spent))
        .with_seat(seat)
        .with_cause(act_kind::EXPEND);
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let env = &mut *cx.env;
    super::observe_batch::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &[row])
        .map_err(super::step_error)
}
