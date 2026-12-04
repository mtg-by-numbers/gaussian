//! `gx-bench::whole_game`: report-only whole-game Commander bench on real cards
//! (`real_cmdr_whole@4`).
//!
//! Setup reads the cached picked Commander deck lists
//! ([`crate::real_cmdr::picked_lists`]), opens the lazy pool
//! ([`crate::real_cmdr::link::Pool::load`]) and links only the four decks'
//! cards ([`crate::real_cmdr::link::link`]). Each measured iteration resets the
//! store, `derived` and `Scratch` in place (zero allocations), starts the
//! four-seat Commander game at [`SEED`] with `NoJournal` (the unrecorded
//! [`crate::transition::n4::RealWorld`] path) and plays it to its end or
//! [`TURN_CAP`] with [`crate::transition::n4::Policy::Commander`].
//!
//! Every iteration plays the exact same game at [`SEED`], so `tools/bench/run.py`'s
//! two-count difference is one full game including per-game reset, deal, first
//! derive and commander setup.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_blob::StoreCodec;
use gx_core::control::{Decision, Outcome, game};

use crate::real::{Missing, Real};
use crate::real_cmdr::{self, SPELLS, link};
use crate::suite::{Error, Run};
use crate::transition::n4::{Policy, RealWorld, St};

/// Fixed seed matching `real_cmdr_game`.
pub const SEED: u64 = 3;
/// Turn cap matching `tests/real_commander.rs` so the game plays to its end.
pub const TURN_CAP: u32 = 240;

/// Outcome of one whole-game iteration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameResult {
    /// Decisions posed and answered in the game.
    pub decisions: u64,
    /// Turns begun.
    pub turns: u32,
    /// Whether the game reached `Outcome::Over`.
    pub over: bool,
    /// Capacity stalls counted by `step` and `apply`.
    pub stalls: u32,
    /// Approximated mana-source listings summed across `step` and `apply`
    /// (report-only, never a stall).
    pub mana_approx: u32,
    /// Winners' seat mask at game end.
    pub winners: u8,
}

/// Verification record of two consecutive armed whole-game iterations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TwoGames {
    /// First iteration's outcome.
    pub first: GameResult,
    /// Second iteration's outcome.
    pub second: GameResult,
    /// Allocations observed during the first iteration.
    pub first_allocs: u32,
    /// Allocations observed during the second iteration.
    pub second_allocs: u32,
    /// Final canonical store bytes after the first iteration.
    pub first_store: Vec<u8>,
    /// Final canonical store bytes after the second iteration.
    pub second_store: Vec<u8>,
}

struct Fixture {
    world: RealWorld,
    decks: [Vec<u16>; 4],
    commanders: [[u16; 1]; 4],
}

impl Fixture {
    fn load() -> Result<Option<Self>, Error> {
        let lists = match real_cmdr::picked_lists() {
            Ok(l) => l,
            Err(Missing::Absent) => return Ok(None),
            Err(e) => return Err(Error::at("real cards", e)),
        };
        let pool = match link::Pool::load() {
            Ok(p) => p,
            Err(Missing::Absent) => return Ok(None),
            Err(e) => return Err(Error::at("real cards", e)),
        };
        let linked = match link::link(&pool, &lists) {
            Ok(l) => l,
            Err(_) => {
                // If a compiler-only edit invalidated a cached deck card
                // without changing the lowering cache key, refresh once.
                let fresh =
                    real_cmdr::refresh_picked_lists().map_err(|e| Error::at("real cards", e))?;
                link::link(&pool, &fresh).map_err(|r| Error::at("link", r.by_reason))?
            }
        };
        if linked.decks.len() != 4 || linked.commanders.iter().any(|c| c.len() != 1) {
            return Err(Error::at("whole_game", "expected four Commander decks"));
        }
        let commanders: [[u16; 1]; 4] = core::array::from_fn(|k| [linked.commanders[k][0]]);
        let decks: [Vec<u16>; 4] = core::array::from_fn(|k| linked.decks[k].clone());
        let colours: [u8; 4] = core::array::from_fn(|k| {
            let cm = commanders[k][0];
            linked
                .facts
                .get(usize::from(cm))
                .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
        });
        let real = Real {
            lowerable: linked.book.len(),
            book: linked.book,
            decks: decks.clone(),
            names: linked.names,
            colours,
            spells: [SPELLS; 4],
            facts: linked.facts,
        };
        let world = RealWorld::unstarted(real, Policy::Commander);
        Ok(Some(Self {
            world,
            decks,
            commanders,
        }))
    }

    fn play_one(&mut self) -> Result<GameResult, Error> {
        let libraries: [&[u16]; 4] = core::array::from_fn(|k| self.decks[k].as_slice());
        let cmds: [&[u16]; 4] = core::array::from_fn(|k| self.commanders[k].as_slice());
        let mut d = self
            .world
            .reset_commander(&libraries, &cmds, SEED, game::Options::DEFAULT)?;
        while self.world.stats.turns <= TURN_CAP {
            match next_decision(self.world.play(&d)?)? {
                Some(next) => d = next,
                None => break,
            }
        }
        Ok(GameResult {
            decisions: self.world.stats.decisions,
            turns: self.world.stats.turns,
            over: self.world.stats.over,
            stalls: self.world.cmdr.stalls,
            mana_approx: self.world.cmdr.mana_approx,
            winners: self.world.stats.winners,
        })
    }

    fn encode_store(&self, buf: &mut [u8]) -> Result<Vec<u8>, Error> {
        let len = self
            .world
            .store()
            .encode(buf)
            .map_err(Error::of("blob encode"))?;
        Ok(buf[..len].to_vec())
    }
}

/// The next decision of a played step, or `None` when the game is over. A
/// `Halt` (a frame with no handler yet) is an error, never a finished game.
fn next_decision(o: Outcome) -> Result<Option<Decision>, Error> {
    match o {
        Outcome::Decision(next) => Ok(Some(next)),
        Outcome::Halt(k) => Err(Error::at("real_cmdr_whole: halt", k)),
        Outcome::Over => Ok(None),
    }
}

/// Bench entry for `suite::rows!`: runs [`real_cmdr_whole`] at 4 seats and
/// returns the standard four-seat-only error at other layouts.
pub fn run<const SEATS: u8>(n: u64) -> Result<Run, Error> {
    if SEATS != 4 {
        return Err(Error::at("real_cmdr_whole", "four-seat decks only"));
    }
    real_cmdr_whole(n)
}

/// `real_cmdr_whole@4`: `n` full four-seat Commander games of real cards from
/// reset to end (setup, deal, policy, apply, step), unrecorded (`NoJournal`).
/// Skips (zero work) when the card release is absent.
pub fn real_cmdr_whole(n: u64) -> Result<Run, Error> {
    let Some(mut fx) = Fixture::load()? else {
        eprintln!("real_cmdr_whole: SKIP: {}", gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let armed = gx_alloc::check::arm();
    let mut work = 0u64;
    let mut res = Ok(());
    for _ in 0..n {
        match fx.play_one() {
            Ok(out) => work += out.decisions,
            Err(e) => {
                res = Err(e);
                break;
            }
        }
    }
    let allocs = armed.disarm();
    res?;
    Ok(Run {
        allocs,
        bytes: 0,
        work,
    })
}

/// Runs two consecutive whole-game iterations under the armed checking
/// allocator and returns both outcomes, allocation counts and final store
/// bytes. `Ok(None)` when the card release is absent.
pub fn verify_two_iterations() -> Result<Option<TwoGames>, Error> {
    let Some(mut fx) = Fixture::load()? else {
        return Ok(None);
    };
    let mut buf = vec![0u8; <St as StoreCodec>::BYTES];

    let a1 = gx_alloc::check::arm();
    let r1 = fx.play_one();
    let first_allocs = a1.disarm();
    let first = r1?;
    let first_store = fx.encode_store(&mut buf)?;

    let a2 = gx_alloc::check::arm();
    let r2 = fx.play_one();
    let second_allocs = a2.disarm();
    let second = r2?;
    let second_store = fx.encode_store(&mut buf)?;

    Ok(Some(TwoGames {
        first,
        second,
        first_allocs,
        second_allocs,
        first_store,
        second_store,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_core::control::FrameKind;

    #[test]
    fn next_decision_ends_on_over_and_rejects_halt() {
        assert!(next_decision(Outcome::Over).unwrap().is_none());
        let e = next_decision(Outcome::Halt(FrameKind::Subgame)).expect_err("Halt must fail");
        assert_eq!(e.at, "real_cmdr_whole: halt");
    }
}
