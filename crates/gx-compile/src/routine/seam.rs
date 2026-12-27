//! The planned M1T and M1-IR2 effects, routed to the stub of the lane that
//! builds each (seam M1T-IR, #1893; seam M1-IR2).

use super::{Compiled, Refusal, Text, cast_permit, hidden, populate, proliferate};
use super::{m1z_8, m1z_9, sacrifice_any, shield, tokens};
use super::{put_from_hand, reflexive};
use gx_ir::effect::Effect;

mod amass;
mod explore;
mod gain_control;
mod owners;

/// Compile one of the planned effects through its own module.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::MayCastThisTurn(o) => cast_permit::line(*o, c, t),
        Effect::TurnRule(r) => super::turn_rule::line(r, false, t),
        Effect::CreateShield(x) => shield::line(x, c, t),
        Effect::PreventNext { to, amount } => shield::prevent_next(to, amount, None, c, t),
        Effect::PreventNextFromChosenSource { sources, to } => {
            shield::prevent_next_from_chosen_source(sources, to.as_ref(), None, c, t)
        }
        Effect::RedirectNext { shield, dest } => shield::redirect_next(shield, *dest, c, t),
        Effect::PlayHidden { link } => hidden::line(*link, false, t),
        Effect::Reflexive { after, body } => reflexive::line(*after, body, c, t),
        Effect::SacrificeAny { players, set } => sacrifice_any::line(*players, set, c, t),
        Effect::Proliferate(p) => proliferate::line(p, c, t),
        // CR 701.36a (#2369): the player copies a creature token they control.
        Effect::Populate(p) => populate::line(p, c, t),
        Effect::PutFromHand {
            filter,
            upto,
            tapped,
        } => put_from_hand::line(filter, *upto, *tapped, c, t),
        Effect::CreateTokensTapped(k) => tokens::line_tapped(k, c, t),
        Effect::CreateTokensSized(k, (p, n)) => tokens::line_sized(k, (p, n), c, t),
        Effect::ReturnAfter { objects, until } => super::until::returned(objects, *until, t),
        Effect::BecomeMonarch(p) => {
            let s = super::player(p, t)?;
            t.lines.push(format!("DESIGNATE {s}, #0, #0"));
            Ok(())
        }
        // CR 727.2: designation 1 is the initiative; the engine hands it over (`exec::status`).
        Effect::TakeInitiative(p) => {
            let s = super::player(p, t)?;
            // Test-only wrong compile: the monarch designation (`mutant::cr_compile_d`).
            let id = u8::from(!crate::toggle::on("take-initiative-makes-monarch"));
            t.lines.push(format!("DESIGNATE {s}, #{id}, #0"));
            Ok(())
        }
        Effect::KeepPlayer(p) => super::players::kept::add(p, t),
        // CR 701.49a: the engine moves the marker or starts a dungeon (`exec::venture`);
        // the quality is 0 until a venture names its dungeon (CR 701.49d).
        Effect::Venture(p) => {
            let s = super::player(p, t)?;
            t.lines.push(format!("VENTURE {s}, #0"));
            Ok(())
        }
        // CR 508.7, 118.12 (seam M1Z-3): built by M1Z-8 and M1Z-9.
        Effect::ReselectAttack(o) => m1z_8::line(*o, c, t),
        Effect::TapAnyNumber { set, bind } => m1z_9::line(set, *bind, c, t),
        // SB-CTYPE (CR 608.2d, 205.3m): cards chunk 13.
        Effect::ChooseCreatureType => super::choose_type::line(t),
        // RS-701-44 (CR 701.44a, 701.44c): rules sub-orch run 37.
        Effect::Explore(o) => explore::line(*o, c, t),
        // RS-701-47 (CR 701.47a): rules sub-orch run 37.
        Effect::Amass { n, .. } => amass::line(n, c, t),
        // CR 613.1b (#2913): each player gains control of what they own.
        Effect::OwnersGainControl(f) => owners::line(f, c, t),
        // CR 613.1b, 608.2c (#4578): a player gains control of a permanent; if they do, `then`.
        Effect::GainControlThen(to, on, then) => gain_control::line(*to, *on, then, c, t),
        // CR 701 (#2379): keyword actions the engine performs as one action.
        Effect::KeywordAct(a) => super::keyword_act::line(a, c, t),
        _ => Err("engine:not a planned effect".into()),
    }
}

/// The refusal for an effect whose seam has landed but whose lane has not built
/// it yet, refused by name.
pub(super) fn unbuilt(e: &Effect) -> crate::filter::Refusal {
    match e {
        Effect::Prepare(_) | Effect::Unprepare(_) => "engine:prepare",
        // CR 701.21a (seam M1L-21b): built by M1L-21b.
        Effect::SacrificeN { .. } => "engine:sacrifice n not built",
        _ => "compile:unbuilt",
    }
    .into()
}
