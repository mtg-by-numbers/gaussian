//! Day and night at the untap step (CR 502.2, 703.4b, 732.2): the turn-based
//! action after phasing and before the permanents untap. It reads the spells
//! the previous turn's active seat cast, which `TurnBegin` left in the store
//! header, and proposes one `SetFace{day-night}` when the designation changes
//! (design: `docs/hld/11-copy-faces.md`, "Day and night"). A game that is
//! neither day nor night is left alone (732.2c).

use super::step::propose_one;
use super::{Ctx, GameStore, StepError};
use gx_state::event::emit::face_change::{self, day_night};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// What the check turns the designation into, if it changes: day to night
/// after a turn whose active seat cast no spell (732.2a), night to day after
/// one that cast two or more (732.2b).
pub(crate) fn next(now: u8, prev_cast: u8) -> Option<u8> {
    match now {
        day_night::DAY if prev_cast == 0 => Some(day_night::NIGHT),
        day_night::NIGHT if prev_cast >= 2 => Some(day_night::DAY),
        _ => None,
    }
}

/// CR 732.2: the check, run once in each untap step.
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    if !super::choose::has(cx.live_mask(), super::step::active(cx.g)) {
        return Ok(());
    }
    let (mut now, mut cast) = {
        let h = &*cx.g.regions().header;
        (h.day_night, h.spells_prev_active)
    };
    // Engine points (wrong engines of the scenarios in `scenarios/732`).
    // The check forgets what the previous turn's active seat cast.
    if gx_state::mutant::on("night-ignores-previous-turn") && now == day_night::NIGHT {
        cast = 0;
    }
    // One spell is taken for none.
    if gx_state::mutant::on("day-turns-at-one-spell") && cast == 1 {
        cast = 0;
    }
    // A game that is neither is taken for day.
    if gx_state::mutant::on("neither-turns-night") && now == day_night::NEITHER {
        now = day_night::DAY;
    }
    if let Some(to) = next(now, cast) {
        let ev = Event::new(K::SetFace, 0)
            .with_c(u32::from(to))
            .with_cause(face_change::DAY_NIGHT);
        propose_one(cx, at, ev)?;
    }
    Ok(())
}
