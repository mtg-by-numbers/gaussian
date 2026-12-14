//! GP2: the continuous soak and its evidence bundles (`examples/play/soak.rs`).
//! Each test plays a handful of games of the committed deck lists with a fault
//! injected or a tiny cap, so every bad game here is made on purpose.

gx_alloc::install!();

#[path = "../examples/play/mod.rs"]
mod play;

use std::path::{Path, PathBuf};

use play::{Fail, Opts, Row, RunFile, execute, soak};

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

/// A fresh scratch directory for one test.
fn scratch(name: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("TEST_TMPDIR").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("play_evidence").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

/// A continuous run file with one table of `orders`.
fn run_file(batch: u64, cap: u64, orders: &str, extra: &str) -> RunFile {
    let text = format!(
        "[run]\nname = \"t\"\nmode = \"continuous\"\nbatch = {batch}\ncursor = \"state/c.cursor\"\n\
         out = \"out/c.jsonl\"\nevidence = \"evidence\"\nrebase_seeds = 0\nreplay_every = 100000\n\
         cap = {cap}\n{extra}\n[[table]]\nname = \"t1\"\ndecks = [\"001\", \"002\", \"004\", \"005\"]\n\
         standins = true\norders = {orders}\n"
    );
    RunFile::parse(Path::new("runs/test.toml"), &text, play::policies()).expect("a valid run file")
}

fn opts(dir: &Path) -> Opts {
    Opts {
        workers: 2,
        soak_dir: Some(dir.to_path_buf()),
        ..Opts::default()
    }
}

/// Runs the soak, or `None` (a printed SKIP) when the card data is absent.
fn run(rf: &RunFile, o: &Opts) -> Option<play::SoakDone> {
    match soak(rf, o, &ids) {
        Ok(d) => Some(d),
        Err(Fail { code: 3, msg }) => {
            println!("play_evidence: SKIP: {msg}");
            None
        }
        Err(f) => panic!("{f:?}"),
    }
}

fn rows_of(dir: &Path) -> Vec<Row> {
    std::fs::read_to_string(dir.join("out/c.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|l| Row::parse(l).expect("every line is a whole row"))
        .collect()
}

/// The bundle directories under `evidence/`.
fn bundles(dir: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let Ok(sigs) = std::fs::read_dir(dir.join("evidence")) else {
        return v;
    };
    for s in sigs.flatten().filter(|s| s.path().is_dir()) {
        for b in std::fs::read_dir(s.path()).expect("sig dir").flatten() {
            v.push(b.path());
        }
    }
    v.sort();
    v
}

fn index_lines(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("evidence/index.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Plays the repro file of `bundle` and returns its row.
fn replay(bundle: &Path, fault: Option<u64>) -> Row {
    let rf = RunFile::read(&bundle.join("repro.toml"), play::policies()).expect("repro parses");
    let mut o = Opts {
        workers: 1,
        ..Opts::default()
    };
    o.fault_panic_at = fault;
    let done = match execute(&rf, &o, &ids, play::policies()) {
        Ok(d) => d,
        Err(f) => panic!("{f:?}"),
    };
    done.rows.into_iter().next().expect("one game")
}

#[test]
fn a_forced_panic_leaves_a_bundle_that_replays_to_the_same_site_shard_a() {
    let dir = scratch("panic");
    let rf = run_file(1, 20_000, "[\"0123\"]", "stop_after_cycles = 1");
    let mut o = opts(&dir);
    o.fault_panic_at = Some(30);
    let Some(done) = run(&rf, &o) else { return };
    assert_eq!((done.games, done.bad), (1, 1));
    let b = bundles(&dir);
    assert_eq!(b.len(), 1, "one bundle");
    for f in [
        "repro.toml",
        "meta.json",
        "events.log",
        "decisions.tsv",
        "panic.txt",
    ] {
        assert!(b[0].join(f).is_file(), "{f} is in the bundle");
    }
    assert!(!b[0].join("cycle.txt").exists(), "cycle.txt is for loops");
    let panic = std::fs::read_to_string(b[0].join("panic.txt")).unwrap();
    assert!(panic.contains("forced panic at decision 30"), "{panic}");
    assert!(
        panic.contains("game.rs:"),
        "the panic site is recorded: {panic}"
    );
    let row = replay(&b[0], Some(30));
    assert_eq!(row.outcome, "panic");
    assert_eq!(row.message.as_deref(), panic.lines().next());
    assert!(
        std::fs::read_to_string(b[0].join("repro.toml"))
            .unwrap()
            .contains("panics = 1")
    );
}

#[test]
fn a_decision_capped_game_leaves_its_whole_trace_and_replays_to_the_same_hashes_shard_b() {
    let dir = scratch("loop");
    let rf = run_file(1, 200, "[\"0123\"]", "stop_after_cycles = 1");
    let Some(done) = run(&rf, &opts(&dir)) else {
        return;
    };
    assert_eq!((done.games, done.bad), (1, 1));
    let played = rows_of(&dir);
    assert_eq!(played[0].outcome, "deccap");
    let b = bundles(&dir);
    assert_eq!(b.len(), 1);
    assert!(b[0].join("cycle.txt").is_file());
    let tsv = std::fs::read_to_string(b[0].join("decisions.tsv")).unwrap();
    assert_eq!(
        tsv.lines().count(),
        1 + 200,
        "the whole game, a header and 200 decisions"
    );
    let row = replay(&b[0], None);
    assert_eq!((row.outcome.as_str(), row.hash), ("deccap", played[0].hash));
    assert!(
        std::fs::read_to_string(b[0].join("repro.toml"))
            .unwrap()
            .contains("loops = 1")
    );
}

#[test]
fn eight_identical_panics_keep_five_bundles_and_count_all_eight_shard_b() {
    let dir = scratch("dedupe");
    let rf = run_file(4, 20_000, "[\"0123\", \"1230\"]", "stop_after_cycles = 1");
    let mut o = opts(&dir);
    o.fault_panic_at = Some(30);
    let Some(done) = run(&rf, &o) else { return };
    assert_eq!((done.games, done.bad), (8, 8));
    assert_eq!(bundles(&dir).len(), 5);
    let index = index_lines(&dir);
    assert_eq!(index.len(), 8);
    assert_eq!(
        index
            .iter()
            .filter(|l| l.contains("\"path\":\"counted\""))
            .count(),
        3
    );
}

#[test]
fn the_cursor_advances_and_resumes_across_two_runs_shard_c() {
    let dir = scratch("cursor");
    let rf = run_file(2, 20_000, "[\"0123\"]", "stop_after_cycles = 1");
    let Some(_) = run(&rf, &opts(&dir)) else {
        return;
    };
    let seeds = |d: &Path| rows_of(d).iter().map(|r| r.seed).collect::<Vec<_>>();
    assert_eq!(seeds(&dir), [1, 2]);
    assert!(
        std::fs::read_to_string(dir.join("state/c.cursor"))
            .unwrap()
            .contains("next=3")
    );
    run(&rf, &opts(&dir));
    assert_eq!(seeds(&dir), [1, 2, 3, 4]);
    assert!(
        std::fs::read_to_string(dir.join("state/c.cursor"))
            .unwrap()
            .contains("next=5")
    );
}

#[test]
fn a_stop_request_leaves_whole_rows_and_a_cursor_that_resumes_the_block_shard_d() {
    let dir = scratch("stop");
    let rf = run_file(6, 20_000, "[\"0123\"]", "stop_after_cycles = 1");
    let mut o = opts(&dir);
    o.workers = 1;
    o.stop_after_games = Some(2);
    let Some(done) = run(&rf, &o) else { return };
    let part = rows_of(&dir);
    assert!(
        part.len() < 6 && part.len() >= 2,
        "stopped inside the block: {}",
        part.len()
    );
    assert!(done.summary.contains("\"stopped\":true"));
    let cursor = std::fs::read_to_string(dir.join("state/c.cursor")).unwrap();
    let len = std::fs::metadata(dir.join("out/c.jsonl")).unwrap().len();
    assert!(cursor.contains(&format!("rows_len={len}")), "{cursor}");
    assert!(
        cursor.contains(&format!("block_done={}", part.len())),
        "{cursor}"
    );
    // A kill mid-write leaves a torn row past the cursor: a start cuts it off.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join("out/c.jsonl"))
        .unwrap();
    std::io::Write::write_all(&mut f, b"{\"commit\":\"torn").unwrap();
    drop(f);
    run(&rf, &opts(&dir));
    let all: Vec<u64> = rows_of(&dir).iter().map(|r| r.seed).collect();
    assert_eq!(all, [1, 2, 3, 4, 5, 6], "no row twice, none lost");
}

#[test]
fn continuous_mode_refuses_to_start_without_a_soak_dir_shard_a() {
    let rf = run_file(1, 100, "[\"0123\"]", "stop_after_cycles = 1");
    let o = Opts {
        workers: 1,
        ..Opts::default()
    };
    match soak(&rf, &o, &ids) {
        Err(Fail { code: 2, msg }) => assert!(msg.contains("GX_SOAK_DIR"), "{msg}"),
        Ok(_) => panic!("started without a directory"),
        Err(f) => panic!("{f:?}"),
    }
}

#[test]
fn replaying_every_ended_game_finds_no_difference_shard_e() {
    let dir = scratch("replay");
    let text = include_str!("../../../runs/continuous.toml");
    let mut rf = RunFile::parse(Path::new("runs/continuous.toml"), text, play::policies())
        .expect("the committed soak file parses");
    assert_eq!(rf.soak.as_ref().map(|s| s.tables.len()), Some(3));
    let cfg = rf.soak.as_mut().unwrap();
    (
        cfg.batch,
        cfg.replay_every,
        cfg.rebase_seeds,
        cfg.stop_after_cycles,
    ) = (3, 1, 0, Some(1));
    cfg.tables.truncate(1);
    let Some(done) = run(&rf, &opts(&dir)) else {
        return;
    };
    assert_eq!(
        (done.games, done.bad),
        (12, 0),
        "four cyclic orders of three seeds"
    );
    assert_eq!(done.code, 0, "{:?}", done.failures);
    assert!(bundles(&dir).is_empty());
}

/// The one bundle of a forced panic at decision 30.
fn panic_bundle(name: &str) -> Option<PathBuf> {
    let dir = scratch(name);
    let rf = run_file(1, 20_000, "[\"0123\"]", "stop_after_cycles = 1");
    let mut o = opts(&dir);
    o.fault_panic_at = Some(30);
    run(&rf, &o)?;
    let mut b = bundles(&dir);
    assert_eq!(b.len(), 1, "one bundle");
    b.pop()
}

#[test]
fn a_bundle_holds_the_store_as_a_state_blob_that_decodes_shard_e() {
    use gx_blob::StoreCodec;
    use gx_state::store::n4::Store;
    let Some(b) = panic_bundle("blob") else {
        return;
    };
    let blob = std::fs::read(b.join("state.blob")).expect("state.blob is in the bundle");
    assert!(!blob.is_empty(), "the blob has bytes");
    let mut s = Box::new(Store::EMPTY);
    s.decode(&blob).expect("the blob decodes");
    let mut again = vec![0u8; <Store as StoreCodec>::BYTES];
    let n = s.encode(&mut again).expect("the decoded store encodes");
    assert_eq!(
        &again[..n],
        &blob[..],
        "decode then encode gives the same bytes"
    );
}

#[test]
fn decisions_carry_the_chosen_code_beside_the_option_count_shard_d() {
    let Some(b) = panic_bundle("chosen") else {
        return;
    };
    let tsv = std::fs::read_to_string(b.join("decisions.tsv")).unwrap();
    let mut lines = tsv.lines();
    let head: Vec<&str> = lines.next().unwrap().split('\t').collect();
    let at = head
        .iter()
        .position(|h| *h == "chosen")
        .expect("a chosen column");
    assert_eq!(head.get(at + 1), Some(&"hash_after"), "{head:?}");
    let answered: Vec<&str> = lines
        .map(|l| l.split('\t').nth(at).expect("every row has the column"))
        .collect();
    assert_eq!(answered.len(), 31, "decisions 0 to 30 are listed");
    // The decision that panicked was never answered.
    assert_eq!(answered[30], "-");
    for c in &answered[..30] {
        let code: u32 = c.parse().unwrap_or_else(|_| panic!("a code, not {c:?}"));
        assert_ne!(code, u32::MAX, "an answered decision names its code");
    }
    assert!(
        answered[..30].iter().any(|c| *c != "0"),
        "the codes are not all zero"
    );
}

#[test]
fn the_logged_rows_refold_to_the_recorded_chain_hash_shard_c() {
    let Some(b) = panic_bundle("refold") else {
        return;
    };
    let log = std::fs::read(b.join("events.log")).unwrap();
    let word = |i: usize| u64::from_le_bytes(log[8 * i..8 * i + 8].try_into().unwrap());
    let (chain, first, n) = (word(0), word(1), word(2) as usize);
    assert_eq!(first, 0, "a short game keeps every row");
    assert!(n > 0 && log.len() == 24 + 16 * n);
    let mut h = gx_log::log::SEED;
    for r in log[24..].as_chunks::<16>().0 {
        h = gx_log::log::step(h, r);
    }
    assert_eq!(h, chain, "the independent refold matches the header");
    let note = std::fs::read_to_string(b.join("replay.txt")).expect("replay.txt is in the bundle");
    assert!(
        note.starts_with("match"),
        "the soak's own check says match: {note}"
    );
    assert!(note.contains(&format!("{chain:016x}")), "{note}");
}

#[test]
fn a_bundles_record_re_applies_to_the_recorded_end_hash_shard_a() {
    let Some(b) = panic_bundle("reapply") else {
        return;
    };
    let note = std::fs::read_to_string(b.join("replay.txt")).expect("replay.txt");
    let log = std::fs::read(b.join("events.log")).unwrap();
    let chain = u64::from_le_bytes(log[..8].try_into().unwrap());
    let n = u64::from_le_bytes(log[16..24].try_into().unwrap());
    let line = note
        .lines()
        .find(|l| l.starts_with("reapplied"))
        .unwrap_or_else(|| panic!("replay.txt re-applies the record: {note}"));
    assert_eq!(
        line,
        format!("reapplied {n} events to the start store: hash {chain:016x}, end store matches")
    );
}

#[test]
fn a_corrupted_record_does_not_re_apply_shard_a() {
    use gx_log::replay::Record;
    use gx_state::event::{Event, EventKind};
    use gx_state::store::n4::Store;
    let end = Box::new(Store::EMPTY);
    let mut rec = Box::new(Record::new(Store::EMPTY));
    let ok = play::reapply(&rec, &end).expect("an empty record re-applies");
    assert!(ok.starts_with("reapplied 0 events"), "{ok}");
    // A draw from an empty library names no object: a row replay refuses.
    rec.record(&Event::new(EventKind::Draw, 0));
    let err = play::reapply(&rec, &end).expect_err("a bad row does not re-apply");
    assert!(err.contains("BadRow"), "{err}");
}

/// A continuous table seats a registered policy, and `[game] autopay` reaches
/// the run (#3218): the policy needs autopay, so the file without it is
/// refused, and with it the soak plays.
#[test]
fn a_continuous_table_seats_hbot_under_autopay_shard_a() {
    let table = concat!(
        "[[table]]\nname = \"t1\"\ndecks = [\"001\", \"002\", \"004\", \"005\"]\n",
        "standins = true\norders = [\"0123\"]\nseats = [\"hbot\"]\n"
    );
    let head = concat!(
        "[run]\nname = \"t\"\nmode = \"continuous\"\nbatch = 1\ncursor = \"c.cursor\"\n",
        "out = \"c.jsonl\"\nrebase_seeds = 0\nreplay_every = 100000\n",
        "stop_after_cycles = 1\n"
    );
    let parse = |t: &str| RunFile::parse(Path::new("runs/h.toml"), t, play::policies());
    let e = parse(&format!("{head}\n{table}")).expect_err("accepted");
    assert!(e.contains("[game] autopay = true"), "{e}");
    let rf = parse(&format!("{head}\n[game]\nautopay = true\n\n{table}")).expect("valid");
    assert!(rf.run.game.autopay);
    let dir = scratch("hbot_autopay");
    let Some(done) = run(&rf, &opts(&dir)) else {
        return;
    };
    assert_eq!(done.games, 1);
    assert_eq!(done.bad, 0);
}

/// An error's signature names its variant and no payload; a halt keeps its kind (#5173).
#[test]
fn an_error_signature_is_the_variant_alone_shard_b() {
    for (message, want) in [
        ("Illegal { code: 9, slot: 3 }", "Illegal"),
        ("Stuck(17)", "Stuck"),
        ("Error { at: \"apply\", what: \"OutOfRange\" }", "apply:OutOfRange"),
        (
            "Error { at: \"apply\", what: \"Stall(CapacityExceeded { what: Pending, need: 1 })\" }",
            "apply:Stall",
        ),
        ("halt: Capacity(Stack)", "halt:Capacity"),
        ("seat: Link", "seat"),
        ("none", "none"),
    ] {
        assert_eq!(play::error_variant(message), want, "{message}");
    }
}

/// The soak writes a ledger beside its rows: each dealt card with its game count, each used
/// action with its own, and a land is played where a card is dealt (#5173).
#[test]
fn the_soak_writes_a_ledger_of_dealt_cards_and_used_actions_shard_c() {
    let dir = scratch("ledger");
    let rf = run_file(6, 20_000, "[\"0123\"]", "stop_after_cycles = 1\n");
    let Some(done) = run(&rf, &opts(&dir)) else {
        return;
    };
    let text = std::fs::read_to_string(dir.join("ledger/ledger.tsv")).expect("a ledger");
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    assert!(rows.iter().all(|f| f.len() == 4 && matches!(f[0], "D" | "E" | "U" | "O")), "{text}");
    // The most games any line of this kind (and key, for `U`) counts.
    let games = |kind: &str, key: &str| -> u64 {
        let wants = |f: &&Vec<&str>| f[0] == kind && (kind == "D" || f[2] == key);
        rows.iter()
            .filter(wants)
            .map(|f| f[3].parse::<u64>().expect("a count"))
            .max()
            .unwrap_or(0)
    };
    let clean = done.games - done.bad;
    assert!(games("D", "") <= clean && games("D", "") > 0, "{text}");
    assert!(games("U", "land") > 0 && games("U", "cast") > 0, "{text}");
    assert!(games("U", "land") <= clean, "a card is used at most once per game");
    // What a priority decision lists is counted: every card cast was offered, a card in play
    // stands (`s`), and a card's triggered and static counts are written once per block.
    assert!(games("O", "cast") >= games("U", "cast") && games("O", "land") >= games("U", "land"), "{text}");
    assert!(games("U", "s") > 0, "{text}");
    assert!(rows.iter().any(|f| f[0] == "E" && f[2] != "0"), "a card with a triggered ability: {text}");
}
