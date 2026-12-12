//! `pair --record` (`gx_run::pair::record`) on real four-seat games: the
//! record replays to every turn hash on four seeds, recording changes no
//! game, a changed choice is named by its first differing turn, and a record
//! of another commit is refused by name. The card data must be present.

gx_alloc::install!();

use gx_log::game::{Refused, read};
use gx_policy::Policies;
use gx_run::pair::game::{self, Tables};
use gx_run::pair::{arm, record};

const CAP: u64 = 3000;
const COMMIT: &str = "test-commit";

/// `hbot` at seat `seed % 4`, `heuristic` at the others.
fn arms<'p>(t: &'p Tables, seed: u64) -> [Box<dyn arm::Arm + 'p>; 4] {
    let p = Policies::builtin();
    arm::table(
        &p,
        "hbot",
        "heuristic",
        (seed % 4) as usize,
        &t.book,
        &t.facts,
    )
    .expect("arms")
}

fn path(name: &str) -> std::path::PathBuf {
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    dir.join(format!("gx-run-{name}-{}.gxgame", std::process::id()))
}

#[test]
fn a_record_replays_to_every_turn_hash() {
    let t = game::fixed().expect("the pinned card release is present");
    let arms4 = ["hbot", "heuristic", "heuristic", "heuristic"].map(String::from);
    let p = path("replay");
    let w = record::Writer::create(&p, &record::header(&t, COMMIT, arms4, CAP)).expect("file");
    let mut w = record::Sinks::game(w);
    let mut plain = Vec::new();
    for seed in 1..=4 {
        let rot = (seed % 4) as usize;
        let taped = record::play(&t, seed, rot, &mut arms(&t, seed), CAP, &mut w);
        let none = &mut record::Sinks::default();
        let bare = record::play(&t, seed, rot, &mut arms(&t, seed), CAP, none);
        assert_eq!(taped, bare, "seed {seed}: recording changed the game");
        plain.push(bare);
    }
    w.finish().expect("written");
    let bytes = std::fs::read(&p).expect("read back");
    let _ = std::fs::remove_file(&p);
    let r = read(&bytes).expect("a gxgame/1 file");
    assert_eq!((r.games.len(), r.torn), (4, 0));
    record::check(&r.header, &t, COMMIT).expect("same commit, cards and decks");
    let mut mistake_arms = gx_run::mistakes::Arms::new();
    for (g, played) in r.games.iter().zip(&plain) {
        let played = played.as_ref().expect("no stall");
        assert_eq!(g.choices.len() as u64, played.decisions);
        assert!(
            g.marks.len() > 2,
            "seed {}: {} turns",
            g.seed,
            g.marks.len()
        );
        record::replay(&t, &r.header, g).expect("replays");
        let mc = gx_run::mistakes::count(&t, &r.header, g).expect("mistakes count");
        gx_run::mistakes::record_game(&mut mistake_arms, &r.header, g, &mc);
    }
    let mt = gx_run::mistakes::table(&mistake_arms);
    assert!(mt.contains("hbot") && mt.contains("heuristic"), "{mt}");

    // A changed choice: the first differing turn named is at or after it.
    let g = &r.games[0];
    let from = g.marks[1].at as usize;
    let (j, why) = (from..g.choices.len())
        .find_map(|j| {
            let mut bent = g.clone();
            bent.choices[j] ^= 1;
            record::replay(&t, &r.header, &bent).err().map(|e| (j, e))
        })
        .expect("some changed choice changes the game");
    let after = g
        .marks
        .iter()
        .find(|m| m.at > j as u64)
        .map_or(u32::MAX, |m| m.turn);
    let turn: u32 = why
        .split("turn ")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(u32::MAX);
    assert!(why.contains("differs"), "{why}");
    assert!(
        turn >= after || why.contains("the end differs"),
        "{why}: change at decision {j}"
    );

    // Another commit is refused by name.
    assert!(matches!(
        record::check(&r.header, &t, "other"),
        Err(Refused::Commit { .. })
    ));
}

/// The live status (`pair::live`, issue #4359) changes no game: a game played
/// with a run's counters installed equals the bare game, and a whole `pair`
/// run writes the same result document with `--live 0` and `--live 1`, apart
/// from its own command line, and leaves a `done` live file only when on.
#[test]
fn live_status_changes_no_result() {
    let t = game::fixed().expect("tables");
    let run = gx_run::pair::live::Run::new(gx_run::pair::live::Meta {
        arms: vec!["hbot".into(), "heuristic".into()],
        lists: "fixed".into(),
        seeds: (3, 3),
        commit: COMMIT.into(),
        command: Vec::new(),
        total: 1,
    });
    let bare = game::play(&t, 3, &mut arms(&t, 3), CAP);
    let live = {
        let _slot = run.install();
        game::play(&t, 3, &mut arms(&t, 3), CAP)
    };
    assert_eq!(live, bare, "the counters changed the game");
    let text = run.render(false);
    assert!(text.contains("\"games_done\":1"), "{text}");

    let args = |out: &str, live: &str| -> Vec<String> {
        ["--candidate", "hbot", "--field", "heuristic", "--seeds", "1..1", "--commit", COMMIT, "--live", live, "--out", out]
            .map(str::to_owned)
            .to_vec()
    };
    let doc = |out: &str, live: &str| {
        gx_run::pair::run(&args(out, live), &Policies::builtin()).expect("the run succeeds");
        std::fs::read_to_string(out)
            .expect("the result")
            .lines()
            .filter(|l| !l.contains("\"command\""))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (off, on) = ("target/live-tests/off.json", "target/live-tests/on.json");
    let _ = std::fs::remove_file(format!("{off}.live.json"));
    let (a, b) = (doc(off, "0"), doc(on, "1"));
    assert_eq!(a, b, "the live status changed the result document");
    assert!(!std::path::Path::new(&format!("{off}.live.json")).exists());
    let file = std::fs::read_to_string(format!("{on}.live.json")).expect("the live file");
    assert!(file.contains("\"done\":true"), "{file}");
}
