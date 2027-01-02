//! `gx-scenario::run::engine::leaves`: a player leaves the game at a question
//! ([`crate::run::trials::leaves`]; CR 104.3a, 800.4a). What they take along may be all that was asked
//! about, or a card that was picked already: whatever is asked next must have an answer that the game
//! takes.

use super::places::copy;
use super::{Counts, Game, Layout, ScenarioTape};
use gx_core::control::{self as ctl, Ctx, Decision, DecisionKind, Env, Outcome, StepError};
use gx_state::journal::Full;
use gx_state::store::d13_multiplayer::SeatHeader;

/// How many questions are answered after a player left.
const AFTER: usize = 6;

/// At the question `dec`, on copies of the game: each live player leaves, the one asked too, and what follows is
/// answered, once with the first answer each time and once with the last. How many times a player
/// left, and what was wrong the first time that something was.
pub(super) fn check<G: Layout>(g: &mut Game<G>, dec: &Decision) -> (u64, Result<(), String>) {
    let live = live(g);
    let (mut n, mut wrong) = (0, Ok(()));
    // With one player left the game is over (CR 104.2a).
    if live.len() < 3 {
        return (n, wrong);
    }
    for &seat in &live {
        for last in [false, true] {
            n += 1;
            wrong = wrong.and(after(g, seat, last).map_err(|why| {
                let answers = if last { "last" } else { "first" };
                format!(
                    "p{} left at a question of p{}, {answers} answers: {why}",
                    seat + 1,
                    dec.answerer + 1
                )
            }));
        }
    }
    (n, wrong)
}

/// The seats that are in the game.
fn live<G: Layout>(g: &Game<G>) -> Vec<u8> {
    let r = g.g.regions_ref();
    let left = r.header.seat_fields[core::mem::offset_of!(SeatHeader, left)];
    (0..r.n as u8).filter(|s| left & 1 << s == 0).collect()
}

/// `seat` leaves a copy of the game, and [`AFTER`] questions are answered.
fn after<G: Layout>(g: &mut Game<G>, seat: u8, last: bool) -> Result<(), String> {
    let (mut s, mut d, mut walk, mut log) = (g.g.clone(), copy(g), G::fresh_walk(), g.log.clone());
    // What the scenario scripts for its shuffles is not what this game goes on to ask.
    let mut tape = ScenarioTape::with_rng_fallback(7);
    let mut env = Env::new(&mut tape, &g.prog, &mut *walk);
    let say = |what: &str, e: StepError| format!("{what}: {e:?}");
    {
        let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(&mut s, &mut d, &mut log, &mut env);
        // A leaver waits while another player casts or activates.
        if !ctl::game::leave(&mut cx, 1 << seat).map_err(|e| say("leaving", e))? {
            return Ok(());
        }
    }
    for n in 0..AFTER {
        // An `op` written in a scenario stands alone on the control stack: with its last question
        // it is done, and no turn goes on below it.
        if s.regions_ref().control.depth == 0 {
            return Ok(());
        }
        let next = ctl::step::<Full, Counts, G, ScenarioTape>(&mut s, &mut d, &mut log, &mut env);
        // Its question may be over with that player, and the `op` with it.
        if matches!(next, Err(StepError::NoGame)) && s.regions_ref().control.depth == 0 {
            return Ok(());
        }
        let dec = match next.map_err(|e| say(&format!("after {n} answers"), e))? {
            Outcome::Decision(dec) if dec.kind != DecisionKind::Priority => dec,
            Outcome::Decision(_) | Outcome::Over => return Ok(()),
            Outcome::Halt(k) => return Err(format!("nothing runs a {k:?} frame")),
        };
        // Nobody waits for a player who has left (CR 800.4a, 800.4g, 800.4h).
        if s.regions_ref().header.seat_fields[core::mem::offset_of!(SeatHeader, left)]
            >> dec.answerer
            & 1
            != 0
        {
            return Err(format!(
                "{:?} waits for p{}, who has left",
                dec.kind,
                dec.answerer + 1
            ));
        }
        // No list is counted for `u16::MAX`: only its first answer is given.
        let i = match dec.count {
            0 => return Err(format!("{:?} of p{} has no answer", dec.kind, dec.seat + 1)),
            u16::MAX => 0,
            count if last => count - 1,
            _ => 0,
        };
        let on = ctl::apply::<Full, Counts, G, ScenarioTape>(
            &mut s, &mut d, &mut log, &mut env, dec.tag, i,
        );
        match on {
            Ok(_) => {}
            Err(StepError::NoGame) if s.regions_ref().control.depth == 0 => return Ok(()),
            Err(e) => return Err(say(&format!("answer {} to {:?}", n + 1, dec.kind), e)),
        }
    }
    Ok(())
}
