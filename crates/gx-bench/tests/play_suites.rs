//! GP1: the batched play runner (`examples/play`) and its checked-in suites
//! (`runs/*.toml`). The runner's source is shared with the example.
//!
//! The suites' deck lists are the committed `tests/m1/*.ids.tsv`, embedded so
//! the test reads no path at run time.

gx_alloc::install!();

#[path = "../examples/play/mod.rs"]
mod play;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gx_bench::real_cmdr::playable;
use play::{Fail, Opts, RunFile, execute};

const SMOKE: &str = include_str!("../../../runs/smoke.toml");
const SUITES: [(&str, &str); 4] = [
    ("smoke.toml", SMOKE),
    (
        "continuous.toml",
        include_str!("../../../runs/continuous.toml"),
    ),
    ("m1-soak.toml", include_str!("../../../runs/m1-soak.toml")),
    (
        "m1-soak-names.toml",
        include_str!("../../../runs/m1-soak-names.toml"),
    ),
];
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
    let dir = base.join("play_suites");
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir.join(name)
}

/// `text` with its `out` pointed at a scratch file and `seeds`/`orders` replaced.
fn with(text: &str, out: &Path, seeds: &str, orders: &str) -> RunFile {
    let text: String = text
        .lines()
        .map(|l| match l.split('=').next().map(str::trim) {
            Some("out") => format!("out = \"{}\"", out.display()),
            Some("seeds") => format!("seeds = {seeds}"),
            Some("orders") => format!("orders = {orders}"),
            _ => l.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    RunFile::parse(Path::new("runs/test.toml"), &text, play::POLICIES).expect("a valid run file")
}

fn opts(workers: usize, resume: bool) -> Opts {
    Opts {
        workers,
        resume,
        ..Opts::default()
    }
}

/// Runs, or `None` (a printed SKIP) when the card data is absent.
fn run(rf: &RunFile, o: &Opts) -> Option<play::Done> {
    match execute(rf, o, &ids) {
        Ok(d) => Some(d),
        Err(Fail { code: 3, msg }) => {
            println!("play_suites: SKIP: {msg}");
            None
        }
        Err(f) => panic!("{f:?}"),
    }
}

#[test]
fn check_passes_on_every_suite() {
    for (name, text) in SUITES {
        RunFile::parse(Path::new(name), text, play::POLICIES)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    // Where the directory is readable, no suite is left out of the list above.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runs");
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut on_disk: Vec<String> = rd
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.ends_with(".toml"))
            .collect();
        on_disk.sort();
        let mut listed: Vec<String> = SUITES.iter().map(|(n, _)| (*n).to_owned()).collect();
        listed.sort();
        assert_eq!(on_disk, listed, "runs/*.toml and SUITES differ");
    }
}

#[test]
fn malformed_files_are_refused_with_file_and_line() {
    let ok = "[run]\nname = \"t\"\ndecks = [\"a\", \"b\", \"c\", \"d\"]\nseeds = [1, 2]\nout = \"o\"\n\n[[seat]]\npolicy = \"commander\"\n";
    let cases: [(&str, String, usize, &str); 5] = [
        (
            "inline table",
            ok.replace("name = \"t\"", "name = { a = 1 }"),
            2,
            "",
        ),
        ("unknown key", ok.replace("seeds", "sead"), 4, "sead"),
        (
            "duplicate key",
            ok.replace("out = \"o\"", "out = \"o\"\nout = \"p\""),
            6,
            "duplicate",
        ),
        (
            "three seats",
            format!("{ok}\n[[seat]]\npolicy = \"commander\"\n[[seat]]\npolicy = \"commander\"\n"),
            1,
            "3 [[seat]]",
        ),
        (
            "unknown policy",
            ok.replace("\"commander\"", "\"nope\""),
            8,
            "valid: commander",
        ),
    ];
    assert!(RunFile::parse(Path::new("f.toml"), ok, play::POLICIES).is_ok());
    for (what, text, line, needle) in cases {
        let e = RunFile::parse(Path::new("f.toml"), &text, play::POLICIES)
            .err()
            .unwrap_or_else(|| panic!("{what}: accepted"));
        assert!(e.starts_with(&format!("f.toml:{line}:")), "{what}: {e}");
        assert!(e.contains(needle), "{what}: {e}");
    }
}

#[test]
fn smoke_suite_plays_and_every_expectation_holds() {
    let rf = with(SMOKE, &scratch("smoke.jsonl"), "[1, 16]", "\"cyclic\"");
    let Some(d) = run(&rf, &opts(4, false)) else {
        return;
    };
    assert_eq!(d.failures, Vec::<String>::new());
    assert_eq!(d.code, 0);
    assert_eq!(d.rows.len(), 64);
    assert!(d.summary.contains("\"held\":true"), "{}", d.summary);
}

/// Seeds 1..40 of one order at four workers, played once for the tests that
/// compare against it (`None` when the card data is absent).
fn fresh40() -> Option<&'static Vec<u8>> {
    static FRESH: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    FRESH
        .get_or_init(|| {
            let out = scratch("fresh40.jsonl");
            run(&with(SMOKE, &out, "[1, 40]", "[\"0123\"]"), &opts(4, false))?;
            Some(std::fs::read(out).expect("fresh output"))
        })
        .as_ref()
}

#[test]
fn output_is_byte_identical_at_any_worker_count() {
    let Some(four) = fresh40() else { return };
    let one = scratch("det1.jsonl");
    run(&with(SMOKE, &one, "[1, 40]", "[\"0123\"]"), &opts(1, false)).expect("card data");
    let got = std::fs::read(&one).unwrap();
    assert_eq!(got.iter().filter(|&&c| c == b'\n').count(), 40);
    assert!(&got == four, "rows differ between 1 and 4 workers");
}

#[test]
fn rows_match_the_gx_bench_decks_play_path() {
    let rf = with(SMOKE, &scratch("oracle.jsonl"), "[1, 8]", "[\"0123\"]");
    let Some(d) = run(&rf, &opts(2, false)) else {
        return;
    };
    let prep = play::prepare(&rf.run, &ids).unwrap_or_else(|e| panic!("{e:?}"));
    let seeds: Vec<u64> = (1..=8).collect();
    let want = playable::play(&prep.pool, &prep.lists, &seeds, 240).expect("plays");
    assert_eq!(d.rows.len(), want.len());
    for (r, w) in d.rows.iter().zip(&want) {
        let winners: Vec<u8> = (0..4u8).filter(|k| w.winners & (1 << k) != 0).collect();
        let outcome = if w.over { "ended" } else { "turncap" };
        let got = (
            r.seed,
            &r.outcome[..],
            r.turns,
            r.decisions,
            &r.winners,
            r.casts,
            r.commander_casts,
        );
        let exp = (
            w.seed,
            outcome,
            w.turns,
            w.decisions,
            &winners,
            w.casts,
            w.commander_casts,
        );
        assert_eq!(got, exp, "seed {}", w.seed);
    }
}

#[test]
fn resume_equals_a_fresh_run() {
    let Some(fresh) = fresh40() else { return };
    let part = scratch("resume.jsonl");
    let _ = std::fs::remove_file(&part);
    run(
        &with(SMOKE, &part, "[1, 20]", "[\"0123\"]"),
        &opts(4, false),
    )
    .expect("card data");
    run(&with(SMOKE, &part, "[1, 40]", "[\"0123\"]"), &opts(4, true)).expect("card data");
    assert!(
        &std::fs::read(&part).unwrap() == fresh,
        "a resumed file differs from a fresh run"
    );
}

#[test]
fn resume_restores_canonical_order_across_orders() {
    let orders = "[\"0123\", \"1230\"]";
    let (part, fresh) = (scratch("resume2.jsonl"), scratch("fresh2.jsonl"));
    let _ = std::fs::remove_file(&part);
    if run(&with(SMOKE, &part, "[1, 6]", orders), &opts(4, false)).is_none() {
        return;
    }
    run(&with(SMOKE, &part, "[1, 12]", orders), &opts(4, true)).expect("card data");
    run(&with(SMOKE, &fresh, "[1, 12]", orders), &opts(2, false)).expect("card data");
    let (a, b) = (
        std::fs::read(&part).unwrap(),
        std::fs::read(&fresh).unwrap(),
    );
    assert_eq!(a.iter().filter(|&&c| c == b'\n').count(), 24);
    assert!(a == b, "a resumed file differs from a fresh run");
}

/// The smoke suite with every seat on `uniform`, a short cap and no loop
/// expectation (a uniform game need not end).
fn uniform_text() -> String {
    SMOKE
        .replace("policy = \"commander\"", "policy = \"uniform\"")
        .replace("cap = 20000", "cap = 3000")
        .replace("loops = 0\n", "")
}

#[test]
fn uniform_policy_plays_the_same_at_any_worker_count() {
    let rf = with(
        &uniform_text(),
        &scratch("uniform.jsonl"),
        "[1, 4]",
        "[\"0123\"]",
    );
    let Some(d) = run(&rf, &opts(4, false)) else {
        return;
    };
    assert_eq!(d.failures, Vec::<String>::new(), "{}", d.summary);
    assert_eq!(d.rows.len(), 4);
    assert!(
        d.rows
            .iter()
            .all(|r| r.seats == "uniform,uniform,uniform,uniform")
    );
}

#[test]
fn seats_of_two_policies_are_refused() {
    let ok = "[run]\nname = \"t\"\ndecks = [\"001\", \"002\", \"004\", \"005\"]\nlists = \"ids\"\nstandins = true\nseeds = [1, 1]\nout = \"o.jsonl\"\n\n[[seat]]\npolicy = \"uniform\"\n[[seat]]\npolicy = \"commander\"\n[[seat]]\npolicy = \"commander\"\n[[seat]]\npolicy = \"commander\"\n";
    let rf = with(ok, &scratch("mixed.jsonl"), "[1, 1]", "\"cyclic\"");
    match execute(&rf, &opts(1, false), &ids) {
        Err(Fail { code: 3, .. }) => {}
        Err(Fail { code, msg }) => {
            assert_eq!(code, 2, "{msg}");
            assert!(msg.contains("one policy"), "{msg}");
        }
        Ok(d) => panic!("mixed seats played: {}", d.summary),
    }
}
