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
