//! Slow tests carry `_shard_<letter>` and run in their own Bazel targets (BUILD.bazel `shards`).
//!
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
const SEARCH_SMOKE: &str = include_str!("../../../runs/search-smoke.toml");
const PAIRS_SMOKE: &str = include_str!("../../../runs/pairs-smoke.toml");
const EVIDENCE: &str = include_str!("../../../runs/evidence-nostall.toml");
const STALL_1994: &str = include_str!("../../../runs/stall-1994.toml");
const CONTINUOUS: &str = include_str!("../../../runs/continuous.toml");
const SUITES: [(&str, &str); 10] = [
    ("smoke.toml", SMOKE),
    ("search-smoke.toml", SEARCH_SMOKE),
    ("pairs-smoke.toml", PAIRS_SMOKE),
    (
        "policy-smoke.toml",
        include_str!("../../../runs/policy-smoke.toml"),
    ),
    ("continuous.toml", CONTINUOUS),
    ("m1-soak.toml", include_str!("../../../runs/m1-soak.toml")),
    (
        "m1-soak-names.toml",
        include_str!("../../../runs/m1-soak-names.toml"),
    ),
    ("hbot-m1.toml", include_str!("../../../runs/hbot-m1.toml")),
    ("stall-1994.toml", STALL_1994),
    ("evidence-nostall.toml", EVIDENCE),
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
    RunFile::parse(Path::new("runs/test.toml"), &text, play::policies()).expect("a valid run file")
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
    match execute(rf, o, &ids, play::policies()) {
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
        RunFile::parse(Path::new(name), text, play::policies())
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
    assert!(RunFile::parse(Path::new("f.toml"), ok, play::policies()).is_ok());
    for (what, text, line, needle) in cases {
        let e = RunFile::parse(Path::new("f.toml"), &text, play::policies())
            .err()
            .unwrap_or_else(|| panic!("{what}: accepted"));
        assert!(e.starts_with(&format!("f.toml:{line}:")), "{what}: {e}");
        assert!(e.contains(needle), "{what}: {e}");
    }
}

#[test]
fn smoke_suite_plays_and_every_expectation_holds_shard_c() {
    let rf = with(SMOKE, &scratch("smoke.jsonl"), "[1, 16]", "\"cyclic\"");
    let Some(d) = run(&rf, &opts(4, false)) else {
        return;
    };
    assert_eq!(d.failures, Vec::<String>::new());
    assert_eq!(d.code, 0);
    assert_eq!(d.rows.len(), 64);
    assert!(d.summary.contains("\"stalled\":"), "{}", d.summary);
    assert!(d.summary.contains("\"held\":true"), "{}", d.summary);
    let picker = gx_bench::real_cmdr::stamp::PICKER_VERSION;
    let stamp = format!("\"standins\":{{\"picker\": {picker}, \"per_deck\": ["); // the stand-in stamp
    assert!(d.summary.contains(&stamp), "{}", d.summary);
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
fn output_is_byte_identical_at_any_worker_count_shard_d() {
    let Some(four) = fresh40() else { return };
    let one = scratch("det1.jsonl");
    run(&with(SMOKE, &one, "[1, 40]", "[\"0123\"]"), &opts(1, false)).expect("card data");
    let got = std::fs::read(&one).unwrap();
    assert_eq!(got.iter().filter(|&&c| c == b'\n').count(), 40);
    assert!(&got == four, "rows differ between 1 and 4 workers");
}

#[test]
fn rows_match_the_gx_bench_decks_play_path_shard_e() {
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
fn resume_equals_a_fresh_run_shard_e() {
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
fn resume_restores_canonical_order_across_orders_shard_a() {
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
fn uniform_policy_plays_the_same_at_any_worker_count_shard_c() {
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
    match execute(&rf, &opts(1, false), &ids, play::policies()) {
        Err(Fail { code: 3, .. }) => {}
        Err(Fail { code, msg }) => {
            assert_eq!(code, 2, "{msg}");
            assert!(msg.contains("one policy"), "{msg}");
        }
        Ok(d) => panic!("mixed seats played: {}", d.summary),
    }
}

fn search_file(table: &str) -> String {
    format!(
        "[run]\nname = \"t\"\ndecks = [\"a\", \"b\", \"c\", \"d\"]\nseeds = [1, 2]\nout = \"o\"\n\n[[seat]]\npolicy = \"search\"\n{table}"
    )
}

#[test]
fn search_settings_reach_the_search_config() {
    use gx_search::sim::Config;
    use play::search::{Search, Strategy, Walk};
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(""), play::policies()).unwrap();
    assert_eq!(rf.seats[0].search, Some(Search::default()));
    assert_eq!(rf.seats[0].label(), "search");
    let t = "\n[seat.search]\nstrategy = \"flat\"\nsims = 16\nworlds = 4\nmax_steps = 48\nlimit = 4\ncpuct = 2.5\npayment_plans = 1\nname_keys = false\nmax_n = true\n";
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    let want = Search {
        strategy: Strategy::Flat,
        walk: Walk::Hbot,
        eval: Default::default(),
        config: Config {
            sims: 16,
            worlds: 4,
            world_seeds: true,
            walk_cap: 48,
            candidates: 4,
            cpuct: 163_840,
            stop_early: true,
            diverge_siblings: true,
            ..Config::DEFAULT
        },
    };
    assert!(rf.seats.iter().all(|s| s.search == Some(want)));
    assert_eq!(
        rf.seats[0].label(),
        "search[strategy=flat;sims=16;worlds=4;max_steps=48;limit=4;cpuct_q16=163840]"
    );
    assert!(!rf.run.game.autopay);
}

#[test]
fn search_gap_stop_off_is_labelled() {
    use gx_search::sim::Config;
    use play::search::{Search, Strategy, Walk};
    let t = "\n[seat.search]\nstop_early = false\n";
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    let want = Search {
        strategy: Strategy::Tree,
        walk: Walk::Hbot,
        eval: Default::default(),
        config: Config {
            stop_early: false,
            ..Config::DEFAULT
        },
    };
    assert_eq!(rf.seats[0].search, Some(want));
    assert_eq!(rf.seats[0].label(), "search[stop_early=false]");
}

#[test]
fn search_diverge_siblings_off_is_labelled() {
    use gx_search::sim::Config;
    use play::search::{Search, Strategy, Walk};
    let t = "\n[seat.search]\ndiverge_siblings = false\n";
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    let want = Search {
        strategy: Strategy::Tree,
        walk: Walk::Hbot,
        eval: Default::default(),
        config: Config {
            diverge_siblings: false,
            ..Config::DEFAULT
        },
    };
    assert_eq!(rf.seats[0].search, Some(want));
    assert_eq!(rf.seats[0].label(), "search[diverge_siblings=false]");
}

#[test]
fn search_leaf_settle_is_labelled() {
    use gx_search::sim::{Config, Settle};
    use play::search::{Search, Strategy, Walk};
    let t = "\n[seat.search]\nleaf_settle = \"none\"\n";
    // SRCH-FLIP2: a seat that leaves the key out settles, and its label is bare.
    let d = RunFile::parse(
        Path::new("f.toml"),
        &search_file("\n[seat.search]\n"),
        play::policies(),
    )
    .unwrap();
    assert_eq!(d.seats[0].search.unwrap().config.leaf_settle, Settle::Stack);
    assert_eq!(d.seats[0].label(), "search");
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    let want = Search {
        strategy: Strategy::Tree,
        walk: Walk::Hbot,
        eval: Default::default(),
        config: Config {
            leaf_settle: Settle::None,
            ..Config::DEFAULT
        },
    };
    assert_eq!(rf.seats[0].search, Some(want));
    assert_eq!(rf.seats[0].label(), "search[leaf_settle=none]");
    let bad = search_file("\n[seat.search]\nleaf_settle = \"later\"\n");
    assert!(RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err());
}

#[test]
fn search_prior_widening_is_labelled() {
    use gx_search::sim::Config;
    use play::search::{Search, Strategy, Walk};
    let t = "\n[seat.search]\nprior_top_k = 2\nwiden_visits = 16\n";
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    let want = Search {
        strategy: Strategy::Tree,
        walk: Walk::Hbot,
        eval: Default::default(),
        config: Config {
            prior_top_k: 2,
            widen_visits: 16,
            ..Config::DEFAULT
        },
    };
    assert_eq!(rf.seats[0].search, Some(want));
    assert_eq!(rf.seats[0].label(), "search[prior_top_k=2;widen_visits=16]");
    let t = "\n[seat.search]\npayment_plans = 3\n";
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    assert_eq!(rf.seats[0].search.unwrap().config.payment_plans, 3);
    assert_eq!(rf.seats[0].label(), "search[payment_plans=3]");
    let t = "\n[seat.search]\nopponent_nodes = false\nopponent_limit = 2\n";
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    let c = rf.seats[0].search.unwrap().config;
    assert_eq!((c.opponent_nodes, c.opponent_limit), (false, 2));
    assert_eq!(
        rf.seats[0].label(),
        "search[opponent_limit=2;opponent_nodes=false]"
    );
    let t = "\n[seat.search]\nskip_pass = true\n";
    let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
    assert!(rf.seats[0].search.unwrap().config.skip_pass);
    assert_eq!(rf.seats[0].label(), "search[skip_pass=true]");
    let bad = search_file("\n[seat.search]\nskip_pass = 3\n");
    assert!(RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err());
    let bad = search_file("\n[seat.search]\nopponent_limit = 0\n");
    assert!(RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err());
    let bad = search_file("\n[seat.search]\nopponent_limit = 7\n");
    assert!(RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err());
    let bad = search_file("\n[seat.search]\npayment_plans = 4\n");
    assert!(RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err());
    let bad = search_file("\n[seat.search]\nprior_top_k = 7\n");
    assert!(RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err());
    let bad = search_file("\n[seat.search]\nwiden_visits = 0\n");
    assert!(RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err());
}

/// LEAF-1: `leaf_weights` is a built key: five integers reach `Config::leaf`
/// as a weight row beside `leaf_mana`'s weight (3 unless written, C38a), the
/// default row is unlabelled, and a wrong shape or range is refused.
#[test]
fn search_leaf_weights_reach_the_leaf() {
    use gx_search::sim::leaf::Weights;
    let cfg = |t: &str| {
        let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
        (rf.seats[0].search.unwrap().config, rf.seats[0].label())
    };
    let (c, l) = cfg("\n[seat.search]\nleaf_weights = [1, 0, 3, 1, -2]\n");
    let want = Weights {
        hand: 0,
        ..Weights::PLAYED
    };
    assert_eq!(c.leaf.weights(), want);
    assert_eq!(l, "search[leaf_weights=1.0.3.1.-2]");
    let (c, l) = cfg("\n[seat.search]\nleaf_weights = [1, 2, 3, 1, -2]\n");
    assert_eq!(c.leaf.weights(), Weights::PLAYED);
    assert_eq!(l, "search", "the default row is not a label");
    let (c, l) = cfg("\n[seat.search]\nleaf_weights = [1, 2, 1, 1, -2]\n");
    let (plain, mana) = (Weights::PLAIN, Weights::PLAYED.mana);
    assert_eq!(c.leaf.weights(), Weights { mana, ..plain });
    assert_eq!(l, "search[leaf_weights=1.2.1.1.-2]");
    let (c, l) = cfg("\n[seat.search]\nleaf_weights = [1, 2, 1, 1, -2]\nleaf_mana = 0\n");
    assert_eq!(c.leaf.weights(), Weights::PLAIN);
    assert_eq!(l, "search[leaf_weights=1.2.1.1.-2.0.0]");
    // A sixth entry weighs a spell on the stack (LEAF-3).
    let (c, l) = cfg("\n[seat.search]\nleaf_weights = [1, 2, 3, 1, -2, 2]\n");
    let counted = Weights::COUNTED;
    assert_eq!(c.leaf.weights(), Weights { mana, ..counted });
    assert_eq!(l, "search[leaf_weights=1.2.3.1.-2.2]");
    let (c, l) = cfg("\n[seat.search]\nleaf_weights = [1, 2, 3, 1, -2, 0]\n");
    assert_eq!((c.leaf.weights(), l.as_str()), (Weights::PLAYED, "search"));
    for bad in [
        "leaf_weights = [1, 2, 3, 1]",
        "leaf_weights = [1, 2, 3, 1, -2, 0, 0]",
        "leaf_weights = [1, 2, 3, 1, -2, 100]",
        "leaf_weights = [1, 2, 100, 1, -2]",
        "leaf_weights = 3",
    ] {
        let text = search_file(&format!("\n[seat.search]\n{bad}\n"));
        assert!(
            RunFile::parse(Path::new("f.toml"), &text, play::policies()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn search_edge_state_and_tt_are_real_keys() {
    use gx_search::sim::Config;
    let cfg = |t: &str| {
        let rf = RunFile::parse(Path::new("f.toml"), &search_file(t), play::policies()).unwrap();
        (rf.seats[0].search.unwrap().config, rf.seats[0].label())
    };
    let (c, l) = cfg("\n[seat.search]\nedge_state = false\n");
    assert!(!c.edge_state);
    assert_eq!(l, "search[edge_state=false]");
    let (c, l) = cfg("\n[seat.search]\nedge_state = true\n");
    assert!(c.edge_state);
    assert_eq!(l, "search");
    let (c, l) = cfg("\n[seat.search]\ntt = true\n");
    assert!(c.tt);
    assert_eq!(l, "search[tt=true]");
    let (c, _) = cfg("\n[seat.search]\ntt = false\n");
    assert_eq!(c.tt, Config::DEFAULT.tt);
}

#[test]
fn reserved_keys_accept_exactly_the_default() {
    // `name_keys` is reserved at `false`; `max_n` and `node_cache` are built keys
    // now, so any value of theirs is read.
    let ok = search_file(
        "\n[seat.search]\nmax_n = false\nnode_cache = 1\nopponent_nodes = true\nname_keys = false\n",
    );
    assert!(RunFile::parse(Path::new("f.toml"), &ok, play::policies()).is_ok());
    for t in ["name_keys = true", "discount = 0.5", "dedupe_rollouts = true"] {
        let bad = search_file(&format!("\n[seat.search]\n{t}\n"));
        assert!(
            RunFile::parse(Path::new("f.toml"), &bad, play::policies()).is_err(),
            "{t}"
        );
    }
}

#[test]
fn search_and_game_tables_refuse_bad_keys_with_file_and_line() {
    let cases: [(&str, String, usize, &str); 8] = [
        (
            "reserved key off its default",
            search_file("\n[seat.search]\nsims = 8\ntt_entries = 8\n"),
            12,
            "`tt_entries` = 8 is not built yet",
        ),
        (
            "reserved bool",
            search_file("\n[seat.search]\ndedupe_rollouts = true\n"),
            11,
            "`dedupe_rollouts` = true is not built yet",
        ),
        (
            "reserved float off its default",
            search_file("\n[seat.search]\ndiscount = 0.5\n"),
            11,
            "`discount` = 0.5 is not built yet",
        ),
        (
            "unknown search key",
            search_file("\n[seat.search]\nsimz = 8\n"),
            11,
            "simz",
        ),
        (
            "limit out of range",
            search_file("\n[seat.search]\nlimit = 9\n"),
            11,
            "`limit` is 1..=6",
        ),
        (
            "search table on another policy",
            search_file("\n[seat.search]\nsims = 8\n").replace("\"search\"", "\"commander\""),
            8,
            "[seat.search] is for",
        ),
        (
            "unknown game key",
            search_file("\n[game]\nautopai = true\n"),
            11,
            "autopai",
        ),
        (
            "two seats in continuous mode",
            "[run]\nname = \"t\"\nmode = \"continuous\"\nout = \"o\"\n\n[game]\nseats = 2\n".into(),
            7,
            "continuous mode plays four seats",
        ),
    ];
    for (what, text, line, needle) in cases {
        let e = RunFile::parse(Path::new("f.toml"), &text, play::policies())
            .err()
            .unwrap_or_else(|| panic!("{what}: accepted"));
        assert!(e.starts_with(&format!("f.toml:{line}:")), "{what}: {e}");
        assert!(e.contains(needle), "{what}: {e}");
    }
}

#[test]
fn game_autopay_reaches_the_engine_shard_b() {
    let text = SMOKE.replace("[[seat]]", "[game]\nautopay = true\n\n[[seat]]");
    let rf = with(&text, &scratch("autopay.jsonl"), "[1, 4]", "[\"0123\"]");
    assert!(rf.run.game.autopay);
    let Some(on) = run(&rf, &opts(2, false)) else {
        return;
    };
    let off = run(
        &with(SMOKE, &scratch("autopay-off.jsonl"), "[1, 4]", "[\"0123\"]"),
        &opts(2, false),
    )
    .expect("card data");
    assert!(on.rows.iter().all(|r| r.seats.ends_with(";autopay")));
    assert!(
        on.rows
            .iter()
            .all(|r| r.outcome != "panic" && r.outcome != "error")
    );
    assert!(
        on.rows
            .iter()
            .zip(&off.rows)
            .any(|(a, b)| a.decisions != b.decisions),
        "automatic payment changed no game"
    );
}

#[test]
fn search_smoke_plays_a_search_seat_shard_b() {
    let out = scratch("search-smoke.jsonl");
    let rf = with(SEARCH_SMOKE, &out, "[1, 1]", "[\"0123\"]");
    let Some(d) = run(&rf, &opts(2, false)) else {
        return;
    };
    assert_eq!(d.failures, Vec::<String>::new(), "{}", d.summary);
    let r = &d.rows[0];
    assert_eq!(
        r.seats,
        "search[sims=8;max_steps=32;limit=4],commander,commander,commander"
    );
    let base = with(SMOKE, &scratch("search-base.jsonl"), "[1, 1]", "[\"0123\"]");
    let base = run(&base, &opts(1, false)).expect("card data");
    assert_ne!(
        r.hash, base.rows[0].hash,
        "the search seat played the Commander policy's game"
    );
}

#[test]
fn game_seats_two_plays_a_two_seat_limited_game_shard_c() {
    let text = SMOKE.replace("[[seat]]", "[game]\nseats = 2\n\n[[seat]]");
    let rf = with(
        &text,
        &scratch("seats2.jsonl"),
        "[1, 4]",
        "[\"0123\", \"1032\"]",
    );
    assert_eq!(rf.run.game.seats, 2);
    let Some(done) = run(&rf, &opts(2, false)) else {
        return;
    };
    assert_eq!(done.rows.len(), 8);
    for r in &done.rows {
        assert!(r.outcome != "panic" && r.outcome != "error", "{r:?}");
        assert!(
            r.winners.iter().all(|&w| w < 2),
            "a seat past two won: {r:?}"
        );
    }
    let four = run(
        &with(
            SMOKE,
            &scratch("seats4.jsonl"),
            "[1, 4]",
            "[\"0123\", \"1032\"]",
        ),
        &opts(2, false),
    )
    .expect("card data");
    assert!(
        done.rows
            .iter()
            .zip(&four.rows)
            .any(|(a, b)| a.hash != b.hash),
        "two seats played the four-seat games"
    );
    let bad = SMOKE.replace("[[seat]]", "[game]\nseats = 3\n\n[[seat]]");
    let e = RunFile::parse(Path::new("f.toml"), &bad, play::policies())
        .expect_err("seats = 3 accepted");
    assert!(e.contains("`[game] seats` is 2 or 4"), "{e}");
}

#[test]
fn record_off_plays_the_same_rows_shard_d() {
    let rf = with(SMOKE, &scratch("rec-on.jsonl"), "[1, 4]", "[\"0123\"]");
    assert!(rf.run.record);
    let Some(on) = run(&rf, &opts(2, false)) else {
        return;
    };
    let text = SMOKE.replace("[[seat]]", "[game]\n\n[[seat]]").replacen(
        "cap = ",
        "record = false\ncap = ",
        1,
    );
    let off_rf = with(&text, &scratch("rec-off.jsonl"), "[1, 4]", "[\"0123\"]");
    assert!(!off_rf.run.record);
    let off = run(&off_rf, &opts(2, false)).expect("card data");
    assert_eq!(on.rows, off.rows, "recording changed a game");
}

#[test]
fn pairs_smoke_plays_both_orders_of_each_pair_shard_a() {
    let out = scratch("pairs-smoke.jsonl");
    let rf = with(PAIRS_SMOKE, &out, "", "");
    assert_eq!(rf.run.seeds, (0, 1));
    let Some(d) = run(&rf, &opts(2, false)) else {
        return;
    };
    assert_eq!(d.failures, Vec::<String>::new(), "{}", d.summary);
    // Two pairs, each the same deal played twice, the policies swapped.
    assert_eq!(d.rows.len(), 4);
    let mut orders: Vec<&str> = d.rows.iter().map(|r| r.order.as_str()).collect();
    orders.dedup();
    assert_eq!(orders, ["0123", "0123s"]);
    let (pimc, rand) = ("search[strategy=flat;sims=8;max_steps=32]", "uniform");
    for r in &d.rows {
        let want = if r.order == "0123" {
            format!("{pimc},{rand},{rand},{rand}")
        } else {
            format!("{rand},{pimc},{rand},{rand}")
        };
        assert_eq!(r.seats, want);
    }
}
