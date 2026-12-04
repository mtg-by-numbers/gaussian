//! The planned M1T and M1-IR2 effects, routed to the stub of the lane that
//! builds each (seam M1T-IR, #1893; seam M1-IR2).

use super::{Compiled, Refusal, Text, cast_permit, hidden, proliferate, put_from_hand, reflexive};
use super::{sacrifice_any, shield, tokens};
use gx_ir::effect::Effect;

/// Compile one of the planned effects through its own module.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::MayCastThisTurn(o) => cast_permit::line(*o, c, t),
        Effect::CreateShield(x) => shield::line(x, c, t),
        Effect::PlayHidden { link } => hidden::line(*link, c, t),
        Effect::Reflexive { after, body } => reflexive::line(*after, body, c, t),
        Effect::SacrificeAny { players, set } => sacrifice_any::line(*players, set, c, t),
        Effect::Proliferate(p) => proliferate::line(p, c, t),
        Effect::PutFromHand {
            filter,
            upto,
            tapped,
        } => put_from_hand::line(filter, *upto, *tapped, c, t),
        // SK-CHOOSE: the lane that builds it replaces this refusal.
        Effect::ChooseMove { .. } => Err("engine:choose move not built".into()),
        Effect::CreateTokensTapped(k) => tokens::line_tapped(k, c, t),
        Effect::ReturnAfter { objects, until } => {
            crate::effects::return_after(objects, *until, c, t)
        }
        _ => Err("engine:not a planned effect".into()),
    }
}
