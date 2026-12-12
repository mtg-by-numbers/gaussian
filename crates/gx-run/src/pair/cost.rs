//! `pair`'s dearest single decision of each game, in CPU time of the playing
//! thread (issue #4467).
//!
//! The decision cap counts decisions, so one decision that costs half an hour
//! never shows in it. The harness reads the playing thread's CPU time
//! (`/proc/thread-self/schedstat`, first field, nanoseconds on the CPU; Linux
//! only) around each legal listing and each apply, keeps the dearest of each
//! per game, and the summary reports the greatest and the 99.9th percentile.
//! It is CPU time of this machine, not a count of work; the exact count for a
//! decision that stands out comes from replaying it under Callgrind. Nothing
//! in the engine counts anything.
//!
//! Three reads a decision, outside the engine and the search: the end of the
//! last apply (the start of the next listing), the end of the listing, the
//! start of this apply; the arm's answer lies between the last two and is not
//! counted. The file stays open, one `pread` each. Off unless `pair` turned it
//! on.

use std::cell::RefCell;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The playing thread's scheduler statistics: CPU nanoseconds first.
const SCHEDSTAT: &str = "/proc/thread-self/schedstat";

/// Whether `pair` asked for the measurement.
static ON: AtomicBool = AtomicBool::new(false);
/// What the warning needs: the limit and the command line to replay with.
static LIMIT: Mutex<Option<(Option<u64>, Vec<String>)>> = Mutex::new(None);
/// Every finished game's dearest decisions.
static GAMES: Mutex<Vec<Game>> = Mutex::new(Vec::new());

thread_local! {
    /// The game this thread played last, until [`done`] takes it.
    static LAST: RefCell<Option<Dearest>> = const { RefCell::new(None) };
}

/// The dearest of one kind of step in a game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Worst {
    /// CPU nanoseconds.
    pub ns: u64,
    /// The decision's number in the game, from 1.
    pub at: u64,
}

/// A game's dearest legal listing and dearest apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dearest {
    pub listing: Worst,
    pub apply: Worst,
}

/// A finished game's [`Dearest`], named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Game {
    pub seed: u64,
    pub rotation: usize,
    pub dearest: Dearest,
}

/// Turns the measurement on for this run: `limit_secs` is the CPU seconds past
/// which a decision draws a warning, `argv` the run's command line (replayed
/// for the warning).
pub fn enable(limit_secs: Option<f64>, argv: &[String]) {
    let ns = limit_secs.map(|s| (s * 1e9).min(u64::MAX as f64) as u64);
    *LIMIT.lock().unwrap_or_else(|e| e.into_inner()) = Some((ns, argv.to_vec()));
    GAMES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    ON.store(true, Ordering::Relaxed);
}

/// A schedstat line's first field.
fn cpu_ns(text: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(text).ok()?;
    text.split_ascii_whitespace().next()?.parse().ok()
}

/// One game's reads, on the thread that plays it.
pub struct Meter {
    file: Option<File>,
    mark: u64,
    best: Dearest,
    /// The number of the decision in hand, from 1.
    at: u64,
}

impl Meter {
    /// Starts a game's reads: off (and free) unless [`enable`] ran, and off
    /// where the file cannot be read.
    pub fn start() -> Meter {
        let file = ON
            .load(Ordering::Relaxed)
            .then(|| File::open(SCHEDSTAT).ok())
            .flatten();
        let mut m = Meter {
            file,
            mark: 0,
            best: Dearest::default(),
            at: 1,
        };
        m.mark = m.now().unwrap_or(0);
        m
    }

    fn now(&self) -> Option<u64> {
        let mut buf = [0u8; 96];
        let n = self.file.as_ref()?.read_at(&mut buf, 0).ok()?;
        cpu_ns(&buf[..n])
    }

    /// Builds the legal listing of decision number `at` (from 1) with `f`:
    /// the CPU since the last apply ended is its cost.
    pub fn listing<R>(&mut self, at: u64, f: impl FnOnce() -> R) -> R {
        self.at = at;
        let r = f();
        if let Some(now) = self.now() {
            note(&mut self.best.listing, now.saturating_sub(self.mark), at);
            self.mark = now;
        }
        r
    }

    /// Applies the answer with `f`, after the arm answered.
    pub fn applying<R>(&mut self, f: impl FnOnce() -> R) -> R {
        self.mark = self.now().unwrap_or(self.mark);
        let r = f();
        if let Some(now) = self.now() {
            note(&mut self.best.apply, now.saturating_sub(self.mark), self.at);
            self.mark = now;
        }
        r
    }
}

impl Drop for Meter {
    /// Ends the game's reads and leaves them for [`done`]; nothing when off.
    fn drop(&mut self) {
        if self.file.is_some() {
            LAST.with(|l| *l.borrow_mut() = Some(self.best));
        }
    }
}

fn note(w: &mut Worst, ns: u64, at: u64) {
    if ns > w.ns {
        *w = Worst { ns, at };
    }
}

/// The game `seed` at `rotation` just ended on this thread: warns when a
/// decision of it passed the limit and keeps it for the summary.
pub fn done(seed: u64, rotation: usize) {
    let Some(dearest) = LAST.with(|l| l.borrow_mut().take()) else {
        return;
    };
    let game = Game {
        seed,
        rotation,
        dearest,
    };
    let conf = LIMIT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((Some(limit), argv)) = conf {
        for line in warnings(&game, limit, &argv) {
            eprintln!("{line}");
        }
    }
    GAMES.lock().unwrap_or_else(|e| e.into_inner()).push(game);
}

fn secs(ns: u64) -> String {
    if ns < 1_000_000_000 {
        format!("{:.3} ms", ns as f64 / 1e6)
    } else {
        format!("{:.3} s", ns as f64 / 1e9)
    }
}

/// One line for each of the game's steps that cost more than `limit` ns.
fn warnings(g: &Game, limit: u64, argv: &[String]) -> Vec<String> {
    let steps = [
        ("legal listing", g.dearest.listing),
        ("apply", g.dearest.apply),
    ];
    steps
        .into_iter()
        .filter(|(_, w)| w.ns > limit)
        .map(|(what, w)| {
            format!(
                "pair: warning: seed {} rotation {} decision {}: the {what} took {} of CPU \
                 (limit {}, this machine); replay: {}",
                g.seed,
                g.rotation,
                w.at,
                secs(w.ns),
                secs(limit),
                replay(argv, g.seed),
            )
        })
        .collect()
}

/// Flags (with a value) the replay drops: it writes no file.
const DROPPED: [&str; 9] = [
    "--jobs",
    "--live",
    "--train-samples-per-seat",
    "--out",
    "--record",
    "--train-record",
    "--train-encoder",
    "--train-pol-min-sims",
    "--train-record-leaves",
];

/// The command that plays `seed`'s game again: `argv` with the seed range
/// narrowed, one job and no output files. Run it under Callgrind for the exact
/// count of the decision.
pub fn replay(argv: &[String], seed: u64) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--seeds" => {
                it.next();
                out.extend(["--seeds".to_owned(), format!("{seed}..{seed}")]);
            }
            f if DROPPED.contains(&f) => {
                it.next();
            }
            "--train-all-seats" | "--train-all-views" | "--train-capped-no-winner" => {}
            _ => out.push(a.clone()),
        }
    }
    let run = "cargo run --release -p gx-run --bin pair --";
    format!("{run} {} --jobs 1 --live 0", out.join(" "))
}

/// The value at the `permille`/10th percentile (nearest rank) of ascending
/// `v`, which is not empty.
fn percentile(v: &[u64], permille: usize) -> u64 {
    let rank = (v.len() * permille).div_ceil(1000);
    v[rank.clamp(1, v.len()) - 1]
}

/// One step's part of the summary: its greatest, with where, and the 99.9th
/// percentile over games.
fn part(what: &str, games: &[Game], pick: fn(&Dearest) -> Worst) -> String {
    let mut ns: Vec<u64> = games.iter().map(|g| pick(&g.dearest).ns).collect();
    ns.sort_unstable();
    let top = games.iter().max_by_key(|g| pick(&g.dearest).ns);
    let at = |g: &Game| {
        format!(
            " (seed {} rotation {} decision {})",
            g.seed,
            g.rotation,
            pick(&g.dearest).at
        )
    };
    let top = top.map_or_else(String::new, at);
    format!(
        "{what} greatest {}{top}, 99.9th percentile {}",
        secs(*ns.last().unwrap_or(&0)),
        secs(if ns.is_empty() {
            0
        } else {
            percentile(&ns, 999)
        }),
    )
}

/// The summary line over `games`.
fn summary(games: &[Game]) -> String {
    if games.is_empty() {
        return "pair: dearest decision: not measured, /proc/thread-self/schedstat is not \
                readable here (Linux only)"
            .to_owned();
    }
    format!(
        "pair: dearest decision of each game, CPU time, this machine, {} games: {}; {}",
        games.len(),
        part("legal listing", games, |d| d.listing),
        part("apply", games, |d| d.apply),
    )
}

/// The run's summary line, when it was turned on, and the games forgotten.
pub fn report() -> Option<String> {
    if !ON.swap(false, Ordering::Relaxed) {
        return None;
    }
    let games = std::mem::take(&mut *GAMES.lock().unwrap_or_else(|e| e.into_inner()));
    Some(summary(&games))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(seed: u64, listing: (u64, u64), apply: (u64, u64)) -> Game {
        let w = |(ns, at)| Worst { ns, at };
        Game {
            seed,
            rotation: 1,
            dearest: Dearest {
                listing: w(listing),
                apply: w(apply),
            },
        }
    }

    #[test]
    fn the_first_field_is_the_cpu_time_and_the_rank_is_nearest() {
        assert_eq!(cpu_ns(b"3754846 0 1\n"), Some(3_754_846));
        assert_eq!(cpu_ns(b"x 0 1"), None);
        let v: Vec<u64> = (1..=1000).collect();
        assert_eq!((percentile(&v, 999), percentile(&[7], 999)), (999, 7));
    }

    #[test]
    fn the_summary_names_the_greatest_and_its_decision() {
        let games = [
            game(1, (5_000_000, 12), (2_000_000_000, 40)),
            game(2, (9_000_000, 3), (1_000_000, 8)),
        ];
        let s = summary(&games);
        assert!(s.contains("CPU time, this machine, 2 games"), "{s}");
        assert!(
            s.contains("listing greatest 9.000 ms (seed 2 rotation 1 decision 3)"),
            "{s}"
        );
        assert!(
            s.contains(
                "apply greatest 2.000 s (seed 1 rotation 1 decision 40), 99.9th percentile 2.000 s"
            ),
            "{s}"
        );
        assert!(summary(&[]).contains("not measured"));
    }

    #[test]
    fn only_a_step_past_the_limit_warns_and_names_the_replay() {
        let argv: Vec<String> =
            "--candidate a --field b --seeds 1..9 --commit c --out x.json --jobs 4 --live 5"
                .split(' ')
                .map(str::to_owned)
                .collect();
        let g = game(7, (5_000_000, 12), (2_000_000_000, 40));
        assert!(warnings(&g, 3_000_000_000, &argv).is_empty());
        let w = warnings(&g, 1_000_000_000, &argv);
        assert_eq!(w.len(), 1);
        let (head, tail) = (
            "seed 7 rotation 1 decision 40: the apply took 2.000 s",
            "--seeds 7..7 --commit c --jobs 1 --live 0",
        );
        assert!(w[0].contains(head) && w[0].ends_with(tail), "{}", w[0]);
    }

    /// A game played with the measurement on leaves its decisions' costs.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_played_game_leaves_a_dearest_decision() {
        let m = Meter::start();
        assert!(m.file.is_none(), "off until enabled");
        enable(None, &[]);
        let mut m = Meter::start();
        assert!(m.file.is_some());
        m.listing(1, || {
            (0..2_000_000u64).fold(0, |a, i| std::hint::black_box(a ^ i))
        });
        m.applying(|| ());
        assert!(m.best.listing.ns > 0 && m.best.listing.at == 1);
        report();
    }
}
