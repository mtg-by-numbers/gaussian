//! `gx-bench <bench> <n> [seats]`: runs one bench's setup, then its measured
//! body `n` times, and prints `bench=<name> seats=<s> n=<n> allocs=<a>
//! bytes=<b>`. `gx-bench --list` prints `name seats per waiting unit`, one
//! bench per line, tab-separated; `gx-bench --sizes` prints `seats store
//! derived scratch` bytes per layout (14 "Flow: one batch measurement").
//! `gx-bench --scale <op> <n> <seats> <perms> <effects> <triggers>
//! <replacements> <yard>` runs one scaling op at one board point
//! (docs/bench/scaling.md); `--list-scale` lists the registered base points.
//! `--search-sim-cmdr` prints the Commander search sim's sameness report, and
//! `--search-tree-cmdr` the tree's: per root and budget its counters and an
//! `Outcome` hash.
//! `gx-bench --cmdr-table <n|check|turns|turn:T> <seeds> <list.ids.tsv>...` runs the Commander
//! set's bench (`gx_bench::cmdr_set`) on any one to four lists, repeated to four seats; `turns`
//! prints a line for each turn and `turn:T` one for each decision of turn T.
//! `gx-bench --decks <list>... [--play N] [--turns T] [--json <path>]
//! [--counts] [--top K] [--strip | --standins]` reports whether each Commander deck list (names,
//! pasted form) is playable and why not, and plays the first four at one
//! table (`gx_bench::real_cmdr::names::run`).

gx_alloc::install!();

use std::process::ExitCode;

/// A report mode's result: the report on stdout, `SKIP` when the release is
/// absent, the error on stderr.
fn report(r: Result<Option<String>, gx_bench::suite::Error>, what: &str) -> ExitCode {
    match r {
        Ok(Some(text)) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Ok(None) => {
            println!("{what}: SKIP: {}", gx_bench::transition::n4::absent());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("gx-bench: {what} failed at {}: {}", e.at, e.what);
            ExitCode::FAILURE
        }
    }
}

fn list(benches: impl Iterator<Item = &'static gx_bench::suite::Bench>) -> ExitCode {
    for b in benches {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            b.name, b.seats, b.per, b.waiting, b.unit
        );
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--list") {
        return list(gx_bench::suite::all());
    }
    if args.first().map(String::as_str) == Some("--list-scale") {
        return list(gx_bench::suite::scaling());
    }
    if args.first().map(String::as_str) == Some("--list-policy") {
        return list(gx_bench::suite::policy_cost());
    }
    if args.first().map(String::as_str) == Some("--decks") {
        return ExitCode::from(gx_bench::real_cmdr::names::run(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("--scale") {
        return scale(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--sizes") {
        use gx_bench::transition::{n2, n4, n8};
        for (seats, store, derived, scratch) in [n4::SIZES, n8::SIZES, n2::SIZES] {
            println!("{seats}\t{store}\t{derived}\t{scratch}");
        }
        return ExitCode::SUCCESS;
    }
    if args.first().map(String::as_str) == Some("--random-game") {
        let seed = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(1);
        let games = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(1);
        let mut trace = String::new();
        return match gx_bench::transition::n4::random_games(seed, games, 40, &mut trace) {
            Ok(Some(s)) => {
                eprint!("{trace}");
                println!("random seed={seed} games={games} last: {s:?}");
                ExitCode::SUCCESS
            }
            Ok(None) => {
                println!("random_game: SKIP: {}", gx_bench::transition::n4::absent());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("gx-bench: random game failed at {}: {}", e.at, e.what);
                ExitCode::FAILURE
            }
        };
    }
    if args.first().map(String::as_str) == Some("--search-sim") {
        let autopay = args.get(1).map(String::as_str) == Some("autopay");
        return report(
            gx_bench::transition::n4::search_sim_report_with(autopay),
            "search_sim",
        );
    }
    if args.first().map(String::as_str) == Some("--search-sim-cmdr") {
        return report(
            gx_bench::transition::n4::search_sim_cmdr_report(),
            "search_sim_cmdr",
        );
    }
    if args.first().map(String::as_str) == Some("--search-tree-cmdr") {
        return report(
            gx_bench::transition::n4::search_tree_cmdr_report(),
            "search_tree_cmdr",
        );
    }
    if args.first().map(String::as_str) == Some("--cmdr-table") {
        return cmdr_table(&args[1..]);
    }
    let (Some(name), Some(n)) = (
        args.first(),
        args.get(1).and_then(|n| n.parse::<u64>().ok()),
    ) else {
        eprintln!(
            "usage: gx-bench <bench> <n> [seats] | --list | --decks <list>... [--play N] [--json <path>] [--strip | --standins]"
        );
        return ExitCode::from(2);
    };
    let seats = args.get(2).and_then(|s| s.parse::<u8>().ok()).unwrap_or(4);
    let Some(b) = gx_bench::suite::find(name, seats) else {
        eprintln!("gx-bench: no bench {name} at {seats} seats");
        return ExitCode::from(2);
    };
    match (b.run)(n) {
        Ok(r) => {
            println!(
                "bench={name} seats={seats} n={n} allocs={} bytes={} work={}",
                r.allocs, r.bytes, r.work
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!(
                "gx-bench: {name} at {seats} seats failed at {}: {}",
                e.at, e.what
            );
            ExitCode::FAILURE
        }
    }
}

/// `--scale <op> <n> <seats> <perms> <effects> <triggers> <replacements> <yard> [links]`
/// (`links` defaults to 0, so the sweep's eight-argument form is unchanged).
fn scale(a: &[String]) -> ExitCode {
    use gx_bench::scale_prog::{Point, ScaleOp};
    let num = |i: usize| a.get(i).and_then(|x| x.parse::<u64>().ok());
    let (
        Some(op),
        Some(n),
        Some(seats),
        Some(perms),
        Some(effects),
        Some(triggers),
        Some(repl),
        Some(yard),
    ) = (
        a.first().and_then(|o| ScaleOp::parse(o)),
        num(1),
        num(2),
        num(3),
        num(4),
        num(5),
        num(6),
        num(7),
    )
    else {
        eprintln!(
            "usage: gx-bench --scale <op> <n> <seats> <perms> <effects> <triggers> <replacements> <yard> [links]"
        );
        return ExitCode::from(2);
    };
    let small = |v: u64| u16::try_from(v).unwrap_or(u16::MAX);
    let p = Point {
        seats: u8::try_from(seats).unwrap_or(u8::MAX),
        perms: small(perms),
        effects: small(effects),
        triggers: small(triggers),
        replacements: small(repl),
        yard: small(yard),
        links: small(a.get(8).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0)),
    };
    let r = if seats <= 4 {
        gx_bench::transition::n4::scale_run(op, &p, n)
    } else {
        gx_bench::transition::n8::scale_run(op, &p, n)
    };
    match r {
        Ok(r) => {
            println!(
                "bench=scale_{} seats={seats} n={n} allocs={} bytes={} work={}",
                op.name(),
                r.allocs,
                r.bytes,
                r.work
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!(
                "gx-bench: scale {} at {p:?} failed at {}: {}",
                op.name(),
                e.at,
                e.what
            );
            ExitCode::FAILURE
        }
    }
}

/// `--cmdr-table <n|check|turns|turn:T> <seed,seed,...> <list.ids.tsv>... [--standins]`.
fn cmdr_table(a: &[String]) -> ExitCode {
    let standins = a.iter().any(|x| x == "--standins");
    let a: Vec<String> = a.iter().filter(|x| *x != "--standins").cloned().collect();
    let a = a.as_slice();
    use gx_bench::cmdr_set::{Task, trace::Spans};
    let read = |p: &String| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let go = || -> Result<Option<String>, String> {
        let task = a.first().and_then(|t| match t.as_str() {
            "check" => Some(Task::Check),
            "turns" => Some(Task::Trace(Spans::Turns)),
            t => match t.strip_prefix("turn:") {
                Some(t) => Some(Task::Trace(Spans::Decisions(t.parse().ok()?))),
                None => t.parse().ok().map(Task::Units),
            },
        });
        let seeds: Option<Vec<u64>> = a
            .get(1)
            .and_then(|s| s.split(',').map(|x| x.parse().ok()).collect());
        let texts = a.iter().skip(2).map(read).collect::<Result<Vec<_>, _>>()?;
        let (Some(task), Some(seeds), 1..=4) = (task, seeds, texts.len()) else {
            return Err(
                "usage: --cmdr-table <n|check|turns|turn:T> <seed,...> <list.ids.tsv>... (one to four)"
                    .into(),
            );
        };
        let decks = core::array::from_fn(|k| texts[k % texts.len()].as_str());
        gx_bench::cmdr_set::table_with(&decks, &seeds, task, standins)
            .map_err(|e| format!("{} {}", e.at, e.what))
    };
    match go() {
        Ok(r) => report(Ok(r), "cmdr_table"),
        Err(e) => {
            eprintln!("gx-bench: cmdr_table: {e}");
            ExitCode::FAILURE
        }
    }
}
