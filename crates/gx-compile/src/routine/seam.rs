//! The planned M1T and M1-IR2 effects, routed to the stub of the lane that
//! builds each (seam M1T-IR, #1893; seam M1-IR2).

use super::{Compiled, Refusal, Text, cast_permit, hidden, put_from_hand, reflexive};
use super::{sacrifice_any, shield};
use gx_ir::effect::Effect;

/// Compile one of the planned effects through its own module.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::MayCastThisTurn(o) => cast_permit::line(*o, c, t),
        Effect::CreateShield(x) => shield::line(x, c, t),
        Effect::PlayHidden { link } => hidden::line(*link, c, t),
        Effect::Reflexive { after, body } => reflexive::line(*after, body, c, t),
        Effect::SacrificeAny { players, set } => sacrifice_any::line(*players, set, c, t),
        Effect::PutFromHand {
            filter,
            upto,
            tapped,
        } => put_from_hand::line(filter, *upto, *tapped, c, t),
        // M1L-21 (seam M1-IR2): CR 111.1, 614.1d; built by that lane.
        Effect::CreateTokensTapped(_) => Err("engine:create tokens tapped not built".into()),
        // M1S-11 (seam M1-IR2): CR 610.3a; built by that lane.
        Effect::ReturnAfter { .. } => Err("engine:return after not built".into()),
        _ => Err("engine:not a planned effect".into()),
    }
}
