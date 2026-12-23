//! `play`: batched four-seat play from a TOML run file (see
//! `docs/bench/methods.md`, "Batched play"). Shared by the `play` example and
//! `tests/play_suites.rs`.
#![allow(dead_code)]

mod decks;
mod evidence;
pub mod game;
pub mod ledger;
pub mod live;
pub mod metrics;
pub mod peaks;
mod policy_seat;
pub mod pools;
mod report;
mod rows;
pub mod runfile;
pub mod runner;
pub mod search;
mod seat;
mod soak;
mod spec;
pub mod trace;
mod watched;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::OnceLock;

use gx_policy::Policies;

// The test reads `prepare`; the example does not.
#[allow(unused_imports)]
pub use decks::{IdsSource, PrepError, prepare};
#[allow(unused_imports)]
pub use evidence::error_variant;
pub use rows::Row;
pub use runfile::RunFile;
#[allow(unused_imports)]
pub use soak::{SoakDone, soak};
#[allow(unused_imports)]
pub use trace::reapply;

use runner::{Item, Shared, play_items};

/// The policies the command line seats: every baseline of `gx_policy`
/// ([`Policies::builtin`]). A `[[seat]]` names one of these, the bench world's
/// `commander` or `uniform` (`game::policy_of`), or `search` (`seat.rs`). A
/// caller with bots of its own builds a [`Policies`] and passes it to
/// [`RunFile::read`] and [`execute`].
pub fn policies() -> &'static Policies {
    static BUILTIN: OnceLock<Policies> = OnceLock::new();
    BUILTIN.get_or_init(Policies::builtin)
}

/// Items replayed for `same_at_workers`.
const SAME_ITEMS: usize = 40;

/// Options of a run.
#[derive(Default)]
pub struct Opts {
    pub workers: usize,
    pub resume: bool,
    /// Continuous mode: the directory every soak path is relative to
    /// (`GX_SOAK_DIR`).
    pub soak_dir: Option<std::path::PathBuf>,
    /// The card ledger file a batch run appends to (`GX_LEDGER`); the soak keeps its own.
    pub ledger: Option<(std::path::PathBuf, ledger::Shared)>,
    /// Tests only: panic at this decision of every game.
    pub fault_panic_at: Option<u64>,
    /// Tests only: stop the soak after this many games, as a stop request would.
    pub stop_after_games: Option<u64>,
    /// `--live SECS`: seconds between writes of `<out>.live.json` (0 = off, the default here).
    pub live: u64,
}

/// A run that could not finish: its exit code (2 bad run file or out file, 3
/// card data missing, 1 otherwise) and message.
#[derive(Debug)]
pub struct Fail {
    pub code: u8,
    pub msg: String,
}

fn fail<T>(code: u8, msg: impl Into<String>) -> Result<T, Fail> {
    Err(Fail {
        code,
        msg: msg.into(),
    })
}

/// A finished run.
pub struct Done {
    /// 0 when every expectation held, else 1.
    pub code: u8,
    /// Each expectation that failed, with its value.
    pub failures: Vec<String>,
    /// The one-line JSON summary.
    pub summary: String,
    pub rows: Vec<Row>,
    /// The pool peaks table (`[run] peaks`), empty when the key is off.
    pub peaks: String,
    /// The one line of what the watch over the games counted.
    pub watched: String,
}

/// The short commit of the checkout holding `dir`, or `unknown`.
fn commit_of(dir: &Path) -> String {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--short=10", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map_or_else(|| "unknown".to_owned(), |s| s.trim().to_owned())
}

/// The run's items in canonical order: by order, then seed.
fn items_of(n_orders: usize, seeds: (u64, u64)) -> Vec<Item> {
    let per = (seeds.1 - seeds.0 + 1) as usize;
    (0..n_orders)
        .flat_map(|o| (0..per).map(move |s| (o, seeds.0 + s as u64)))
        .enumerate()
        .map(|(idx, (order, seed))| Item { idx, order, seed })
        .collect()
}

/// Reads `out`'s rows for `--resume`; a row of another commit or seats, or
/// outside this run, is refused rather than mixed in.
fn existing_rows(
    out: &Path,
    commit: &str,
    labels: &[&str],
    seats_of: &dyn Fn(usize) -> String,
    keys: &BTreeMap<(String, u64), usize>,
) -> Result<BTreeMap<usize, Row>, Fail> {
    let text = match std::fs::read_to_string(out) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return fail(2, format!("{}: {e}", out.display())),
    };
    let mut have = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let at = |m: String| Fail {
            code: 2,
            msg: format!("{}:{}: {m}", out.display(), i + 1),
        };
        let r = Row::parse(line).map_err(at)?;
        let at = |m: &str| Fail {
            code: 2,
            msg: format!("{}:{}: {m}; move the file aside", out.display(), i + 1),
        };
        let Some(&idx) = keys.get(&(r.order.clone(), r.seed)) else {
            if r.commit != commit || !labels.contains(&r.seats.as_str()) {
                return Err(at("a row of another commit or seats"));
            }
            return Err(at("a row outside this run"));
        };
        if r.commit != commit || r.seats != seats_of(idx) {
            return Err(at("a row of another commit or seats"));
        }
        if have.insert(idx, r).is_some() {
            return Err(at("a game twice"));
        }
    }
    Ok(have)
}

/// The seat list of a run's rows, and the same list with seats 0 and 1 exchanged.
fn seat_labels(rf: &RunFile) -> (String, String) {
    let labels: Vec<String> = rf.seats.iter().map(runfile::SeatSpec::label).collect();
    let mut swapped = labels.clone();
    swapped.swap(0, 1);
    let (mut seats, mut swapped) = (labels.join(","), swapped.join(","));
    if rf.run.game.autopay {
        seats.push_str(";autopay");
        swapped.push_str(";autopay");
    }
    (seats, swapped)
}

/// `same_at_workers`: the first items replayed at each worker count give the same rows.
fn same_at(sh: &Shared<'_>, items: &[Item], rows: &[Row], counts: &[usize]) -> Result<(), String> {
    let first = &items[..SAME_ITEMS.min(items.len())];
    let want: Vec<String> = rows.iter().take(first.len()).map(Row::to_json).collect();
    for &n in counts {
        let got: Vec<String> = play_items(sh, first, n, &mut |_| {})
            .iter()
            .map(Row::to_json)
            .collect();
        if let Some(i) = got.iter().zip(&want).position(|(a, b)| a != b) {
            return Err(format!("item {i} differs at {n} workers"));
        }
    }
    Ok(())
}

/// One more pass on this thread, in item order: the tables never depend on the worker count.
fn print_metrics(sh: &Shared<'_>, items: &[Item]) {
    let mut m = metrics::Metrics::default();
    let mut cache = None;
    for it in items {
        let mut x = game::Extras {
            metrics: Some(&mut m),
            ..game::Extras::default()
        };
        runner::one_game_x(sh, &mut cache, it, &mut x);
    }
    eprintln!("{}", m.table());
}

/// The tables a run file asks for, after the games; the pool peaks table is returned.
fn print_tables(rf: &RunFile, sh: &Shared<'_>, items: &[Item]) -> String {
    if rf.run.metrics {
        print_metrics(sh, items);
    }
    if rf.run.peaks {
        peaks_table(sh, items)
    } else {
        String::new()
    }
}

/// The pool peaks, in one more pass on this thread in item order, so they never depend on the worker count.
fn peaks_table(sh: &Shared<'_>, items: &[Item]) -> String {
    let mut p = peaks::Peaks::default();
    let mut cache = None;
    for it in items {
        p.game(it.order, it.seed);
        let mut x = game::Extras {
            peaks: Some(&mut p),
            ..game::Extras::default()
        };
        runner::one_game_x(sh, &mut cache, it, &mut x);
    }
    let table = p.table();
    eprintln!("{table}");
    table
}

/// Plays the items not in `have`, appends their rows to `out` as they finish, and returns every
/// row in item order (a resumed file is rewritten in order).
fn write_rows(
    sh: &Shared<'_>,
    items: &[Item],
    out: &Path,
    workers: usize,
    have: BTreeMap<usize, Row>,
) -> Result<Vec<Row>, Fail> {
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| Fail {
            code: 1,
            msg: format!("{}: {e}", dir.display()),
        })?;
    }
    let io = |e: std::io::Error| Fail {
        code: 1,
        msg: format!("{}: {e}", out.display()),
    };
    let file = if have.is_empty() {
        std::fs::File::create(out)
    } else {
        std::fs::OpenOptions::new().append(true).open(out)
    }
    .map_err(io)?;
    let mut w = std::io::BufWriter::new(file);
    let pending: Vec<Item> = items
        .iter()
        .copied()
        .filter(|it| !have.contains_key(&it.idx))
        .collect();
    let mut write_err = None;
    let fresh = play_items(sh, &pending, workers, &mut |r| {
        if let Err(e) = writeln!(w, "{}", r.to_json()) {
            write_err.get_or_insert(e);
        }
    });
    if let Some(e) = write_err.or_else(|| w.flush().err()) {
        return Err(io(e));
    }
    drop(w);
    let mut by_idx = have;
    let resumed = !by_idx.is_empty();
    for (it, r) in pending.iter().zip(fresh) {
        by_idx.insert(it.idx, r);
    }
    let rows: Vec<Row> = by_idx.into_values().collect();
    if resumed {
        // Resumed rows were appended out of canonical order: rewrite in order.
        let tmp = out.with_extension("jsonl.tmp");
        let text: String = rows.iter().map(|r| r.to_json() + "\n").collect();
        std::fs::write(&tmp, text)
            .and_then(|()| std::fs::rename(&tmp, out))
            .map_err(io)?;
    }
    Ok(rows)
}

/// The run's orders with their names and, under `seat_swap`, each played again on the same deal
/// with the policies of seat positions 0 and 1 exchanged (`legs` marks those).
fn orders_with_legs(rf: &RunFile) -> (Vec<[u8; 4]>, Vec<String>, Vec<bool>) {
    let mut orders = rf.run.orders.list();
    let mut order_names: Vec<String> = orders.iter().map(runfile::order_name).collect();
    let mut legs = vec![false; orders.len()];
    if rf.run.swap {
        let n = orders.len();
        for k in 0..n {
            orders.push(orders[k]);
            order_names.push(format!("{}{}", order_names[k], spec::SWAP_MARK));
            legs.push(true);
        }
    }
    (orders, order_names, legs)
}

/// Plays the run and checks its expectations. The summary's wall time is the
/// one clock read: rows carry none.
#[allow(clippy::disallowed_methods)]
pub fn execute(
    rf: &RunFile,
    opts: &Opts,
    ids: IdsSource<'_>,
    policies: &Policies,
) -> Result<Done, Fail> {
    let started = std::time::Instant::now();
    let prep = match decks::prepare(&rf.run, ids) {
        Ok(p) => p,
        Err(PrepError::Absent) => {
            return fail(3, format!("card data missing: {}", gx_front::ogram::ABSENT));
        }
        Err(PrepError::Bad(m)) => return fail(2, m),
    };
    let (orders, order_names, legs) = orders_with_legs(rf);
    let commit = commit_of(rf.path.parent().unwrap_or(Path::new(".")));
    if let Some(s) = rf
        .seats
        .iter()
        .find(|s| runfile::is_bot(&s.policy) && policies.info(&s.policy).is_none())
    {
        let valid = runfile::valid_names(policies).join(", ");
        return fail(2, format!("unknown policy `{}`; valid: {valid}", s.policy));
    }
    let names = rf
        .seats
        .iter()
        .filter(|s| s.search.is_none() && !runfile::is_bot(&s.policy))
        .map(|s| s.policy.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let mut setup = game::Setup::of(rf, policies);
    setup.policy = game::policy_of(&names).map_err(|m| Fail { code: 2, msg: m })?;
    let (seats, swapped_seats) = seat_labels(rf);
    let sh = Shared {
        prep: &prep,
        orders: &orders,
        order_names: &order_names,
        cap: rf.run.cap,
        setup,
        policies,
        commit: &commit,
        seats: &seats,
        swap: rf.run.swap.then_some(runner::Swap {
            legs: &legs,
            seats: &swapped_seats,
        }),
        stop: None,
        fault: opts.fault_panic_at,
        ledger: opts.ledger.as_ref().map(|l| &l.1),
    };
    let items = items_of(orders.len(), rf.run.seeds);
    let seats_of = |idx: usize| {
        if legs[items[idx].order] {
            swapped_seats.clone()
        } else {
            seats.clone()
        }
    };
    let keys: BTreeMap<(String, u64), usize> = items
        .iter()
        .map(|it| ((order_names[it.order].clone(), it.seed), it.idx))
        .collect();

    let out = &rf.run.out;
    let have = if opts.resume {
        existing_rows(out, &commit, &[&seats, &swapped_seats], &seats_of, &keys)?
    } else {
        BTreeMap::new()
    };
    let meta = live::Meta {
        arms: vec![seats.clone()],
        lists: order_names.join(","),
        seeds: rf.run.seeds,
        commit: commit.clone(),
        command: std::env::args().collect(),
        total: (items.len() - have.len()) as u64,
    };
    let rows = rows_live(&sh, &items, out, opts, have, meta)?;
    // Before `same_at` plays some of the games again.
    let watched = watched::line(&rows);

    let same = rf
        .expect
        .same_at_workers
        .as_ref()
        .map(|counts| same_at(&sh, &items, &rows, counts));
    let peaks = print_tables(rf, &sh, &items);
    let verdicts = report::verdicts(rf, &rows, same);
    let failures = failures(&verdicts, &rows);
    let summary = report::summary(
        rf,
        &prep.stamp.json(),
        &commit,
        &rows,
        opts.workers,
        started.elapsed().as_millis(),
        &verdicts,
    );
    Ok(Done {
        code: u8::from(!failures.is_empty()),
        failures,
        summary,
        rows,
        peaks,
        watched,
    })
}

/// The ids list of `stem` from the committed lists directory (or
/// `GX_DECKS_DIR`), found by walking up from the run file.
fn ids_from_disk(run_file: &Path) -> impl Fn(&str) -> Result<String, String> {
    let from = run_file.parent().map(Path::to_path_buf).unwrap_or_default();
    move |stem: &str| {
        let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("GX_DECKS_DIR")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .into_iter()
            .collect();
        let start = from.canonicalize().unwrap_or_else(|_| from.clone());
        dirs.extend(
            start
                .ancestors()
                .map(|a| a.join("crates/gx-bench/tests/m1")),
        );
        let file = format!("{stem}.ids.tsv");
        dirs.iter()
            .map(|d| d.join(&file))
            .find(|p| p.is_file())
            .ok_or_else(|| format!("no {file} (set GX_DECKS_DIR or run inside the repository)"))
            .and_then(|p| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display())))
    }
}

/// `write_rows` with the live writer around it, when `opts.live` asks for one.
fn rows_live(
    sh: &Shared<'_>,
    items: &[Item],
    out: &Path,
    opts: &Opts,
    have: BTreeMap<usize, Row>,
    meta: live::Meta,
) -> Result<Vec<Row>, Fail> {
    let live = (opts.live > 0).then(|| {
        let run = live::Run::new(meta);
        run.enter();
        let every = std::time::Duration::from_secs(opts.live);
        live::Writer::start(run, live::path_for(out), every)
    });
    let rows = write_rows(sh, items, out, opts.workers, have);
    // Before `same_at` and the metrics pass play games again: only the run's own games count.
    let flushed = opts.ledger.as_ref().map_or(Ok(()), ledger::flush);
    if let Some(w) = live {
        live::Run::leave();
        w.finish();
    }
    rows.and_then(|r| flushed.map(|()| r).map_err(|msg| Fail { code: 1, msg }))
}

const USAGE: &str = "usage: play RUNFILE.toml [--workers N] [--resume] [--live SECS] [--soak-dir DIR]\n       play --check RUNFILE.toml...";

fn bad(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(2)
}

/// The lines that fail a run: an expectation that did not hold, and every
/// engine error or panic whatever the file expects. A capacity stall
/// (`stalls`) is a counted stop and fails nothing.
fn failures(verdicts: &[report::Verdict], rows: &[Row]) -> Vec<String> {
    let broken = rows
        .iter()
        .filter(|r| matches!(r.outcome.as_str(), "error" | "panic"));
    let held = verdicts.iter().filter(|v| !v.held);
    let lines = held.map(|v| format!("FAIL {}: got {}", v.line, v.value));
    let lines = lines.chain(broken.map(|r| {
        let why = r.message.as_deref().unwrap_or("");
        format!(
            "FAIL {} seed {} order {}: {why}",
            r.outcome, r.seed, r.order
        )
    }));
    lines.collect()
}

/// The command line; the exit code.
pub fn cli(args: &[String]) -> ExitCode {
    if args.first().map(String::as_str) == Some("--check") {
        if args.len() < 2 {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
        let mut bad = false;
        for f in &args[1..] {
            match RunFile::read(Path::new(f), policies()) {
                Ok(_) => println!("ok {f}"),
                Err(e) => {
                    eprintln!("{e}");
                    bad = true;
                }
            }
        }
        return ExitCode::from(if bad { 2 } else { 0 });
    }
    let mut file = None;
    let mut opts = Opts {
        workers: std::thread::available_parallelism()
            .map_or(1, |n| n.get().saturating_sub(2).max(1)),
        resume: false,
        live: 5,
        ledger: std::env::var_os("GX_LEDGER")
            .filter(|s| !s.is_empty())
            .map(|p| (std::path::PathBuf::from(p), ledger::Shared::default())),
        soak_dir: std::env::var_os("GX_SOAK_DIR")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from),
        ..Opts::default()
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--resume" => opts.resume = true,
            "--live" => match it.next().and_then(|v| v.parse().ok()) {
                Some(n) => opts.live = n,
                None => return bad("--live wants seconds (0 = off)"),
            },
            "--soak-dir" => match it.next() {
                Some(d) => opts.soak_dir = Some(std::path::PathBuf::from(d)),
                None => return bad("--soak-dir wants a directory"),
            },
            "--workers" => match it
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|&n| n >= 1)
            {
                Some(n) => opts.workers = n,
                None => return bad("--workers wants a number, at least 1"),
            },
            f if !f.starts_with("--") && file.is_none() => file = Some(f.to_owned()),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(file) = file else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let path = Path::new(&file);
    let rf = match RunFile::read(path, policies()) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if rf.soak.is_some() {
        return match soak(&rf, &opts, &ids_from_disk(path)) {
            Ok(done) => {
                for f in &done.failures {
                    println!("{f}");
                }
                println!("{}", watched::counts());
                println!("{}", done.summary);
                ExitCode::from(done.code)
            }
            Err(f) => {
                eprintln!("play: {}", f.msg);
                ExitCode::from(f.code)
            }
        };
    }
    match execute(&rf, &opts, &ids_from_disk(path), policies()) {
        Ok(done) => {
            for f in &done.failures {
                println!("{f}");
            }
            println!("{}", done.watched);
            println!("{}", done.summary);
            ExitCode::from(done.code)
        }
        Err(f) => {
            eprintln!("play: {}", f.msg);
            ExitCode::from(f.code)
        }
    }
}
