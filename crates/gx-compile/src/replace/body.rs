//! `gx-compile::replace::body`: damage that is replaced, or prevented whole, and what happens
//! then ([`DamageBody`]; CR 614.1a, 614.6, 615.5).
//!
//! One damage row whose routine names a body row of the face (`gx_prog::repl::body`,
//! `Program::repl_body`). A row with a token takes the next rider index as an exile rider does,
//! and the program build puts the token's card id in its place. The engine runs the steps right
//! after the damage is replaced (`gx-core::replace::body`).

use super::{ProgFilters, ReplDef, filter, flags, routine};
use crate::filter::{Refusal, Subtypes};
use crate::routine::counter;
use crate::routine::m1p::dmgrepl_any;
use gx_ir::effect::{Effect, ExiledGain};
use gx_ir::shield::{
    BodyAct, BodyNumber, BodyOn, BodyStep, BodyWhen, DamageBody, DamageClass, ShieldTextOf,
};
use gx_prog::repl::body::{BODY, BODY_TOKENS, Body, STEPS, Step, act, number as code, on, when};

/// Pushes the row of `b` onto `out`: one for the objects and the players together, or one each
/// where no code names both (damage goes to one of them).
pub(super) fn rows(
    b: &DamageBody,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let source = dmgrepl_any::source_code(&b.sources, b.kind == DamageClass::Combat, pf)?;
    let affected = dmgrepl_any::recipients(b.objects.as_ref(), b.players.as_ref(), |f| pf.code(f))?;
    // The engine has no place for these behind damage (`gx-core::replace::body::after`).
    if (b.steps.iter()).any(|s| matches!(s.act, BodyAct::Draw | BodyAct::GainLife)) {
        return Err("engine:replacement body act".into());
    }
    let routine = number(b.prevents, &b.steps, out, pf)?;
    if let Some(body) = pf.bodies.as_mut().and_then(|b| b.last_mut()) {
        (body.when, body.than) = applies(b.when);
    }
    if routine::arg(routine) >= BODY_TOKENS && affected.len() > 1 {
        return Err("engine:replacement body tokens".into());
    }
    let flags = if b.prevents { flags::PREVENTION } else { 0 };
    out.extend(affected.into_iter().map(|affected| ReplDef {
        affected,
        source,
        ..dmgrepl_any::template(b.kind, flags, routine)
    }));
    Ok(())
}

/// The code of the damage a body applies to, and the amount it compares with.
fn applies(w: BodyWhen) -> (u8, u8) {
    match w {
        BodyWhen::Always => (when::ALWAYS, 0),
        BodyWhen::AtLeast(n) => (when::AT_LEAST, n),
        BodyWhen::AtMost(n) => (when::AT_MOST, n),
        BodyWhen::SharesColour => (when::SHARES_COLOUR, 0),
        BodyWhen::BelowSet => (when::BELOW_SET, 0),
    }
}

/// The routine of a new body row of `steps` on the face whose rows so far are `out`.
pub(super) fn number(
    prevents: bool,
    steps: &[BodyStep],
    out: &[ReplDef],
    pf: &mut ProgFilters<'_>,
) -> Result<u16, Refusal> {
    let rider = out.iter().map(|d| routine::riders(d.routine)).sum();
    let mut body = Body::of(prevents);
    if steps.len() > STEPS {
        return Err("engine:replacement body steps".into());
    }
    for (to, s) in body.steps.iter_mut().zip(steps) {
        *to = step(s, rider, &mut pf.run, pf.st)?;
    }
    let tokens = body.steps.iter().filter(|s| s.act == act::TOKENS).count();
    if tokens > 1 {
        return Err("engine:replacement body tokens".into());
    }
    // The faces of a routine's tokens have no place among a permanent's riders.
    if tokens != 0 && pf.made {
        return Err("engine:replacement body tokens of an effect".into());
    }
    push(body, if tokens == 0 { BODY } else { BODY_TOKENS }, pf)
}

/// Compiles `moved`, a move that goes to exile instead, and has its row followed by `steps` (CR 614.6). Refused
/// by name: what the engine does not stage behind a move (`gx-core::replace::body::behind_move`).
pub(super) fn behind_move(
    moved: &gx_ir::ability::Repl,
    steps: &[BodyStep],
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let ok = |s: &BodyStep| match s.act {
        BodyAct::Put(_, BodyOn::Affected) | BodyAct::GainLife => s.times == 0,
        BodyAct::Put(_, BodyOn::Source) => true,
        BodyAct::Run(_) => true,
        _ => false,
    };
    if !steps.iter().all(ok) {
        return Err("engine:replacement body act".into());
    }
    if steps.iter().any(links) {
        crate::routine::linked::linked_behind(|| super::row(moved, out, pf))?;
    } else {
        super::row(moved, out, pf)?;
    }
    let moved = out.last_mut().filter(|d| d.routine == EXILED);
    let moved = moved.ok_or("engine:replaced move destination")?;
    let named = number(false, steps, &[], pf)?;
    moved.routine = gx_prog::repl::body::moved((routine::arg(named) & 0xFF) as u8);
    Ok(())
}

/// The routine of a made row about damage that has the text `then` followed (CR 614.1a, 615.5): the one step of a
/// new body row behind a shield, or, where the damage is `dealt` as it is, the step after that one.
pub(crate) fn beside_damage(
    then: &gx_ir::shield::ShieldText,
    dealt: bool,
    pf: &mut ProgFilters<'_>,
) -> Result<u16, Refusal> {
    let on = match then.about {
        ShieldTextOf::Target(_) if dealt => return Err("engine:text beside damage".into()),
        ShieldTextOf::Target(_) => on::KEPT,
        ShieldTextOf::DamageSource => on::DAMAGE_SOURCE,
    };
    let text = Step {
        act: act::RUN,
        on,
        times: 1,
        prevented: !dealt,
        what: u16::from(pf.run.take().ok_or("engine:replacement body routine")?),
        ..Step::NONE
    };
    let mut body = Body::of(!dealt);
    if dealt {
        let stays = Step {
            act: act::SET,
            times: 1,
            ..Step::NONE
        };
        body.steps = [stays, text];
        return push(body, BODY, pf);
    }
    body.steps[0] = text;
    let k = routine::arg(push(body, BODY, pf)?) & 0xFF;
    Ok(gx_prog::repl::body::shield(k as u8))
}

/// Whether step `s` is a text that links the card that moved to the source (CR 607.2a).
fn links(s: &BodyStep) -> bool {
    let link = |e: &Effect| matches!(e, Effect::ExiledGains(_, ExiledGain::Linked));
    matches!(&s.act, BodyAct::Run(b) if crate::walk::all(&b.effects).into_iter().any(link))
}

/// The routine of a made row that deals that much damage plus the number the row keeps (CR 107.3a, 614.1a).
pub(crate) fn plus_kept(pf: &mut ProgFilters<'_>) -> Result<u16, Refusal> {
    let mut body = Body::of(false);
    body.steps[0] = Step {
        act: act::MORE,
        on: on::YOU,
        times: 1,
        what: code::KEPT,
        ..Step::NONE
    };
    push(body, BODY, pf)
}

/// Whether the text of `r` itself links what it moves ([`links`]).
pub(crate) fn links_itself(r: &gx_ir::ability::Repl) -> bool {
    matches!(r, gx_ir::ability::Repl::MovedThen { then, .. } if then.iter().any(links))
}

/// The routine of "exile it instead" with nothing else.
const EXILED: u16 = routine::code(routine::REDIRECT, routine::ZONE_EXILE);

/// Whether the row `d` sends a move to exile instead.
pub(crate) fn exiles(d: &ReplDef) -> bool {
    d.routine == EXILED || routine::form(d.routine) == routine::EXILE_RIDER
}

/// Has the rows `out` that send a move to exile instead say what the card is exiled with, on a face that reads it
/// (CR 607.2a): one more step behind the move.
pub(crate) fn link(out: &mut [ReplDef], pf: &mut ProgFilters<'_>) -> Result<(), Refusal> {
    use gx_prog::repl::body::{is_moved, moved, row};
    let Some(what) = crate::routine::linked::written() else {
        return Ok(());
    };
    let step = Step {
        act: act::LINK,
        on: on::AFFECTED,
        fixed: 1,
        what: what.into(),
        ..Step::NONE
    };
    for d in out.iter_mut().filter(|d| exiles(d)) {
        // A card that is exiled in place of its own move is not one of those it exiles.
        if matches!(d.affected, filter::SELF | filter::SELF_ANYWHERE) {
            return Err("engine:linked exile of a replacement".into());
        }
        if d.routine == EXILED {
            let mut body = Body::of(false);
            body.steps[0] = step;
            d.routine = moved((routine::arg(push(body, BODY, pf)?) & 0xFF) as u8);
        } else if let Some(k) = row(d.routine).filter(|_| is_moved(d.routine)) {
            let body = pf.bodies.as_mut().and_then(|b| b.get_mut(usize::from(k)));
            let free = body.and_then(|b| b.steps.iter_mut().find(|s| s.act == act::NONE));
            *free.ok_or("engine:replacement body steps")? = step;
        } else {
            return Err("engine:linked exile of a replacement".into());
        }
    }
    Ok(())
}

/// The routine of a new body row that has the routine of the given trigger `k` run in place of a draw
/// (CR 614.11).
pub(super) fn run(k: u8, pf: &mut ProgFilters<'_>) -> Result<u16, Refusal> {
    let mut body = Body::of(false);
    body.steps[0] = Step {
        act: act::RUN,
        on: on::YOU,
        what: u16::from(k),
        ..Step::NONE
    };
    push(body, BODY, pf)
}

/// The routine of the new row `body`; `first` is the first code of its kind.
fn push(body: Body, first: u16, pf: &mut ProgFilters<'_>) -> Result<u16, Refusal> {
    let bodies = pf.bodies.as_mut().ok_or("engine:replacement body site")?;
    let k = u16::try_from(bodies.len()).map_err(|_| "engine:replacement bodies")?;
    if k >= BODY_TOKENS - BODY {
        return Err("engine:replacement bodies".into());
    }
    bodies.push(body);
    Ok(routine::code(routine::PREVENT, first | k))
}

/// The row of one step; `rider` is the next rider index of the face's tokens, `run` the row of the text that
/// is followed.
fn step(s: &BodyStep, rider: usize, run: &mut Option<u8>, st: &Subtypes) -> Result<Step, Refusal> {
    let (act, on, what) = match &s.act {
        BodyAct::Put(k, on) => (act::PUT, *on, u16::from(counter::of(*k, st)?)),
        BodyAct::Remove(k, on) => (act::REMOVE, *on, u16::from(counter::of(*k, st)?)),
        BodyAct::Mill(on) => (act::MILL, *on, 0),
        BodyAct::ExileTop(on) => (act::EXILE_TOP, *on, 0),
        BodyAct::Tokens(_) => {
            let rider = u16::try_from(rider).map_err(|_| "engine:replacement riders")?;
            (act::TOKENS, BodyOn::You, rider)
        }
        BodyAct::Draw => (act::DRAW, BodyOn::You, 0),
        BodyAct::GainLife => (act::GAIN, BodyOn::You, 0),
        BodyAct::DealerDraws => return Ok(of(s, act::DRAW, on::DEALER, 0)),
        BodyAct::Run(_) => {
            let k = run.take().ok_or("engine:replacement body routine")?;
            (act::RUN, BodyOn::You, u16::from(k))
        }
        BodyAct::Destroy => return Err("engine:destroyed instead of damaged".into()),
        BodyAct::Set => (act::SET, BodyOn::You, 0),
        // Counter kinds stand below the numbers, and 0 is one of them.
        BodyAct::SetTo(BodyNumber::Counters(_)) => return Err("engine:replacement body act".into()),
        BodyAct::SetTo(n) => (act::SET, whose(*n), read(*n, st)?),
        BodyAct::ShuffleIn => (act::SHUFFLE_IN, BodyOn::Affected, 0),
        BodyAct::Heal => (act::HEAL, BodyOn::Affected, 0),
        BodyAct::More(n) => (act::MORE, whose(*n), read(*n, st)?),
        BodyAct::PreventSome(n) => (act::PREVENT, whose(*n), read(*n, st)?),
    };
    let on = match on {
        BodyOn::You => on::YOU,
        BodyOn::Affected => on::AFFECTED,
        BodyOn::Source => on::SOURCE,
    };
    Ok(of(s, act, on, what))
}

/// Step `s` as `act` about `on`.
fn of(s: &BodyStep, act: u8, on: u8, what: u16) -> Step {
    Step {
        act,
        on,
        times: s.times,
        fixed: s.fixed,
        prevented: s.prevented,
        what,
    }
}

/// The code of the number `n` (`gx_prog::repl::body::number`).
fn read(n: BodyNumber, st: &Subtypes) -> Result<u16, Refusal> {
    Ok(match n {
        BodyNumber::Counters(k) => u16::from(counter::of(k, st)?),
        BodyNumber::Power => code::POWER,
        BodyNumber::Creatures => code::CREATURES,
    })
}

/// Whose number `n` is: one of the permanent is another number for another permanent.
fn whose(n: BodyNumber) -> BodyOn {
    match n {
        BodyNumber::Counters(_) | BodyNumber::Power => BodyOn::Source,
        BodyNumber::Creatures => BodyOn::You,
    }
}
