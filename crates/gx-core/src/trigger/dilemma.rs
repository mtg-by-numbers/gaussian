//! `gx-core::trigger::dilemma`: facing a dilemma (CR 700.17). A player faces
//! one whenever they choose one or more modes for a spell or ability: the
//! chooser, who is not always the controller (CR 700.2e), takes one on the
//! seat's `DILEMMAS` tally and one `Act` row of action `DILEMMA` is observed
//! for the "faces a dilemma" triggers ([`super::program`]). One per spell or
//! ability, however many modes it names. The write is inside the cast's or
//! the activation's undo mark, so an abandoned cast leaves no tally. Design:
//! [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").
//!
//! Cost: a program that reads no dilemma pays one length test at a mode
//! choice, which is not a hot path.

use gx_prog::spell::tally::DILEMMAS;
use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, GameStore, StepError};

/// `seat` has chosen the modes of a spell or ability (CR 700.17), for a
/// program that reads the tally or has a dilemma trigger.
pub(crate) fn record<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    if cx.env.derive.prog.tally_clamp().of(usize::from(DILEMMAS)) == 0 {
        return Ok(());
    }
    // Wrong engine (point `dilemma-uncounted`): the modes were chosen, nothing is faced.
    if gx_state::mutant::on("dilemma-uncounted") {
        return Ok(());
    }
    super::becomes_target::tally::<J, L, G>(cx.g, cx.d, cx.log, (seat, DILEMMAS), 1)
        .map_err(super::step_error)?;
    let row = Event::new(K::Act, 0)
        .with_seat(seat)
        .with_cause(act_kind::DILEMMA);
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let env = &mut *cx.env;
    super::observe_batch::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &[row])
        .map_err(super::step_error)
}
