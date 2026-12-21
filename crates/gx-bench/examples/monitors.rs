//! The rules monitors (`gx_core::control::monitor`) in the whole-game tools (`audit`, `offers`;
//! [00-invariants.md](../../../docs/hld/00-invariants.md), "Rules monitors"): a game arms its
//! thread, and what the engine's hook saw broken is taken after every decision, with the seed
//! and the decision as its replayable address. A debug build only: in a release build the hook
//! is compiled out and nothing is ever found (`LIVE` says which). Each tool includes this file
//! as its own module.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use gx_core::control::monitor::{EVERY, Id, LIVE};
use gx_state::mutant::monitor as sw;

/// The first sighting of one invariant clause, and how often it was seen.
pub struct Seen {
    pub seed: u64,
    pub decision: u64,
    pub check: u32,
    pub detail: u32,
    pub checks: u64,
    pub games: u64,
    last: u64,
}

#[derive(Default)]
pub struct Monitors {
    /// By `id/clause` and where: `game`, the played game; `copy`, a copy an answer was tried
    /// on; `forced`, a copy the tool began an unlisted action on (not a path a player can take,
    /// so never a finding by itself).
    pub found: BTreeMap<String, Seen>,
}

static MASK: AtomicU32 = AtomicU32::new(EVERY);

/// `--monitor-mask N`: only the monitors whose bits (`Id::bit`) are in `mask` are armed; 0
/// runs the games unarmed (the cost of a monitor is the difference).
pub fn only(mask: u32) {
    MASK.store(mask, Ordering::Relaxed);
}

/// Arms this thread for a new game.
pub fn start() {
    sw::arm(MASK.load(Ordering::Relaxed));
}

thread_local! {
    /// The played game's transition memory while its copies are played ([`on_copy`]).
    static GAME: Cell<Option<[u32; sw::MEM]>> = const { Cell::new(None) };
}

/// Runs `f`, which plays copies of the position; every copy starts from the played game's
/// transition memory ([`copied`]), and the played game has it back afterwards.
pub fn on_copy<R>(f: impl FnOnce() -> R) -> R {
    let mem = sw::memory();
    GAME.set(Some(mem));
    let r = f();
    GAME.set(None);
    sw::remember(mem);
    r
}

/// A position was copied from the played game's: the transition checks compare the copy's
/// next position with the game's, not with where the last copy ended.
pub fn copied() {
    if let Some(mem) = GAME.get() {
        sw::remember(mem);
    }
}

impl Monitors {
    /// Takes what the thread's monitors saw since the last call, at `decision` of game `seed`.
    pub fn drain(&mut self, seed: u64, decision: u64, at: &'static str) {
        for b in sw::take().into_iter().filter(|b| b.count > 0) {
            let Some(id) = Id::from_u8(b.id) else {
                continue;
            };
            let s = self
                .found
                .entry(format!("{}/{} {at}", id.name(), b.what))
                .or_insert(Seen {
                    seed,
                    decision,
                    check: b.at,
                    detail: b.detail,
                    checks: 0,
                    games: 0,
                    last: u64::MAX,
                });
            s.checks += u64::from(b.count);
            s.games += u64::from(s.last != seed);
            s.last = seed;
        }
    }

    /// One `MONITOR` line per clause seen, and the count line.
    pub fn print(&self, tool: &str) {
        for (k, s) in &self.found {
            println!(
                "MONITOR {k} seed={} decision={} check={} detail={} checks={} games={}",
                s.seed, s.decision, s.check, s.detail, s.checks, s.games
            );
        }
        println!("{tool}: monitors live={LIVE} clauses={}", self.found.len());
    }
}
