//! `[run] peaks = true` (`examples/play/peaks.rs`): the pool peaks table of a
//! run. The lists are the committed `tests/m1/*.ids.tsv`, embedded.

gx_alloc::install!();

#[path = "../examples/play/mod.rs"]
mod play;

use std::path::Path;

use play::{Fail, Opts, RunFile, execute};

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

fn parse(extra: &str) -> Result<RunFile, String> {
    let base = option_env!("CARGO_TARGET_TMPDIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("TEST_TMPDIR").map(std::path::PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let out = base.join("play_peaks.jsonl").display().to_string();
    let text = format!(
        "[run]\nname = \"t\"\ndecks = [\"001\", \"002\", \"004\", \"005\"]\nlists = \"ids\"\n\
         orders = [\"0123\"]\nseeds = [1, 2]\nout = \"{out}\"\n{extra}\n[[seat]]\npolicy = \"commander\"\n"
    );
    RunFile::parse(Path::new("runs/t.toml"), &text, play::policies())
}

/// The run's result, or `None` (said) with no card-data release.
fn run(rf: &RunFile, workers: usize) -> Option<play::Done> {
    let o = Opts {
        workers,
        ..Opts::default()
    };
    match execute(rf, &o, &ids, play::policies()) {
        Err(Fail { code: 3, msg }) => {
            assert!(std::env::var_os("GX_ORACLE_REQUIRE").is_none(), "{msg}");
            eprintln!("skip: {msg}");
            None
        }
        r => Some(r.expect("the run")),
    }
}

#[test]
fn an_unknown_key_is_still_refused_and_peaks_is_a_bool() {
    assert!(parse("peaks = true").is_ok());
    assert!(parse("peaks = 3").is_err());
    let e = parse("peeks = true").expect_err("an unknown key");
    assert!(e.contains("peeks"), "{e}");
}

#[test]
fn the_table_names_every_pool_with_peak_within_size_and_slots_used() {
    let rf = parse("peaks = true").expect("run file");
    let Some(done) = run(&rf, 1) else { return };
    let mut names = Vec::new();
    for line in done.peaks.lines().skip(2) {
        let c: Vec<&str> = line.split('\t').collect();
        let (name, size, peak): (&str, usize, usize) =
            (c[0], c[1].parse().unwrap(), c[2].parse().unwrap());
        assert!(peak <= size, "{name}: peak {peak} over size {size}");
        names.push((name, peak));
    }
    for want in [
        "slots",
        "lki records",
        "lki spill entries",
        "trigger index entries",
        "replacement index entries",
        "chars spill (high mark)",
        "control depth",
        "control bytes",
    ] {
        assert!(names.iter().any(|n| n.0 == want), "no row `{want}`");
    }
    assert!(names.iter().any(|n| n.0 == "slots" && n.1 > 0));
}

#[test]
fn the_table_is_the_same_at_one_and_four_workers_and_the_key_changes_no_row() {
    let on = parse("peaks = true").expect("run file");
    let off = parse("").expect("run file");
    let (Some(a), Some(b), Some(c)) = (run(&on, 1), run(&on, 4), run(&off, 4)) else {
        return;
    };
    assert_eq!(a.peaks, b.peaks);
    assert!(c.peaks.is_empty());
    // The commit stamp reads git and is no part of a game.
    let json = |d: &play::Done| {
        let all = d.rows.iter().map(|r| r.to_json());
        all.map(|j| j.split_once(",\"order\"").map(|x| x.1.to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(json(&a), json(&c));
}
