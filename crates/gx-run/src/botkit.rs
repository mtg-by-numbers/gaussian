//! The bot conformance kit: what a [`Policy`] must pass to be registered,
//! as one call a bot's own crate makes on its own bot.
//!
//! [`check`] plays real four-seat Commander games of four fixed decks, every
//! seat the bot under test, and holds it to the contract in `docs/hld/26-policies.md`:
//!
//! 1. **No allocation**: every call of the bot's `choose` runs armed
//!    (`gx_alloc::check::arm()`) and must allocate nothing
//!    ([`Failure::Allocated`]).
//! 2. **Index in range**: the answer is below the legal list (an empty list
//!    answers 0). The kit calls `choose` itself, so the driver's clamp in
//!    `gx_policy::answer` cannot hide an overshoot ([`Failure::OutOfRange`]).
//! 3. **Alone equals series**: the seeds are played in a row by one team of
//!    four bots (reset between games); each seed played alone by a fresh team
//!    must give each seat the answers it gave in the series, so `reset`
//!    clears all memory ([`Failure::SeriesDiffers`]).
//! 4. **Replay equals**: the first seed played again by a fresh team is the
//!    same game, so the bot reads no clock and no ambient randomness
//!    ([`Failure::ReplayDiffers`]). The replay is judged before the series
//!    check: a bot that differs from itself on a fresh team is
//!    nondeterministic, and that is the cause to report.
//! 5. **The game ends**: before [`Cfg::cap`] decisions. A game that does not is
//!    counted in [`Report::capped`], not failed; the checks above still hold
//!    over the decisions it played.
//!
//! The bot is asked as the paired harness asks it: the derived `chars` view
//! when its `Info` sets `needs_chars`, the card-name shortlist, and the
//! printed card facts are attached to every decision.
//!
//! The caller's binary installs the checking allocator (`gx_alloc::install!()`);
//! the kit refuses to run without it ([`Failure::AllocatorMissing`]), as
//! `gx_encode::kit` does. The card data must be present: its absence is
//! [`Failure::NoGames`], never a skip.
//!
//! No hidden-information check is needed for a [`Policy`]: the fence is the
//! type, a `SeatView` that keeps its board private (see the `gx-policy` lib
//! docs). An encoder, which reads the raw store, has that check in
//! `gx_encode::kit`.

mod game;

use std::collections::BTreeMap;

use gx_core::control::{Decision, Outcome};
use gx_encode::{Board, Pending, SeatView};
use gx_policy::seed::{NUMBERED, game_seed};
use gx_policy::{Ctx, Policy};

use game::{Fixed, Game, N};

/// A bot factory: one fresh bot per call, the kit makes four per team.
pub type Make<'a> = &'a dyn Fn() -> Box<dyn Policy + Send>;

/// What a kit run plays.
#[derive(Clone, Debug)]
pub struct Cfg {
    /// The game numbers, played as a series first, each then alone. Game `n`
    /// is seeded `game_seed(NUMBERED, n)` (`docs/seeding.md`), never `n`.
    pub seeds: Vec<u64>,
    /// Decisions after which an unended game is counted as capped.
    pub cap: u64,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            seeds: vec![11, 12, 13],
            cap: 400_000,
        }
    }
}

/// What a passing run played.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Games played (series, alone and replay).
    pub games: u32,
    /// Decisions answered over all games.
    pub decisions: u64,
    /// Decisions per decision kind (`{kind:?}`, sorted by name).
    pub kinds: BTreeMap<String, u64>,
    /// Games that reached [`Cfg::cap`] without ending.
    pub capped: u32,
}

/// Why a bot failed the kit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// `choose` allocated (checked under `gx_alloc::check::arm()`).
    Allocated {
        /// The game number (an entry of [`Cfg::seeds`]).
        seed: u64,
        /// The answering seat.
        seat: u8,
        /// That seat's decision ordinal.
        decision: u32,
        /// Allocations counted.
        count: u32,
    },
    /// `choose` answered at or past the end of the legal list.
    OutOfRange {
        /// The game number (an entry of [`Cfg::seeds`]).
        seed: u64,
        /// The answering seat.
        seat: u8,
        /// That seat's decision ordinal.
        decision: u32,
        /// The answer.
        index: u16,
        /// The legal list's length.
        len: usize,
    },
    /// A seed alone gave a seat other answers than in the series.
    SeriesDiffers {
        /// The game number (an entry of [`Cfg::seeds`]).
        seed: u64,
        /// The first seat whose answers differ.
        seat: u8,
    },
    /// The first seed played twice by fresh teams gave two games.
    ReplayDiffers {
        /// The game number (an entry of [`Cfg::seeds`]).
        seed: u64,
        /// The first seat whose answers differ.
        seat: u8,
    },
    /// The checking allocator is not installed in this binary.
    AllocatorMissing {
        /// What the probe counted for one allocation.
        counted: u32,
    },
    /// No game could be played (card data absent or broken, or a game
    /// halted); the text says why.
    NoGames(String),
}

/// What one game left behind.
struct Played {
    answers: [Vec<u16>; N],
    decisions: u64,
    capped: bool,
}

/// Runs the kit on the bot `make` builds. See the module docs for the checks.
pub fn check(make: Make<'_>, cfg: &Cfg) -> Result<Report, Failure> {
    allocator_installed()?;
    let fixed = game::load().map_err(Failure::NoGames)?;
    let mut rep = Report::default();
    let mut team = fresh(make);
    let mut series = Vec::new();
    for &seed in &cfg.seeds {
        series.push(play(&fixed, seed, &mut team, cfg, &mut rep)?);
    }
    let mut alone = Vec::new();
    for &seed in &cfg.seeds {
        alone.push(play(&fixed, seed, &mut fresh(make), cfg, &mut rep)?);
    }
    if let (Some(&seed), Some(first)) = (cfg.seeds.first(), alone.first()) {
        let again = play(&fixed, seed, &mut fresh(make), cfg, &mut rep)?;
        if let Some(seat) = first_difference(first, &again) {
            return Err(Failure::ReplayDiffers { seed, seat });
        }
    }
    for ((&seed, s), a) in cfg.seeds.iter().zip(&series).zip(&alone) {
        if let Some(seat) = first_difference(s, a) {
            return Err(Failure::SeriesDiffers { seed, seat });
        }
    }
    Ok(rep)
}

fn fresh(make: Make<'_>) -> [Box<dyn Policy + Send>; N] {
    core::array::from_fn(|_| make())
}

/// The first seat whose answers differ between two games.
fn first_difference(a: &Played, b: &Played) -> Option<u8> {
    (0..N)
        .find(|&s| a.answers[s] != b.answers[s])
        .and_then(|s| u8::try_from(s).ok())
}

/// Fails unless this binary installed the checking allocator: one allocation
/// on an armed thread must be counted.
fn allocator_installed() -> Result<(), Failure> {
    let armed = gx_alloc::check::arm();
    let probe = core::hint::black_box(Box::new(0u64));
    drop(probe);
    match armed.disarm() {
        1 => Ok(()),
        counted => Err(Failure::AllocatorMissing { counted }),
    }
}

/// Game number `n`, each bot reset for it first.
fn play(
    c: &Fixed,
    n: u64,
    pols: &mut [Box<dyn Policy + Send>; N],
    cfg: &Cfg,
    rep: &mut Report,
) -> Result<Played, Failure> {
    let seed = game_seed(NUMBERED, n);
    for (s, p) in (0u8..).zip(pols.iter_mut()) {
        p.reset(seed, s);
    }
    let (mut w, mut d) = Game::start(c, seed).map_err(Failure::NoGames)?;
    let mut ordinal = [0u32; N];
    let mut out = Played {
        answers: Default::default(),
        decisions: 0,
        capped: false,
    };
    rep.games += 1;
    loop {
        if out.decisions >= cfg.cap {
            out.capped = true;
            rep.capped += 1;
            return Ok(out);
        }
        let codes = w.codes(&d);
        let seat = usize::from(d.answerer);
        let at = ordinal[seat];
        let i = ask(&mut *pols[seat], &mut w, &d, &codes, (n, seed), at)?;
        ordinal[seat] += 1;
        out.answers[seat].push(i);
        out.decisions += 1;
        rep.decisions += 1;
        *rep.kinds.entry(format!("{:?}", d.kind)).or_default() += 1;
        match w.apply(&d, i).map_err(Failure::NoGames)? {
            Outcome::Decision(next) => d = next,
            Outcome::Over => return Ok(out),
            Outcome::Halt(k) => {
                return Err(Failure::NoGames(format!(
                    "game {n}: halted at {k:?} after {} decisions",
                    out.decisions
                )));
            }
        }
    }
}

/// One armed `choose`, its index checked against the list.
fn ask(
    p: &mut (dyn Policy + Send),
    w: &mut Game<'_>,
    d: &Decision,
    codes: &[u32],
    (game, seed): (u64, u64),
    ordinal: u32,
) -> Result<u16, Failure> {
    let cx = Ctx {
        seed,
        seat: d.answerer,
        ordinal,
        turn: w.turn(),
    };
    // What a driver (`Pos::ask`) attaches: the `chars` view when the bot's
    // `Info` asks for it, the name shortlist and the card facts. The pull
    // runs before the arm, as the driver's does not count toward `choose`.
    let names = w.names();
    let facts = w.facts();
    let (g, chars) = w.seen(p.info().needs_chars);
    let armed = gx_alloc::check::arm();
    let v = SeatView::new(Board::new(g, chars), d.answerer);
    let pending = Pending::of(d, codes).with_names(names).with_facts(facts);
    let i = p.choose(&v, &pending, &cx);
    let count = armed.disarm();
    if count != 0 {
        return Err(Failure::Allocated {
            seed: game,
            seat: d.answerer,
            decision: ordinal,
            count,
        });
    }
    let n = usize::from(d.count).min(codes.len());
    if usize::from(i) >= n.max(1) {
        return Err(Failure::OutOfRange {
            seed: game,
            seat: d.answerer,
            decision: ordinal,
            index: i,
            len: codes.len(),
        });
    }
    Ok(i)
}
