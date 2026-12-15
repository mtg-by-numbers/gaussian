//! `pair`: paired four-seat Commander games between two arms, and whether one
//! of them wins and places better than the other.
//!
//! The yardstick D-SH1 asks for, built before any search arm exists and
//! validated on policy-only arms. It is report-only: no gate, no CI job, no
//! schedule, and no result file outside `target/`.
//!
//! ```sh
//! pair --candidate heuristic --field random --seeds 1..50 --commit SHA
//! pair --self-check heuristic --seeds 1..10 --commit SHA
//! pair --seats hbot,heuristic,search-tree-25,search-tree-100 --seeds 1..50 --commit SHA
//! ```
//!
//! # The schedule
//!
//! For each seed in `--seeds A..B` and each rotation `r` in 0..4, the
//! candidate arm sits at seat `r` and the field arm at the other three, and
//! the game seed is the seed itself. All four rotations of a seed share the
//! deal and the shuffles: that is the pairing, and it is why a block is the
//! seed.
//!
//! `--seats W,X,Y,Z` seats four arms instead (`seats.rs`): the
//! arm listed `i`-th sits at seat `(i + r) % 4` in rotation `r`, so each
//! arm takes every seat on each seed's deal, and every arm is scored as the
//! candidate is here. When all four arms are identical (a self-play pod),
//! decks rotate across seats by `(seed + r) % 4` instead unless
//! `--seats-self-check` asks for the pairing check. Its document is a kind of
//! its own (`"kind": "seats"`).
//!
//! A game still posing decisions at `--cap` is a draw among the live seats
//! (CR 104.4a); a game that stalls (an `apply` error, a `Halt`) is excluded
//! and counted.
//!
//! # What the numbers mean
//!
//! Win share: 1 to a sole winner, `1/k` to each of `k` winners or to each of
//! `k` live seats in a draw or a capped game (CR 104.2a, 104.4a), 0 to a seat
//! that left. Place, by tiers: winners, then live seats in a draw or a cap,
//! then seats that left with later leavers better; tied seats share the
//! average of their places, so four places sum to 10.
//!
//! The block is the seed, and the interval is `mean +- 1.96 * sd / sqrt(n)`
//! over the `n` blocks beside the null value a pairing with no edge gives
//! (0.25 and 2.5).
//!
//! Agreement tests measure how alike two arms are; this measures how often
//! one beats the other. Neither picks an action.

pub mod arm;
mod batch;
pub use batch::run_text as run_batch;
pub mod census;
pub mod census_doc;
pub mod clair_arm;
mod cli;
mod cost;
pub mod game;
#[cfg(test)]
mod game_seats_tests;
#[cfg(test)]
mod game_standin_tests;
pub(crate) mod json;
mod list;
pub mod live;
mod par;
pub mod pool;
#[cfg(test)]
mod pool_tests;
pub mod record;
pub mod search_arm;
mod seats;
mod seq;
pub mod share;
mod slots;
pub mod stall;
pub mod stats;
pub mod tally;
#[cfg(test)]
mod tally_tests;
#[cfg(test)]
mod tests;
pub mod train;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use gx_policy::Policies;
use json::{Decks, PoolMeta, Report, SeatRow};
use pool::{DeckPool, DeckSchedule, DeckSplit, FixedTables, PoolConfig, PoolTables, TableSource};
use stats::Estimate;

use cli::parse;

/// The parsed arguments.
struct Args {
    candidate: String,
    field: String,
    seeds: (u64, u64),
    cap: u64,
    /// `--turns N`: the turn after which a game counts as capped.
    turns: Option<u32>,
    /// `--count-allocs`: count the engine's allocations in every apply.
    count_allocs: bool,
    /// `--summary`: the one-line JSON summary of the games, last.
    summary: bool,
    out: Option<PathBuf>,
    commit: String,
    lists: Option<PathBuf>,
    /// `--decks A,B,C,D`: the four stems of `lists` to play, in seat order.
    decks: Option<Vec<String>>,
    /// `--deck-pool DIR`: pool of `*.ids.tsv` deck lists sampled per seed.
    deck_pool: Option<PathBuf>,
    /// `--deck-schedule`: `random` or `round-robin`.
    deck_schedule: DeckSchedule,
    /// `--deck-split`: `all`, `train`, or `eval`.
    deck_split: DeckSplit,
    /// `--deck-holdout`: fraction routed to `eval`.
    deck_holdout: f64,
    /// `--seeds-per-pod`: consecutive seeds sharing one pod.
    seeds_per_pod: u64,
    self_check: Option<String>,
    /// `--standins true`: stand in for a listed card that does not compile.
    standins: bool,
    /// `--seq DELTA`: the gain a sequential read tests for.
    seq: Option<f64>,
    /// `--tried K` and the `--seq-*` settings: how `--seq` reads.
    bounds: seq::Bounds,
    /// `--rule FILE`: the `[rule]` table that gave settings.
    rule: Option<seq::rule::Source>,
    /// `--seats W,X,Y,Z`: the four arms of a four-arm run, in listed order.
    seats: Option<Vec<String>>,
    /// `--seats-self-check`: with `--seats X,X,X,X`, skip deck rotation and
    /// check the pairing as `--self-check` does.
    seats_self_check: bool,
    /// `--report qgap`: print each tree arm's root Q-gap histograms.
    qgap: bool,
    /// `--report reuse`: print each tree arm's kept share of the budget.
    reuse: bool,
    /// `--record DIR`: where the run's game record goes.
    record: Option<PathBuf>,
    /// `--train-record DIR`: where the run's training record goes.
    train: Option<PathBuf>,
    /// `--train-encoder NAME`: its encoder.
    encoder: String,
    /// `--train-all-seats`: record searched decisions from every seat.
    train_all_seats: bool,
    /// `--train-all-views`: record every live seat's view of each sampled position.
    train_all_views: bool,
    /// `--train-capped-no-winner`: record capped games with all-zero shares.
    train_capped_no_winner: bool,
    /// `--train-pol-min-sims N`: gate root policy targets (`cands`) on searches
    /// with at least `N` simulations (`0` = record policy on all searches).
    train_pol_min_sims: u32,
    /// `--train-record-leaves N`: mid-game leaf positions recorded per seat per game.
    train_record_leaves: u32,
    /// `--train-samples-per-seat K`: cap on root samples per seat per game (`None` = uncapped).
    train_samples_per_seat: Option<u32>,
    /// `--cpu-limit SECS`: CPU seconds of one legal listing or apply past which
    /// the run warns (`None`: no warning; no game is ended by it).
    cpu_limit: Option<f64>,
    /// `--live SECS`: seconds between writes of `<out>.live.json` (0 = off).
    live: u64,
    /// `--jobs N`: parallel worker threads across seeds (1 = serial).
    jobs: usize,
    /// `--rotations N`: rotations per seed (`1..=game_seats`, default `game_seats`).
    pub(crate) rotations: usize,
    /// `--game-seats S`: seats in the game (`2..=4`, default `4`).
    pub(crate) game_seats: usize,
}

impl Args {
    /// The default result path: under `target/`, never a tracked file.
    fn out_path(&self) -> Result<PathBuf, String> {
        let path = match (&self.out, &self.seats) {
            (Some(p), _) => p.clone(),
            (None, Some(names)) => PathBuf::from(format!(
                "target/pair/seats-{}-{}-{}.json",
                names.join("-"),
                self.seeds.0,
                self.seeds.1
            )),
            (None, None) => PathBuf::from(format!(
                "target/pair/{}-vs-{}-{}-{}.json",
                self.candidate, self.field, self.seeds.0, self.seeds.1
            )),
        };
        if !under_target(&path) {
            return Err(format!(
                "--out {}: a result file lives under target/ (a result is never committed)",
                path.display()
            ));
        }
        Ok(path)
    }

    /// Starts the live status of a run of `arms` (`--live`), `None` when off:
    /// the writer, and this thread's slot until the guard drops.
    fn live_start(
        &self,
        arms: Vec<String>,
        argv: &[String],
    ) -> Result<Option<(live::Writer, live::Guard)>, String> {
        if self.live == 0 {
            return Ok(None);
        }
        let seeds = self.seeds.1 - self.seeds.0 + 1;
        let run = live::Run::new(live::Meta {
            arms,
            lists: self
                .deck_pool
                .as_ref()
                .or(self.lists.as_ref())
                .map_or("fixed".to_owned(), |p| p.display().to_string()),
            seeds: self.seeds,
            commit: self.commit.clone(),
            command: argv.to_vec(),
            total: seeds * self.rotations as u64,
        });
        let slot = run.install();
        let path = live::path_for(&self.out_path()?);
        let writer = live::Writer::start(run, path, std::time::Duration::from_secs(self.live));
        Ok(Some((writer, slot)))
    }

    /// `--record DIR`'s and `--train-record DIR`'s writers over `t`, `arms`
    /// the listed arms' labels (the first is the one a training record
    /// samples); each `None` without its flag. A file is the result file's
    /// stem in its DIR.
    fn recorder(&self, t: &game::Tables, arms: Vec<String>) -> Result<record::Sinks, String> {
        if self.record.is_none() && self.train.is_none() {
            return Ok(record::Sinks::default());
        }
        let out = self.out_path()?;
        let stem = out.file_stem().unwrap_or_default().to_string_lossy();
        let place = |flag: &str, dir: &Path, ext: &str| {
            let path = dir.join(format!("{stem}.{ext}"));
            if !under_target(&path) {
                return Err(format!(
                    "{flag} {}: a record lives under target/ (a record is never committed)",
                    dir.display()
                ));
            }
            Ok(path)
        };
        let label = arms[0].clone();
        let mut sinks = record::Sinks::default();
        let digest = if let Some(dir) = &self.record {
            let h = record::header(t, &self.commit, arms, self.cap);
            let path = place("--record", dir, "gxgame")?;
            sinks.game = Some(record::Writer::create(&path, &h)?);
            gx_log::train::record_digest(&h)
        } else {
            0
        };
        if let Some(dir) = &self.train {
            let path = place("--train-record", dir, "gxtrain.zst")?;
            let (enc, com) = (&self.encoder, &self.commit);
            let tr = train::Trainer::create(&path, enc, com, &label, digest, t.seats)?;
            sinks.train = Some(
                tr.with_all_seats(self.train_all_seats)
                    .with_all_views(self.train_all_views)
                    .with_capped_no_winner(self.train_capped_no_winner)
                    .with_pol_min_sims(self.train_pol_min_sims)
                    .with_record_leaves(self.train_record_leaves)
                    .with_samples_per_seat(self.train_samples_per_seat),
            );
        }
        Ok(sinks)
    }
}

/// `path` has a `target` component.
fn under_target(path: &Path) -> bool {
    path.components()
        .any(|c| c.as_os_str() == std::ffi::OsStr::new("target"))
}

use par::{Row, seed_rows};

/// Every game of the schedule.
fn schedule(
    policies: &Policies,
    a: &Args,
    tables: &dyn TableSource,
    w: &mut record::Sinks,
) -> Result<Vec<Row>, String> {
    if a.jobs > 1 && a.seq.is_none() {
        let (batches, locals) = par::run_seeds(a.seeds, a.jobs, tables, w, |seed, t, local| {
            seed_rows(policies, a, t, seed, local)
        })?;
        for local in locals {
            w.merge(local);
        }
        return Ok(batches.into_iter().flatten().collect());
    }
    let mut rows = Vec::with_capacity(((a.seeds.1 - a.seeds.0 + 1) as usize) * a.rotations);
    for seed in a.seeds.0..=a.seeds.1 {
        let _slot = slots::seed(seed == a.seeds.1);
        let t = tables.for_seed(seed)?;
        rows.extend(seed_rows(policies, a, &t, seed, w)?);
        if let Some(delta) = a.seq
            && a.bounds.done(
                &series(&rows, a, |r| r.share),
                &series(&rows, a, |r| r.place),
                delta,
            )
        {
            break;
        }
    }
    Ok(rows)
}

/// The block means of one score, one per seed played, over the rotations
/// that did not stall; `None` for a seed the stall policy drops
/// ([`stats::block_of`]).
fn series(rows: &[Row], a: &Args, score: impl Fn(&Row) -> f64) -> Vec<Option<f64>> {
    let mut out = Vec::new();
    for seed in a.seeds.0..=a.seeds.1 {
        let games: Vec<Option<f64>> = rows
            .iter()
            .filter(|r| r.seed == seed)
            .map(|r| r.played.is_some().then(|| score(r)))
            .collect();
        if !games.is_empty() {
            out.push(stats::block_of(&games, a.bounds.drop_seed));
        }
    }
    out
}

/// The candidate's win share at each seat, over the seeds.
fn by_seat(rows: &[Row], seats: usize) -> Vec<SeatRow> {
    (0..seats)
        .map(|seat| {
            let games: Vec<f64> = rows
                .iter()
                .filter(|r| r.rotation == seat && r.played.is_some())
                .map(|r| r.share)
                .collect();
            let mean = (!games.is_empty()).then(|| games.iter().sum::<f64>() / games.len() as f64);
            SeatRow {
                seat,
                games: games.len() as u64,
                win_share: mean,
            }
        })
        .collect()
}

/// Either one fixed 4-deck table (`--lists` or default) or a dynamic deck pool.
enum TableProvider {
    Fixed(FixedTables),
    Pool(Box<PoolTables>, PoolMeta),
}

impl TableProvider {
    fn source(&self) -> &dyn TableSource {
        match self {
            TableProvider::Fixed(f) => f,
            TableProvider::Pool(p, _) => &**p,
        }
    }

    fn decks(&self) -> Decks<'_> {
        match self {
            TableProvider::Fixed(f) => match &f.0.source {
                game::Source::Fixed => Decks::Fixed(&f.0.standins),
                game::Source::Lists(stems) => Decks::Lists(stems, &f.0.standins),
            },
            TableProvider::Pool(_, meta) => Decks::Pool(meta),
        }
    }
}

fn tables(a: &Args) -> Result<TableProvider, String> {
    if let Some(dir) = &a.deck_pool {
        let dp = DeckPool::load(PoolConfig {
            dir: dir.clone(),
            standins: a.standins,
            schedule: a.deck_schedule,
            split: a.deck_split,
            holdout: a.deck_holdout,
            base_seed: a.seeds.0,
            seeds_per_pod: a.seeds_per_pod,
            turns: a.turns,
            count_allocs: a.count_allocs,
        })?;
        let meta = dp.meta();
        return Ok(TableProvider::Pool(Box::new(PoolTables(dp)), meta));
    }
    let t = match &a.lists {
        Some(dir) => game::lists_for(Path::new(dir), a.decks.as_deref(), a.game_seats, a.standins)?,
        None => game::fixed()?,
    };
    let t = if t.seats == a.game_seats {
        t
    } else {
        t.with_seats(a.game_seats)?
    };
    let t = t.with_counts(a.turns, a.count_allocs);
    Ok(TableProvider::Fixed(FixedTables(Arc::new(t))))
}

/// `pair`'s run: the schedule, the statistics, the document and the summary.
fn execute_live(policies: &Policies, a: &Args, argv: &[String]) -> Result<(), String> {
    let live = a.live_start(
        a.seats
            .clone()
            .unwrap_or_else(|| vec![a.candidate.clone(), a.field.clone()]),
        argv,
    )?;
    if share::batch() && a.summary {
        return Err("--summary counts the process: not in a batch".into());
    }
    if !share::batch() {
        cost::enable(a.cpu_limit, argv);
        tally::reset();
    }
    let r = execute(policies, a, argv);
    if a.summary && r.is_ok() {
        println!("{}", tally::summary());
    }
    if let Some(line) = cost::report().filter(|_| r.is_ok() && !share::batch()) {
        println!("{line}");
    }
    if let Some((w, slot)) = live {
        drop(slot);
        w.finish();
    }
    r.and_then(stall::verdict)
}

/// Reports the games of `stalls` that ended in an engine error; how many.
fn engine_errors<'a>(
    src: &dyn TableSource,
    fallback: &game::Source,
    stalls: impl Iterator<Item = (u64, usize, &'a str)>,
) -> u64 {
    let mut n = 0;
    for (seed, rotation, why) in stalls.filter(|g| stall::is_error(g.2)) {
        let per_seed = src.for_seed(seed).ok();
        let source = per_seed.as_ref().map_or(fallback, |t| &t.source);
        n += stall::report(source, core::iter::once((seed, rotation, why)));
    }
    n
}

/// `pair`'s run without the live status.
///
/// `Ok` holds the games that ended in an engine error (not a capacity stall).
fn execute(policies: &Policies, a: &Args, argv: &[String]) -> Result<u64, String> {
    if let Some(names) = &a.seats {
        return seats::execute(policies, a, names, argv);
    }
    // The arm's own name is the label a result is compared by, so a registry
    // alias cannot make two runs of one arm look like two arms.
    let provider = tables(a)?;
    let src = provider.source();
    let first = src.for_seed(a.seeds.0)?;
    for name in [&a.candidate, &a.field] {
        arm::check_seats(name, first.seats)?;
    }
    let candidate = arm::arm(policies, &a.candidate, &first.book, &first.facts)?
        .name()
        .to_owned();
    let field = arm::arm(policies, &a.field, &first.book, &first.facts)?
        .name()
        .to_owned();
    let listed: Vec<String> = (0..first.seats)
        .map(|s| if s == 0 { &candidate } else { &field }.clone())
        .collect();
    let mut w = a.recorder(&first, listed)?;
    let rows = schedule(policies, a, src, &mut w)?;
    let (win_seeds, place_seeds) = (series(&rows, a, |r| r.share), series(&rows, a, |r| r.place));
    let (win_blocks, place_blocks) = (stats::flat(&win_seeds), stats::flat(&place_seeds));
    let (win_null, place_null) = stats::nulls(first.seats);
    let win_share = stats::estimate(&win_blocks, win_null);
    let place = stats::estimate(&place_blocks, place_null);
    let seq = a
        .seq
        .map(|d| seq::read(&win_seeds, &place_seeds, d, &a.bounds));
    let dropped = stats::dropped(rows.iter().filter(|r| r.played.is_none()).map(|r| r.seed));
    let by_seat = by_seat(&rows, first.seats);
    let games = rows.len() as u64;
    let stalled = rows.iter().filter(|r| r.played.is_none()).count() as u64;
    let capped = rows
        .iter()
        .filter(|r| r.played.as_ref().is_some_and(|p| p.capped))
        .count() as u64;
    let decisions = par::decisions(&rows);
    let decks = provider.decks();
    let report = Report {
        commit: &a.commit,
        command: argv,
        rule: a.rule.as_ref(),
        seats: first.seats,
        decks,
        candidate: &candidate,
        field: &field,
        seeds: a.seeds,
        cap: a.cap,
        games,
        capped,
        stalled,
        dropped: a.bounds.drop_seed.then_some(&dropped),
        decisions,
        win_share,
        place,
        by_seat: &by_seat,
        seq,
        win_blocks: &win_blocks,
        place_blocks: &place_blocks,
    };
    let text = json::render(&report);
    let path = a.out_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "pair: {} vs {}, seeds {}..{}{}, {games} games ({capped} capped, {stalled} stalled, {decisions} decisions), win share {} (null {}) {}; place {} (null {}) {} -> {}",
        candidate,
        field,
        a.seeds.0,
        a.seeds.1,
        stop_note(a, rows.last().map(|r| r.seed)),
        span(win_share),
        win_share.null,
        side(win_share),
        span(place),
        place.null,
        side(place),
        path.display()
    );
    println!("{}", detail(win_share, seq));
    stall::print(rows.iter().filter_map(|r| r.stalled.as_deref()));
    let stalls = rows
        .iter()
        .filter_map(|r| Some((r.seed, r.rotation, r.stalled.as_deref()?)));
    let errors = engine_errors(src, &first.source, stalls);
    if let Some(cost) = search_arm::report().filter(|_| !share::batch()) {
        println!("{cost}");
    }
    print_reports(a);
    for line in w.finish()? {
        println!("{line}");
    }
    if a.self_check.is_some() {
        self_check(&rows, a, win_share, place)?;
    }
    Ok(errors)
}

/// `, read at a sequential stop after seed S` when `--seq` stopped the run
/// before the end of its seed range: the intervals beside it are over the
/// seeds read, and they lean away from the null at a stop, so the verdict is
/// the reading (design.md section 3.6). Empty otherwise.
/// The `--report` blocks the run asked for, after the cost row (not in a batch).
fn print_reports(a: &Args) {
    if a.qgap && !share::batch() {
        println!("{}", search_arm::qgap::report());
    }
    if a.reuse && !share::batch() {
        println!("{}", search_arm::reuse::report());
    }
}

fn stop_note(a: &Args, last: Option<u64>) -> String {
    match last {
        Some(s) if a.seq.is_some() && s < a.seeds.1 => {
            format!(", read at a sequential stop after seed {s}")
        }
        _ => String::new(),
    }
}

/// `mean [lo, hi]`, or `none` when there were no blocks.
fn span(e: Estimate) -> String {
    match (e.mean, e.lo, e.hi) {
        (Some(m), Some(lo), Some(hi)) => format!("{m:.4} [{lo:.4}, {hi:.4}]"),
        _ => "none".to_owned(),
    }
}

/// The second line (LEAF-5): what the run could show. The block count and
/// spread, the t interval beside the 1.96 one above, the smallest win share
/// whose t interval would clear the null, and the sequential verdict if one
/// was asked for.
fn detail(e: Estimate, seq: Option<seq::Seq>) -> String {
    let t = match (e.t_lo, e.t_hi) {
        (Some(lo), Some(hi)) => format!("[{lo:.4}, {hi:.4}]"),
        _ => "none".to_owned(),
    };
    let detectable = stats::detectable(e.sd, e.n, e.null)
        .map_or_else(|| "none".to_owned(), |d| format!("{d:.4}"));
    let mut out = format!(
        "pair: win share over {} seed blocks, block sd {:.4}; t interval {t}; detectable {detectable}",
        e.n, e.sd
    );
    if let Some(s) = seq {
        let verdict = match s.verdict {
            seq::Verdict::Accept => "accept",
            seq::Verdict::Reject => "reject",
            seq::Verdict::Undecided => "undecided",
        };
        let llr = s
            .llr
            .map_or_else(|| "none".to_owned(), |l| format!("{l:.3}"));
        out.push_str(&format!(
            "; seq gain {}{} tried {}: {verdict} at block {} (llr {llr}, bounds {:.3} and {:.3})",
            s.delta,
            if s.bounds.place { " on place" } else { "" },
            s.bounds.tried,
            s.blocks,
            s.bounds.reject_at(),
            s.bounds.accept_at()
        ));
    }
    out
}

/// What the interval says about the null: the only claim a run makes.
fn side(e: Estimate) -> String {
    match stats::sides(&e) {
        Some(true) => "clears the null".to_owned(),
        Some(false) => "below the null".to_owned(),
        None => "spans the null".to_owned(),
    }
}

/// `--self-check`: an arm against itself must be the same game in all four
/// rotations, and must score exactly the null.
fn self_check(rows: &[Row], a: &Args, win_share: Estimate, place: Estimate) -> Result<(), String> {
    let name = a.self_check.as_deref().unwrap_or("?");
    for seed in a.seeds.0..=a.seeds.1 {
        let seed_rows: Vec<&Row> = rows.iter().filter(|r| r.seed == seed).collect();
        if seed_rows.len() != a.game_seats {
            return Err(format!(
                "self-check {name}: seed {seed} played {} games, {} needed",
                seed_rows.len(),
                a.game_seats
            ));
        }
        let first = seed_rows[0].played.as_ref().ok_or_else(|| {
            format!(
                "self-check {name}: seed {seed} rotation {}: {}",
                seed_rows[0].rotation,
                seed_rows[0].stalled.as_deref().unwrap_or("no game")
            )
        })?;
        for other in &seed_rows[1..] {
            let p = other.played.as_ref().ok_or_else(|| {
                format!(
                    "self-check {name}: seed {seed} rotation {}: {}",
                    other.rotation,
                    other.stalled.as_deref().unwrap_or("no game")
                )
            })?;
            if p.decisions != first.decisions
                || p.winners != first.winners
                || p.left != first.left
                || p.left_at != first.left_at
            {
                return Err(format!(
                    "self-check {name}: seed {seed} rotation {} is not rotation 0's game: \
                     {} vs {} decisions, winners {:#04b} vs {:#04b}, left {:#04b} vs {:#04b}",
                    other.rotation,
                    p.decisions,
                    first.decisions,
                    p.winners,
                    first.winners,
                    p.left,
                    first.left
                ));
            }
        }
    }
    let at_null = |e: Estimate, null: f64| {
        e.mean.is_some_and(|m| (m - null).abs() < 1e-12)
            && e.lo
                .zip(e.hi)
                .is_some_and(|(lo, hi)| (hi - lo).abs() < 1e-12)
    };
    let (win_null, place_null) = stats::nulls(a.game_seats);
    if !at_null(win_share, win_null) {
        return Err(format!(
            "self-check {name}: win share {} is not {win_null} with zero width",
            span(win_share)
        ));
    }
    if !at_null(place, place_null) {
        return Err(format!(
            "self-check {name}: place {} is not {place_null} with zero width",
            span(place)
        ));
    }
    println!(
        "pair: self-check {name}: OK, {} seeds, win share {}, place {}",
        a.seeds.1 - a.seeds.0 + 1,
        span(win_share),
        span(place)
    );
    Ok(())
}

/// Runs the harness over `argv` (the arguments after the program name), the
/// arms of `policies` at the seats.
pub fn run(argv: &[String], policies: &Policies) -> Result<(), String> {
    let args = parse(argv)?;
    if args.reuse {
        search_arm::reuse::enable();
    }
    execute_live(policies, &args, argv)
}

/// The program entry: reads `std::env::args`, prints a refusal, and exits 2
/// for a bad command line and 1 for a failed run.
pub fn main_with(policies: &Policies) -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match batch::request(&argv) {
        Ok(Some((source, jobs))) => return batch::main_with(policies, &source, jobs.as_deref()),
        Ok(None) => {}
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    }
    let args = match parse(&argv) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if args.reuse {
        search_arm::reuse::enable();
    }
    match execute_live(policies, &args, &argv) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pair: {e}");
            ExitCode::FAILURE
        }
    }
}
