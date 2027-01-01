//! `gx-scenario::run::engine::idle`: no special action that is offered leaves the game as it was
//! ([`crate::run::trials::leaves`]; CR 116.2). It would be offered again at once, so a player who always takes it
//! never lets the game go on. Special actions and mana abilities alone end where they began, with the same player
//! asked; mana abilities change the mana pool or the permanent they tap.

use super::lists::list;
use super::places::copy;
use super::{Counts, Game, Layout, ScenarioTape};
use gx_core::control::{self as ctl, Decision, Env, Outcome, loops};
use gx_core::legal::{self, class};
use gx_state::journal::Full;
use gx_view::ce::part::Program;

/// At the priority decision `dec`, on copies of the game: each special action offered is taken. How many there were,
/// and the first that left the same player with the same game (the canonical state, `loops::fingerprint`).
pub(super) fn check<G: Layout>(g: &mut Game<G>, dec: &Decision) -> (u64, Result<(), String>) {
    let clamp = *g.prog.tally_clamp();
    let was = loops::fingerprint(&mut *g.g, &clamp);
    let codes = list(g, dec, false).0;
    let (mut n, mut wrong) = (0, Ok(()));
    for (i, code) in codes.iter().enumerate() {
        if legal::class_of(*code) != class::SPECIAL {
            continue;
        }
        n += 1;
        let (mut s, mut d, mut walk, mut log) =
            (g.g.clone(), copy(g), G::fresh_walk(), g.log.clone());
        // What the scenario scripts for its shuffles is not what this action asks.
        let mut tape = ScenarioTape::with_rng_fallback(7);
        let mut env = Env::new(&mut tape, &g.prog, &mut *walk);
        let did = ctl::apply::<Full, Counts, G, ScenarioTape>(
            &mut s, &mut d, &mut log, &mut env, dec.tag, i as u16,
        )
        .and_then(|_| {
            ctl::step::<Full, Counts, G, ScenarioTape>(&mut s, &mut d, &mut log, &mut env)
        });
        let why = match did {
            Err(e) => format!("isn't taken: {e:?}"),
            Ok(Outcome::Decision(next))
                if next.kind == dec.kind
                    && next.seat == dec.seat
                    && loops::fingerprint(&mut *s, &clamp) == was =>
            {
                "leaves the game as it was".into()
            }
            Ok(_) => continue,
        };
        wrong = wrong.and(Err(format!(
            "special action {code:#x} of p{} {why}",
            dec.seat + 1
        )));
    }
    (n, wrong)
}
