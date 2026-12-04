//! One seeded four-seat game: a table linked once per worker and order, and a
//! play loop that returns the program for the next seed (the same seating as
//! `playable::play`, with a decision cap and a decision hash).

use gx_bench::real::{Real, RealBook};
use gx_bench::real_cmdr::SPELLS;
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::transition::n4::{Policy, RealWorld, Seating};
use gx_core::control::{Outcome, game::Options};
use gx_prog::card::DeckFacts;
use gx_state::journal::Full;

/// The turn cap per game (`gx-bench --decks`' default).
pub const TURNS: u32 = 240;

/// What a linked table keeps the same for every seed, apart from the program.
pub struct Table {
    libraries: [Vec<u16>; 4],
    commanders: [Option<u16>; 4],
    colours: [u8; 4],
    names: Vec<String>,
    facts: Vec<DeckFacts>,
    lowerable: usize,
}

/// Links `four` once: the table and its program.
pub fn link_table(pool: &Pool, four: &[List]) -> Result<(Table, RealBook), String> {
    let l = link::link(pool, four).map_err(|r| {
        format!(
            "link refused: {} cards blocked, {} reasons",
            r.cards.len(),
            r.by_reason.len()
        )
    })?;
    if let Some(k) = l.commanders.iter().position(|c| c.len() > 1) {
        return Err(format!("seat {k}: two commanders are not supported yet"));
    }
    let cmdr = |k: usize| l.commanders.get(k).and_then(|c| c.first()).copied();
    let table = Table {
        libraries: core::array::from_fn(|k| l.decks.get(k).cloned().unwrap_or_default()),
        commanders: core::array::from_fn(cmdr),
        colours: core::array::from_fn(|k| {
            cmdr(k)
                .and_then(|c| l.facts.get(usize::from(c)))
                .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
        }),
        names: l.names.clone(),
        facts: l.facts.clone(),
        lowerable: l.book.len(),
    };
    Ok((table, l.book))
}

/// What one game did, apart from its identity.
pub struct Played {
    pub outcome: &'static str,
    pub message: Option<String>,
    pub winners: u8,
    pub turns: u32,
    pub decisions: u64,
    pub hash: u64,
    pub casts: u32,
    pub commander_casts: u32,
    pub stalls: u32,
}

impl Played {
    fn failed(outcome: &'static str, message: String) -> Self {
        Played {
            outcome,
            message: Some(message),
            winners: 0,
            turns: 0,
            decisions: 0,
            hash: 0,
            casts: 0,
            commander_casts: 0,
            stalls: 0,
        }
    }

    /// A game that did not run: a link or seating failure.
    pub fn error(message: String) -> Self {
        Self::failed("error", message)
    }

    /// A game that panicked.
    pub fn panic(message: String) -> Self {
        Self::failed("panic", message)
    }
}

impl Table {
    fn seating(&self, book: RealBook, seed: u64) -> (Real, Seating) {
        let seating = Seating {
            libraries: self.libraries.clone(),
            commanders: self.commanders,
            seed,
            commander: true,
            options: Options::DEFAULT,
            policy: Policy::Commander,
            record: true,
        };
        let real = Real {
            lowerable: self.lowerable,
            decks: self.libraries.clone(),
            names: self.names.clone(),
            colours: self.colours,
            spells: [SPELLS; 4],
            facts: self.facts.clone(),
            book,
        };
        (real, seating)
    }

    /// Plays `seed` to its end, the turn cap or `cap` decisions. The program
    /// comes back unless the game failed to seat or step.
    pub fn play(&self, book: RealBook, seed: u64, cap: u64) -> (Played, Option<RealBook>) {
        let (real, seating) = self.seating(book, seed);
        let (mut w, mut d) = match RealWorld::seat(real, seating) {
            Ok(x) => x,
            Err(e) => return (Played::error(format!("seat: {e:?}")), None),
        };
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        let mut outcome = "turncap";
        let mut message = None;
        while w.stats.turns <= TURNS {
            if w.stats.decisions >= cap {
                outcome = "deccap";
                break;
            }
            mix(u64::from(d.seat)
                | (u64::from(d.kind as u8) << 8)
                | (u64::from(d.topic as u8) << 16)
                | (u64::from(d.count) << 24)
                | (u64::from(d.frame) << 40));
            match w.play_j::<Full>(&d) {
                Ok(Outcome::Decision(next)) => d = next,
                Ok(Outcome::Over) => {
                    outcome = "ended";
                    break;
                }
                Ok(Outcome::Halt(k)) => {
                    outcome = "error";
                    message = Some(format!("halt: {k:?}"));
                    break;
                }
                Err(e) => {
                    outcome = "error";
                    message = Some(format!("{e:?}"));
                    break;
                }
            }
        }
        mix(u64::from(w.stats.winners));
        for l in w.stats.life {
            mix(l as u64);
        }
        let played = Played {
            outcome,
            message,
            winners: w.stats.winners,
            turns: w.stats.turns,
            decisions: w.stats.decisions,
            hash: h,
            casts: w.stats.casts,
            commander_casts: w.cmdr.commander_casts,
            stalls: w.cmdr.stalls,
        };
        (played, Some(w.real.book))
    }
}
