//! BOTREG2: a run file seats a registered policy by name, one per seat
//! (`examples/play/policy_seat.rs`); `runs/policy-smoke.toml` is the suite.
//!
//! The deck lists are the committed `tests/m1/*.ids.tsv`, embedded so the
//! test reads no path at run time.

gx_alloc::install!();

#[path = "../examples/play/mod.rs"]
mod play;

use std::path::{Path, PathBuf};

use play::{Fail, Opts, RunFile, execute};

const POLICY_SMOKE: &str = include_str!("../../../runs/policy-smoke.toml");
const PAIRS_SMOKE: &str = include_str!("../../../runs/pairs-smoke.toml");
const IDS: [(&str, &str); 4] = [
    ("001", include_str!("m1/001.ids.tsv")),
    ("002", include_str!("m1/002.ids.tsv")),
    ("004", include_str!("m1/004.ids.tsv")),
    ("005", include_str!("m1/005.ids.tsv")),
];

fn ids(stem: &str) -> Result<String, String> {
    IDS.iter()
        .find(|(s, _)| *s == stem)
        .map(|(_, t)| (*t).to_owned())
        .ok_or_else(|| format!("no list {stem}"))
}

fn scratch(name: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("TEST_TMPDIR").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("play_policy_seats");
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir.join(name)
}

/// The suite with `out`, `seeds` and `orders` replaced and its first seat
/// renamed to `first`.
fn suite(out: &Path, seeds: &str, orders: &str, first: &str) -> String {
    POLICY_SMOKE
        .lines()
        .map(|l| match l.split('=').next().map(str::trim) {
            Some("out") => format!("out = \"{}\"", out.display()),
            Some("seeds") => format!("seeds = {seeds}"),
            Some("orders") => format!("orders = {orders}"),
            Some("policy") if l.contains("\"hbot\"") => format!("policy = \"{first}\""),
            _ => l.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse(text: &str) -> Result<RunFile, String> {
    RunFile::parse(Path::new("f.toml"), text, play::policies())
}

fn opts(workers: usize, resume: bool) -> Opts {
    Opts {
        workers,
        resume,
        ..Opts::default()
    }
}

/// Runs, or `None` (a printed SKIP) when the card data is absent.
fn run(rf: &RunFile, o: &Opts) -> Option<Result<play::Done, Fail>> {
    match execute(rf, o, &ids, play::policies()) {
        Err(Fail { code: 3, msg }) => {
            println!("play_policy_seats: SKIP: {msg}");
            None
        }
        r => Some(r),
    }
}

/// A run file with four `[[seat]]` entries naming `names`.
fn four(names: [&str; 4], game: &str) -> String {
    let seats: String = names
        .iter()
        .map(|n| format!("\n[[seat]]\npolicy = \"{n}\"\n"))
        .collect();
    format!(
        "[run]\nname = \"t\"\ndecks = [\"a\", \"b\", \"c\", \"d\"]\nseeds = [1, 2]\nout = \"o\"\n{game}{seats}"
    )
}

#[test]
fn four_registered_names_parse_and_an_unknown_one_is_refused_with_the_list() {
    let game = "\n[game]\nautopay = true\n";
    let rf = parse(&four(["hbot", "hbot", "heuristic", "random"], game)).expect("four bots");
    let labels: Vec<String> = rf
        .seats
        .iter()
        .map(play::runfile::SeatSpec::label)
        .collect();
    assert_eq!(labels, ["hbot", "hbot", "heuristic", "random"]);

    let text = four(["hbot", "hbot", "nosuchbot", "random"], game);
    let e = parse(&text).expect_err("an unknown name was accepted");
    let line = text.lines().position(|l| l.contains("nosuchbot")).unwrap() + 1;
    assert!(e.starts_with(&format!("f.toml:{line}:")), "{e}");
    assert!(e.contains("unknown policy `nosuchbot`"), "{e}");
    let names: Vec<&str> = gx_policy::names().to_vec();
    assert!(
        e.contains(&format!(
            "valid: commander, uniform, search, {}",
            names.join(", ")
        )),
        "{e}"
    );
}

#[test]
fn a_bot_that_needs_autopay_is_refused_without_it_at_its_own_line() {
    let text = four(["fixed", "hbot", "fixed", "fixed"], "");
    let e = parse(&text).expect_err("autopay was not required");
    let line = text.lines().position(|l| l.contains("\"hbot\"")).unwrap() + 1;
    assert!(e.starts_with(&format!("f.toml:{line}:")), "{e}");
    assert!(e.contains("autopay"), "{e}");
}

#[test]
fn the_registry_names_are_the_ones_a_run_file_may_seat() {
    let e = parse(&four(["x", "x", "x", "x"], "")).expect_err("accepted");
    for n in gx_policy::names() {
        assert!(e.contains(n), "{n} is not listed: {e}");
    }
}

#[test]
fn a_game_that_breaks_fails_the_run_with_its_seed_whatever_the_file_expects() {
    let text = suite(&scratch("broken.jsonl"), "[1, 1]", "[\"0123\"]", "hbot");
    let rf = parse(&text).expect("a valid run file");
    let o = Opts {
        fault_panic_at: Some(30),
        ..opts(1, false)
    };
    let Some(d) = run(&rf, &o) else { return };
    let d = d.expect("played");
    assert_eq!(d.code, 1, "{:?}", d.failures);
    let named = d.failures.iter().any(|f| f.starts_with("FAIL panic seed 1 "));
    assert!(named, "{:?}", d.failures);
}

#[test]
fn policy_smoke_plays_and_every_expectation_holds() {
    let text = suite(&scratch("smoke.jsonl"), "[1, 2]", "\"cyclic\"", "hbot");
    let rf = parse(&text).expect("a valid run file");
    let Some(d) = run(&rf, &opts(2, false)) else {
        return;
    };
    let d = d.expect("played");
    assert_eq!(d.failures, Vec::<String>::new(), "{}", d.summary);
    assert_eq!(d.rows.len(), 8);
    assert!(d.summary.contains("\"held\":true"), "{}", d.summary);
    // A registry bot answers for itself, so the runner counts its casts
    // (CR 601.2a, CR 903.8); the bench world counts only its own policy's.
    assert!(d.rows.iter().all(|r| r.casts > 0), "a row with no casts");
    assert!(d.rows.iter().any(|r| r.commander_casts > 0), "no commander cast");
    assert!(d.rows.iter().all(|r| r.commander_casts <= r.casts));
}

#[test]
fn a_search_seat_counts_its_casts_and_rows_agree_at_one_and_two_workers() {
    let text = include_str!("../../../runs/search-smoke.toml");
    let a = scratch("search-1.jsonl");
    let b = scratch("search-2.jsonl");
    let mut rows = Vec::new();
    for (path, workers) in [(&a, 1), (&b, 2)] {
        let _ = std::fs::remove_file(path);
        let t: String = text
            .lines()
            .map(|l| match l.split('=').next().map(str::trim) {
                Some("out") => format!("out = \"{}\"", path.display()),
                Some("same_at_workers") => "same_at_workers = [1]".to_owned(),
                _ => l.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let rf = parse(&t).expect("a valid run file");
        let Some(d) = run(&rf, &opts(workers, false)) else {
            return;
        };
        rows.push(d.expect("played").rows);
    }
    assert!(rows[0].iter().all(|r| r.casts > 0), "a row with no casts");
    assert!(rows[0].iter().any(|r| r.commander_casts > 0));
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
}

#[test]
fn a_rows_label_is_the_registry_name_and_resume_refuses_another_label() {
    let part = scratch("label.jsonl");
    let _ = std::fs::remove_file(&part);
    let hbot = parse(&suite(&part, "[1, 1]", "[\"0123\"]", "hbot")).expect("valid");
    let Some(d) = run(&hbot, &opts(1, false)) else {
        return;
    };
    let d = d.expect("played");
    assert_eq!(
        d.rows[0].seats,
        "hbot,heuristic,heuristic,heuristic;autopay"
    );

    // The same file with its first seat renamed: its rows are another label.
    let first = parse(&suite(&part, "[1, 2]", "[\"0123\"]", "first")).expect("valid");
    let Fail { code, msg } = run(&first, &opts(1, true))
        .expect("card data")
        .err()
        .expect("a row of another label was resumed");
    assert_eq!(code, 2, "{msg}");
    assert!(msg.contains("another commit or seats"), "{msg}");

    // The seat is answered by the policy it names: another name plays another game.
    let other = scratch("label-first.jsonl");
    let _ = std::fs::remove_file(&other);
    let first = parse(&suite(&other, "[1, 1]", "[\"0123\"]", "first")).expect("valid");
    let o = run(&first, &opts(1, false))
        .expect("card data")
        .expect("played");
    assert_eq!(
        o.rows[0].seats,
        "first,heuristic,heuristic,heuristic;autopay"
    );
    assert_ne!(
        o.rows[0].hash, d.rows[0].hash,
        "the named policy did not answer"
    );
}

/// `pairs-smoke` with `out`, its two policy specs and `extra` `[run]` lines.
fn pairs(out: &Path, a: &str, b: &str, extra: &str) -> String {
    PAIRS_SMOKE
        .lines()
        .map(|l| match l.split('=').next().map(str::trim) {
            Some("out") => format!("out = \"{}\"\n{extra}", out.display()),
            Some("a") => format!("a = \"{a}\""),
            Some("b") => format!("b = \"{b}\""),
            _ => l.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn seat_swap_replays_the_deal_with_the_policies_swapped() {
    // Both policies are the same: the swapped game is the same game exactly
    // when it keeps the deal (the decks at their seats and the seed). The
    // old swap moved the decks instead, so its second game was another deal.
    let out = scratch("swap-same.jsonl");
    let rf = parse(&pairs(&out, "random", "random", "")).expect("valid");
    let Some(d) = run(&rf, &opts(1, false)) else {
        return;
    };
    let d = d.expect("played");
    assert_eq!(d.failures, Vec::<String>::new(), "{}", d.summary);
    assert_eq!(d.rows.len(), 4, "two pairs, two games each");
    let (plain, swapped) = d.rows.split_at(2);
    for (p, s) in plain.iter().zip(swapped) {
        assert_eq!((p.order.as_str(), s.order.as_str()), ("0123", "0123s"));
        assert_eq!(p.seed, s.seed);
        assert_eq!(
            (p.hash, p.decisions, p.turns, &p.winners),
            (s.hash, s.decisions, s.turns, &s.winners),
            "the two games of seed {} are not one deal",
            p.seed
        );
    }
}

#[test]
fn seat_swap_labels_say_which_policy_sat_where_and_resume_checks_them() {
    let out = scratch("swap-labels.jsonl");
    let _ = std::fs::remove_file(&out);
    let text = pairs(&out, "random", "pimc:sims=2:depth=8:closedlist", "");
    let rf = parse(&text).expect("valid");
    let Some(d) = run(&rf, &opts(1, false)) else {
        return;
    };
    let d = d.expect("played");
    let pimc = "search[strategy=flat;sims=2;max_steps=8]";
    for r in &d.rows {
        let want = if r.order == "0123" {
            format!("uniform,{pimc},{pimc},{pimc}")
        } else {
            format!("{pimc},uniform,{pimc},{pimc}")
        };
        assert_eq!(r.seats, want, "{}", r.order);
    }
    // The shares follow the policy: the pimc seat's wins are counted at
    // seat 1 in the plain games and at seat 0 in the swapped ones.
    assert!(d.summary.contains("\"policy\":\"search\""), "{}", d.summary);
    // Every row is its own run's: a resume reads them all and plays nothing.
    let again = run(&rf, &opts(1, true))
        .expect("card data")
        .expect("resumed");
    assert_eq!(again.rows, d.rows);
}

#[test]
fn max_turns_ends_a_game_at_its_turn() {
    let out = scratch("max-turns.jsonl");
    let rf = parse(&pairs(&out, "random", "random", "max_turns = 5")).expect("valid");
    assert_eq!(rf.run.max_turns, 5);
    let Some(d) = run(&rf, &opts(1, false)) else {
        return;
    };
    let d = d.expect("played");
    for r in &d.rows {
        assert_eq!(r.outcome, "turncap", "{r:?}");
        assert_eq!(r.turns, 6, "the cap is passed at the turn after it");
    }
    // Without the key the cap is the old one: the same run goes past turn 6.
    let out = scratch("max-turns-default.jsonl");
    let rf = parse(&pairs(&out, "random", "random", "")).expect("valid");
    assert_eq!(rf.run.max_turns, 240);
    let d = run(&rf, &opts(1, false))
        .expect("card data")
        .expect("played");
    assert!(d.rows.iter().any(|r| r.turns > 6), "{:?}", d.rows[0]);
}

/// The live status (issue #4359) is a side file: with it on, every row and the
/// summary's verdicts are those of the run with it off, and the file names the
/// tool, the process and `done`, with a worker's seats and decisions.
#[test]
fn live_status_changes_no_row_and_ends_done() {
    let (off, on) = (scratch("live-off.jsonl"), scratch("live-on.jsonl"));
    let live = play::live::path_for(&on);
    for p in [&off, &on, &live] {
        let _ = std::fs::remove_file(p);
    }
    let go = |out: &Path, secs: u64| {
        let rf = parse(&suite(out, "[1, 2]", "[\"0123\"]", "hbot")).expect("valid");
        let o = Opts {
            live: secs,
            ..opts(2, false)
        };
        run(&rf, &o).map(|d| d.expect("played"))
    };
    let Some(a) = go(&off, 0) else { return };
    let b = go(&on, 1).expect("card data");
    let key = |r: &play::Row| (r.seed, r.hash, r.decisions, r.outcome.clone(), r.turns);
    assert_eq!(
        a.rows.iter().map(key).collect::<Vec<_>>(),
        b.rows.iter().map(key).collect::<Vec<_>>()
    );
    assert!(!play::live::path_for(&off).exists(), "a file with live off");
    let text = std::fs::read_to_string(&live).expect("the live file");
    assert!(text.contains("\"tool\":\"play\"") && text.contains("\"done\":true"), "{text}");
    assert!(text.contains(&format!("\"pid\":{}", std::process::id())), "{text}");
    assert!(text.contains("\"games_done\":2,\"games_total\":2"), "{text}");
    assert!(text.contains("\"workers\":[{") && !text.contains("\"longest_decision\":0}]}]"), "{text}");
}
