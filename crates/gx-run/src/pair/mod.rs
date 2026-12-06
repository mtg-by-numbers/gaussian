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
//! candidate is here. Its document is a kind of its own (`"kind": "seats"`).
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
pub mod census;
pub mod census_doc;
pub mod clair_arm;
pub mod game;
mod json;
pub mod record;
pub mod search_arm;
mod seats;
mod seq;
pub mod stats;
#[cfg(test)]
mod tests;
pub mod train;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use game::{N, Played};
use gx_policy::Policies;
use json::{Decks, Report, SeatRow};
use stats::Estimate;

/// Four rotations of a seed: one candidate seat each.
const ROTATIONS: usize = N;

const USAGE: &str = "\
usage: pair --candidate NAME --field NAME --seeds A..B --commit SHA
            [--cap N] [--out PATH] [--lists DIR] [--standins true] [SETTINGS]
       pair --seats W,X,Y,Z --seeds A..B --commit SHA
            [--cap N] [--out PATH] [--lists DIR] [--standins true] [SETTINGS]
       pair --self-check NAME --seeds A..B --commit SHA
            [--cap N] [--out PATH] [--lists DIR]
       each form also takes [--defaults K=V;...] [--report qgap]

  --candidate NAME  the arm the scores are about
  --field NAME      the arm in the other three seats
  --seats W,X,Y,Z   four arms, every one at every seat of each seed's deal (four
                    rotations), each scored as a candidate; one name four times
                    checks the pairing as --self-check does
  --seeds A..B      the seed range, both ends included
  --commit SHA      the commit measured; the harness runs no git
  --cap N           decisions after which a game counts as capped (20000)
  --out PATH        the result file (target/pair/<candidate>-vs-<field>-<A>-<B>.json,
                    with --seats target/pair/seats-<W>-<X>-<Y>-<Z>-<A>-<B>.json)
  --lists DIR       four `.ids.tsv` deck lists, instead of the fixed decks
  --standins true   with --lists: stand in for cards that do not compile
  --self-check NAME run NAME against itself and check the pairing
  --defaults K=V;.. keys every search arm reads before its own [K=V;...] block
                    (runs/README.md, \"Search seat roles and layers\")
  --report qgap     after the cost row, each tree arm's root Q-gap (best minus
                    chosen), chosen visit share and Q span (report only)
  --record DIR      every game as a gxgame/1 frame in DIR/<result stem>.gxgame
                    (a path under target/; off by default)
  --train-record DIR the first-listed arm's searched decisions as a gxtrain/1
                    file in DIR/<result stem>.gxtrain (under target/; off by default)
  --train-encoder NAME  the seat encoder those samples read (rows/2)
  --train-all-seats     with --train-record: record searched decisions from every
                        seat, not only the first-listed arm

SETTINGS of the sequential read (report only; with --seats each arm's, the run
stopping once every arm has a verdict), each as its flag or as its key in the
[rule] table of --rule FILE, never both (docs/eval/README.md, \"The rule table\"):
  --rule FILE             read the keys of FILE's [rule] table
  --rule-read NAME        and [rule.NAME]'s over them
";

/// The usage text: the flags, then every setting's.
fn usage() -> String {
    format!("{USAGE}{}", seq::rule::usage())
}

/// The parsed arguments.
struct Args {
    candidate: String,
    field: String,
    seeds: (u64, u64),
    cap: u64,
    out: Option<PathBuf>,
    commit: String,
    lists: Option<PathBuf>,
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
    seats: Option<[String; N]>,
    /// `--report qgap`: print each tree arm's root Q-gap histograms.
    qgap: bool,
    /// `--record DIR`: where the run's game record goes.
    record: Option<PathBuf>,
    /// `--train-record DIR`: where the run's training record goes.
    train: Option<PathBuf>,
    /// `--train-encoder NAME`: its encoder.
    encoder: String,
    /// `--train-all-seats`: record searched decisions from every seat.
    train_all_seats: bool,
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

    /// `--record DIR`'s and `--train-record DIR`'s writers over `t`, `arms`
    /// the listed arms' labels (the first is the one a training record
    /// samples); each `None` without its flag. A file is the result file's
    /// stem in its DIR.
    fn recorder(&self, t: &game::Tables, arms: [String; N]) -> Result<record::Sinks, String> {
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
        let h = record::header(t, &self.commit, arms, self.cap);
        let mut sinks = record::Sinks::default();
        if let Some(dir) = &self.record {
            let path = place("--record", dir, "gxgame")?;
            sinks.game = Some(record::Writer::create(&path, &h)?);
        }
        if let Some(dir) = &self.train {
            let path = place("--train-record", dir, "gxtrain")?;
            let digest = if self.record.is_some() {
                gx_log::train::record_digest(&h)
            } else {
                0
            };
            sinks.train = Some(
                train::Trainer::create(&path, &self.encoder, &self.commit, &label, digest)?
                    .with_all_seats(self.train_all_seats),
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

/// `A..B` or `A..=B`, both ends included.
fn parse_seeds(text: &str) -> Result<(u64, u64), String> {
    let (a, b) = text
        .split_once("..")
        .ok_or_else(|| format!("--seeds {text}: expected A..B"))?;
    let b = b.strip_prefix('=').unwrap_or(b);
    let a: u64 = a
        .trim()
        .parse()
        .map_err(|_| format!("--seeds {text}: {a:?} is not a seed"))?;
    let b: u64 = b
        .trim()
        .parse()
        .map_err(|_| format!("--seeds {text}: {b:?} is not a seed"))?;
    if b < a {
        return Err(format!("--seeds {text}: B is before A"));
    }
    Ok((a, b))
}

/// `W,X,Y,Z`: four arm names, one per seat, none empty. Commas inside `[...]`
/// arm options (e.g. `signals=life,hand,...`) do not split arms.
fn parse_seats(text: &str) -> Result<[String; N], String> {
    let mut names = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| format!("--seats {text}: unmatched `]`"))?;
            }
            ',' if depth == 0 => {
                names.push(text[start..i].trim().to_owned());
                start = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(format!("--seats {text}: unclosed `[`"));
    }
    names.push(text[start..].trim().to_owned());
    if names.iter().any(String::is_empty) {
        return Err(format!("--seats {text}: an empty arm name"));
    }
    names
        .try_into()
        .map_err(|_| format!("--seats {text}: four arm names, one per seat"))
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut candidate = None;
    let mut field = None;
    let mut seeds = None;
    let mut cap = 20_000u64;
    let mut out = None;
    let mut commit = None;
    let mut lists = None;
    let mut self_check = None;
    let mut standins = false;
    let mut seats = None;
    let mut defaults = None;
    let mut qgap = false;
    let mut record = None;
    let mut train = None;
    let mut encoder = None;
    let mut train_all_seats = false;
    let mut settings = seq::rule::Given::default();
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag == "--train-all-seats" {
            train_all_seats = true;
            i += 1;
            continue;
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("{flag}: a value follows"))?;
        match flag {
            "--candidate" => candidate = Some(value.clone()),
            "--field" => field = Some(value.clone()),
            "--seeds" => seeds = Some(parse_seeds(value)?),
            "--commit" => commit = Some(value.clone()),
            "--cap" => {
                cap = value
                    .parse()
                    .map_err(|_| format!("--cap {value}: not a count"))?
            }
            "--out" => out = Some(PathBuf::from(value)),
            "--defaults" => defaults = Some(value.clone()),
            "--lists" => lists = Some(PathBuf::from(value)),
            "--record" => record = Some(PathBuf::from(value)),
            "--train-record" => train = Some(PathBuf::from(value)),
            "--train-encoder" => encoder = Some(value.clone()),
            "--self-check" => self_check = Some(value.clone()),
            "--seats" => seats = Some(parse_seats(value)?),
            "--report" => match value.as_str() {
                "qgap" => qgap = true,
                _ => return Err(format!("--report {value}: qgap is the one report")),
            },
            "--standins" => {
                standins = match value.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(format!("--standins {value}: true or false")),
                }
            }
            other if settings.take(other, value)? => {}
            other => return Err(format!("{other}: not an option\n{}", usage())),
        }
        i += 2;
    }
    let commit = commit.ok_or_else(|| format!("--commit SHA is required\n{}", usage()))?;
    let seeds = seeds.ok_or_else(|| format!("--seeds A..B is required\n{}", usage()))?;
    let read = settings.read(seeds.1 - seeds.0 + 1)?;
    let keyed = |n: String| arm::keyed(&n, defaults.as_deref());
    let (candidate, field) = (candidate.map(keyed), field.map(keyed));
    let (self_check, seats) = (
        self_check.map(keyed),
        seats.map(|s: [String; N]| s.map(keyed)),
    );
    if seats.is_some() && (candidate.is_some() || field.is_some() || self_check.is_some()) {
        return Err("--seats names every seat; no --candidate, --field or --self-check".to_owned());
    }
    if self_check.is_some() && (candidate.is_some() || field.is_some()) {
        return Err(
            "--self-check seats its arm in every seat; no --candidate or --field".to_owned(),
        );
    }
    let (candidate, field) = match (&self_check, &seats) {
        (Some(name), _) => (name.clone(), name.clone()),
        (None, Some(_)) => (String::new(), String::new()),
        (None, None) => (
            candidate.ok_or_else(|| format!("--candidate NAME is required\n{}", usage()))?,
            field.ok_or_else(|| format!("--field NAME is required\n{}", usage()))?,
        ),
    };
    if encoder.is_some() && train.is_none() {
        return Err("--train-encoder names the encoder of --train-record DIR".to_owned());
    }
    if train_all_seats && train.is_none() {
        return Err("--train-all-seats requires --train-record DIR".to_owned());
    }
    // `--self-check` reads no sequence: the null is its only verdict.
    let checking = self_check.is_some();
    Ok(Args {
        candidate,
        field,
        seeds,
        cap,
        out,
        commit,
        lists,
        self_check,
        standins,
        seq: if checking { None } else { read.delta },
        bounds: if checking {
            seq::Bounds::today(1)
        } else {
            read.bounds
        },
        rule: read.source,
        seats,
        qgap,
        record,
        train,
        encoder: encoder.unwrap_or_else(|| train::ENCODER.to_owned()),
        train_all_seats,
    })
}

/// One game of the schedule, and what it scored.
struct Row {
    seed: u64,
    rotation: usize,
    /// `None` when the game stalled; the reason then.
    played: Option<Played>,
    stalled: Option<String>,
    /// The candidate's win share and place, 0 when it stalled.
    share: f64,
    place: f64,
}

/// Every game of the schedule.
fn schedule(
    policies: &Policies,
    a: &Args,
    t: &game::Tables,
    w: &mut record::Sinks,
) -> Result<Vec<Row>, String> {
    let mut rows = Vec::with_capacity(((a.seeds.1 - a.seeds.0 + 1) as usize) * ROTATIONS);
    for seed in a.seeds.0..=a.seeds.1 {
        for rotation in 0..ROTATIONS {
            let mut arms = match &a.self_check {
                Some(name) => arm::table(policies, name, name, rotation, &t.book, &t.facts)?,
                None => arm::table(
                    policies,
                    &a.candidate,
                    &a.field,
                    rotation,
                    &t.book,
                    &t.facts,
                )?,
            };
            match record::play(t, seed, rotation, &mut arms, a.cap, w) {
                Ok(played) => {
                    let share = stats::shares(&played)[rotation];
                    let place = stats::places(&played)[rotation];
                    rows.push(Row {
                        seed,
                        rotation,
                        played: Some(played),
                        stalled: None,
                        share,
                        place,
                    });
                }
                Err(why) => {
                    eprintln!("pair: seed {seed} rotation {rotation}: excluded, {why}");
                    rows.push(Row {
                        seed,
                        rotation,
                        played: None,
                        stalled: Some(why),
                        share: 0.0,
                        place: 0.0,
                    });
                }
            }
        }
        // `--seq`: stop at the first verdict. It reads completed seeds only,
        // in seed order, so the stop is the same seed on every run.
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
fn by_seat(rows: &[Row]) -> Vec<SeatRow> {
    (0..ROTATIONS)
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

fn table(a: &Args) -> Result<game::Tables, String> {
    match &a.lists {
        Some(dir) => game::lists(Path::new(dir), a.standins),
        None => game::fixed(),
    }
}

/// `pair`'s run: the schedule, the statistics, the document and the summary.
fn execute(policies: &Policies, a: &Args, argv: &[String]) -> Result<(), String> {
    if let Some(names) = &a.seats {
        return seats::execute(policies, a, names, argv);
    }
    // The arm's own name is the label a result is compared by, so a registry
    // alias cannot make two runs of one arm look like two arms.
    let t = table(a)?;
    let candidate = arm::arm(policies, &a.candidate, &t.book, &t.facts)?
        .name()
        .to_owned();
    let field = arm::arm(policies, &a.field, &t.book, &t.facts)?
        .name()
        .to_owned();
    let mut w = a.recorder(&t, [&candidate, &field, &field, &field].map(String::clone))?;
    let rows = schedule(policies, a, &t, &mut w)?;
    let (win_seeds, place_seeds) = (series(&rows, a, |r| r.share), series(&rows, a, |r| r.place));
    let (win_blocks, place_blocks) = (stats::flat(&win_seeds), stats::flat(&place_seeds));
    let win_share = stats::estimate(&win_blocks, 0.25);
    let place = stats::estimate(&place_blocks, 2.5);
    let seq = a
        .seq
        .map(|d| seq::read(&win_seeds, &place_seeds, d, &a.bounds));
    let dropped = stats::dropped(rows.iter().filter(|r| r.played.is_none()).map(|r| r.seed));
    let by_seat = by_seat(&rows);
    let games = rows.len() as u64;
    let stalled = rows.iter().filter(|r| r.played.is_none()).count() as u64;
    let capped = rows
        .iter()
        .filter(|r| r.played.as_ref().is_some_and(|p| p.capped))
        .count() as u64;
    let decisions: u64 = rows
        .iter()
        .filter_map(|r| r.played.as_ref())
        .map(|p| p.decisions)
        .sum();
    let decks = match &t.source {
        game::Source::Fixed => Decks::Fixed,
        game::Source::Lists(stems) => Decks::Lists(stems),
    };
    let report = Report {
        commit: &a.commit,
        command: argv,
        rule: a.rule.as_ref(),
        seats: N,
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
    if let Some(cost) = search_arm::report() {
        println!("{cost}");
    }
    if a.qgap {
        println!("{}", search_arm::qgap::report());
    }
    for line in w.finish()? {
        println!("{line}");
    }
    if a.self_check.is_some() {
        self_check(&rows, a, win_share, place)?;
    }
    Ok(())
}

/// `, read at a sequential stop after seed S` when `--seq` stopped the run
/// before the end of its seed range: the intervals beside it are over the
/// seeds read, and they lean away from the null at a stop, so the verdict is
/// the reading (design.md section 3.6). Empty otherwise.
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
        if seed_rows.len() != ROTATIONS {
            return Err(format!(
                "self-check {name}: seed {seed} played {} games, {ROTATIONS} needed",
                seed_rows.len()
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
    if !at_null(win_share, 0.25) {
        return Err(format!(
            "self-check {name}: win share {} is not 0.25 with zero width",
            span(win_share)
        ));
    }
    if !at_null(place, 2.5) {
        return Err(format!(
            "self-check {name}: place {} is not 2.5 with zero width",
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
    execute(policies, &args, argv)
}

/// The program entry: reads `std::env::args`, prints a refusal, and exits 2
/// for a bad command line and 1 for a failed run.
pub fn main_with(policies: &Policies) -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse(&argv) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match execute(policies, &args, &argv) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pair: {e}");
            ExitCode::FAILURE
        }
    }
}
