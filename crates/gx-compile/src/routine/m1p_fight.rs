//! `gx-compile::routine::m1p_fight`: the M1P-12b lane's compile path, one
//! object fighting another (CR 701.14a, 701.14b, 701.14c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Fight { a, b }` | `SET_OP s4, s4, #0`; `SET_ADD s4, a, #0`; `SET_OP s5, s5, #0`; `SET_ADD s5, b, #0`; `FIGHT_EACH s4, s5` | 701.14a |
//! | either one `ObjRef::EventSubject` | the same, inside `routine::evmember`'s loop, the member in its place | 603.2, 608.2h |
//!
//! `FIGHT_EACH` (`gx-core::exec::damage::fight`) pairs the one member of each
//! set: each deals damage equal to its power to the other in one batch
//! (701.14a); a member gone from the battlefield or no longer a creature
//! deals and takes none (701.14b); an object fighting itself is paired with
//! itself and takes twice its power (701.14c). A body whose earlier lines
//! already use `s4` or `s5` refuses `shape:fight sets`.
//!
//! | `Effect::LoseGame(One(You))` | `LOSE_GAME ctx.controller` | 104.3e |
//! | `Effect::LoseGame(One(EventSubject))`, "that player loses the game" | `LOSE_GAME ctx.event_a` | 104.3e, 603.2 |
//! | `Effect::LoseGame(One(EnchantedBy(Source)))` | `GET r, ctx.self, ENCHANTED_PLAYER`; `LOSE_GAME r` | 104.3e, 303.4 |
//! | `Effect::LoseGame(One(Target(i)))` | `LOSE_GAME ctx.target[i]` | 104.3e, 115.1 |
//! | `Effect::WinGame(One(You))` | `WIN_GAME ctx.controller` | 104.2b |
//! | `Effect::ModesUnchosen { this_turn }` | none: [`mode_history`] | 700.2b, 603.3c |
//!
//! "You lose the game" stages the controller's departure (`gx-core::exec::
//! game_end`); any other player set refuses `engine:lose game players`.
//! "Choose one that hasn't been chosen [this turn]" emits no op: the
//! row's `mode_history` ([`mode_history`]) tells the engine to offer
//! only the modes not yet marked on the source, and to mark the one chosen
//! (`gx-core::control::trigger::targets`, `control::activate::modes`). It is legal only
//! as the first effect of a triggered or activated ability whose second and last is the modal effect
//! (`engine:modes unchosen` elsewhere).

use crate::filter::Refusal;
use crate::routine::guards::resolve_obj;
use crate::routine::{Compiled, Text, player};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_prog::spell::mode_history as hist;

/// The M1P-12b lane's compile path for an IR shape it has not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p fight not built".into())
}

/// The mode memory (`gx_prog::spell::mode_history`) of the row of a triggered or
/// activated ability with body `b`: `[ModesUnchosen, Modal]` names one, a body with
/// no `ModesUnchosen` none, and any other place of it refuses.
pub(crate) fn mode_history(b: &Body) -> Result<u8, Refusal> {
    let n = crate::walk::all(&b.effects)
        .iter()
        .filter(|e| matches!(e, Effect::ModesUnchosen { .. }))
        .count();
    match (b.effects.as_slice(), n) {
        (_, 0) => Ok(hist::NONE),
        // Scoped wrong compile (CR 700.2b): the restriction is dropped.
        ([Effect::ModesUnchosen { .. }, Effect::Modal(_)], 1)
            if crate::toggle::on("unchosen-modes-forgotten") =>
        {
            Ok(hist::NONE)
        }
        ([Effect::ModesUnchosen { this_turn }, Effect::Modal(_)], 1) => Ok(if *this_turn {
            hist::THIS_TURN
        } else {
            hist::THIS_GAME
        }),
        _ => Err("engine:modes unchosen".into()),
    }
}

/// Whether [`line`] compiles `e`: a fight, a loss or a win of the game, or the
/// mode memory of a "choose one that hasn't been chosen".
pub(crate) fn owns(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Fight { .. }
            | Effect::LoseGame(_)
            | Effect::WinGame(_)
            | Effect::ModesUnchosen { .. }
    )
}

/// Compiles `Effect::Fight`, `Effect::LoseGame`, `Effect::WinGame` and
/// `Effect::ModesUnchosen`.
pub(crate) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::LoseGame(PlayerSet::One(
            p @ (PlayerRef::You
            | PlayerRef::EventSubject
            | PlayerRef::Target(_)
            | PlayerRef::EnchantedBy(ObjRef::Source)),
        )) => {
            // Scoped wrong compile (CR 603.2): "that player" is the controller.
            let you = crate::toggle::on("that-player-loses-as-you");
            let who = player(if you { &PlayerRef::You } else { p }, t)?;
            t.lines.push(format!("LOSE_GAME {who}"));
            return Ok(());
        }
        Effect::LoseGame(_) => return Err("engine:lose game players".into()),
        Effect::WinGame(PlayerSet::One(PlayerRef::You)) => {
            let you = player(&PlayerRef::You, t)?;
            // Scoped wrong compile (CR 104.2b): the winner loses instead.
            let op = if crate::toggle::on("win-game-loses-instead") {
                "LOSE_GAME"
            } else {
                "WIN_GAME"
            };
            t.lines.push(format!("{op} {you}"));
            return Ok(());
        }
        Effect::WinGame(_) => return Err("engine:win game players".into()),
        // Only a body's first effect ([`mode_history`] reads it).
        Effect::ModesUnchosen { .. } if t.lines.len() == t.prologue => {
            return Ok(());
        }
        Effect::ModesUnchosen { .. } => return Err("engine:modes unchosen".into()),
        _ => {}
    }
    let Effect::Fight { a, b } = e else {
        return not_built();
    };
    if holds_sets(&t.lines) {
        return Err("shape:fight sets".into());
    }
    // CR 603.2, 608.2h: a fighter named "that creature" is the event's object.
    if *a == ObjRef::EventSubject || *b == ObjRef::EventSubject {
        let (a, b) = (*a, *b);
        return crate::routine::evmember::each(c, t, |_, t, member| {
            let operand = |o: ObjRef, t: &mut Text<'_>| match o {
                ObjRef::EventSubject => Ok(member.to_owned()),
                o => resolve_obj(o, t),
            };
            let (a, b) = (operand(a, t)?, operand(b, t)?);
            fight(&a, &b, t);
            Ok(())
        });
    }
    let (a, b) = (resolve_obj(*a, t)?, resolve_obj(*b, t)?);
    fight(&a, &b, t);
    Ok(())
}

/// Whether a line of `lines` other than those of a [`fight`] names `s4` or `s5`: a fight empties
/// both first and nothing reads them after it.
fn holds_sets(lines: &[String]) -> bool {
    let used = |l: &String| l.split([' ', ',']).any(|w| w == "s4" || w == "s5");
    let mut rest = lines;
    while let Some((l, more)) = rest.split_first() {
        let fight =
            l == "SET_OP s4, s4, #0" && rest.get(4).is_some_and(|l| l == "FIGHT_EACH s4, s5");
        if fight {
            rest = rest.get(5..).unwrap_or_default();
        } else if used(l) {
            return true;
        } else {
            rest = more;
        }
    }
    false
}

/// The fight of the objects `a` and `b` name.
fn fight(a: &str, b: &str, t: &mut Text<'_>) {
    t.lines.push("SET_OP s4, s4, #0".into());
    t.lines.push(format!("SET_ADD s4, {a}, #0"));
    t.lines.push("SET_OP s5, s5, #0".into());
    // Scoped wrong compile (CR 701.14a): the first object fights itself.
    let b = if crate::toggle::on("fight-first-fights-itself") {
        a
    } else {
        b
    };
    t.lines.push(format!("SET_ADD s5, {b}, #0"));
    t.lines.push("FIGHT_EACH s4, s5".into());
}
