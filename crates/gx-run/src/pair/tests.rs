//! Game-level tests of the pair harness's two card-facts seams (SRCH-WALK1b).
//!
//! Each plays short fixed-seed games over the fixed decks and compares the
//! seats' answers, decision by decision, between two runs that differ only in
//! the seam under test:
//!
//! - the seat's `Pos::ask` must hand the run's card facts to the policy, so an
//!   `hbot` seat that is given them answers differently, somewhere, from the
//!   same seat with the facts withheld;
//! - the `-hbot` tree must walk with `hbot` and its facts, so it answers
//!   differently from the heuristic-walk tree once the bases are pinned equal.

use std::cell::RefCell;
use std::rc::Rc;

use gx_core::control::Decision;
use gx_policy::Ctx as PolCtx;

use crate::pair::arm::{self, Arm, Bot, Pos};
use crate::pair::game::{self, Tables};
use crate::pair::stall;
use gx_policy::Policies;

/// The decision cap of every game here.
const CAP: u64 = 400;
/// The tree's sims of every game here; small, so a game stays short.
const SIMS: u32 = 4;
/// The sims of the peek probe: with the default base prior (D31) the answer
/// follows the base more, so the probe needs a search deep enough to part.
const PEEK_SIMS: u32 = 24;
/// The facts test's game seed.
const SEED: u64 = 1;
/// The seeds the walk test tries in order.
const SEEDS: core::ops::RangeInclusive<u64> = 1..=8;

/// One answered decision: the seat and its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    seat: u8,
    answer: u16,
}

/// Every answer of a game, in the order the game asked them.
type Log = Rc<RefCell<Vec<Step>>>;

/// An arm that records its inner arm's answers; with `facts` false it hides
/// the card facts from the inner arm.
struct Watch<'p> {
    inner: Box<dyn Arm + 'p>,
    seat: u8,
    facts: bool,
    log: Log,
    /// The two bases a walk could be compared on, asked at every decision.
    probes: Option<(Bot, Bot)>,
}

impl Arm for Watch<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed, seat);
        if let Some((a, b)) = &mut self.probes {
            a.reset(seed, seat);
            b.reset(seed, seat);
        }
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        if !self.facts {
            pos.facts = None;
        }
        let pinned = match &mut self.probes {
            Some((hb, he)) => {
                let (a, b) = (
                    hb.answer(pos, dec, codes, cx),
                    he.answer(pos, dec, codes, cx),
                );
                (a != b).then_some(a)
            }
            None => None,
        };
        let answer = self.inner.answer(pos, dec, codes, cx);
        let answer = pinned.unwrap_or(answer);
        let seat = self.seat;
        self.log.borrow_mut().push(Step { seat, answer });
        answer
    }
}

/// Plays `seed` with every seat the arm `name`, up to `CAP` decisions, and
/// returns the game's answers in order.
fn play(t: &Tables, seed: u64, name: &str, facts: bool, probe: bool) -> Vec<Step> {
    let log = Log::default();
    let policies = Policies::builtin();
    let mut arms: Vec<Box<dyn Arm + '_>> = Vec::new();
    for seat in 0..4u8 {
        arms.push(Box::new(Watch {
            inner: arm::arm(&policies, name, &t.book, &t.facts).expect("the arm builds"),
            seat,
            facts,
            log: Rc::clone(&log),
            probes: probe.then(|| {
                (
                    Bot::of(&policies, "hbot").expect("hbot is registered"),
                    Bot::of(&policies, "heuristic").expect("heuristic is registered"),
                )
            }),
        }));
    }
    let mut arms: [Box<dyn Arm + '_>; 4] = arms.try_into().ok().expect("four arms");
    game::play(t, seed, &mut arms, CAP).expect("the game plays");
    log.borrow().clone()
}

fn tables() -> Tables {
    game::fixed().expect("the pinned card release is present")
}

/// M1: `Pos::ask` attaches the run's card facts. With `hbot` at every seat, a
/// game that reaches `Pos::ask` as is must differ from the same game with the
/// facts withheld.
#[test]
fn pos_ask_hands_hbot_its_card_facts() {
    let t = tables();
    let with = play(&t, SEED, "hbot", true, false);
    let without = play(&t, SEED, "hbot", false, false);
    assert_ne!(
        with, without,
        "hbot answered the same with and without facts"
    );
}

/// M2: the `-hbot` tree walks with `hbot` and its facts. Each seat's probe
/// pins the answer to `hbot`'s wherever the plain `hbot` and `heuristic` split,
/// in both runs, so the two trees' bases agree on every answer. What is left
/// to part them is the walk: some seed in the range must show it.
#[test]
fn hbot_tree_walks_with_hbot() {
    let t = tables();
    for seed in SEEDS {
        let plain = play(
            &t,
            seed,
            &format!("search-tree-{SIMS}-heuristic"),
            true,
            true,
        );
        let hbot = play(&t, seed, &format!("search-tree-{SIMS}-hbot"), true, true);
        if plain != hbot {
            return;
        }
    }
    panic!("the -hbot tree answered as the heuristic-walk tree at seeds {SEEDS:?}");
}

/// The clairvoyant arms (`clair_arm`): `-masked` is the search arm through the
/// clairvoyant path and plays its game answer for answer; `-peek` is wired to
/// the searcher, so some seed in the range shows it answering otherwise.
#[test]
fn a_masked_clair_arm_plays_the_search_arms_game() {
    let t = tables();
    let search = play(&t, SEED, &format!("search-tree-{SIMS}"), true, false);
    let masked = play(&t, SEED, &format!("clair-tree-{SIMS}-masked"), true, false);
    assert_eq!(
        search, masked,
        "the masked clairvoyant arm left the search arm"
    );
    for seed in SEEDS {
        let masked = play(
            &t,
            seed,
            &format!("clair-tree-{PEEK_SIMS}-masked"),
            true,
            false,
        );
        let peek = play(
            &t,
            seed,
            &format!("clair-tree-{PEEK_SIMS}-peek"),
            true,
            false,
        );
        if masked != peek {
            return;
        }
    }
    panic!("the peek arm answered as the masked arm at seeds {SEEDS:?}");
}

/// A clairvoyant arm takes the keys of the `search-tree` arm it is made from:
/// `-masked` with a block plays the plain arm with that block, answer for answer.
#[test]
fn a_masked_clair_arm_with_eval_keys_plays_the_search_arms_game() {
    let t = tables();
    let block = "[leaf=mix;signals=life,hand,permanents;weights=1.2.3]";
    let search = play(&t, SEED, &format!("search-tree-{SIMS}{block}"), true, false);
    let masked = play(
        &t,
        SEED,
        &format!("clair-tree-{SIMS}{block}-masked"),
        true,
        false,
    );
    assert_eq!(search, masked, "the keys did not reach the clairvoyant arm");
}

/// `pair` over `args` with `--commit test`, the result at `out`; its text.
fn run_to(args: &[&str], out: &str) -> String {
    let mut argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    argv.extend(["--commit", "test", "--out", out].map(str::to_owned));
    crate::pair::run(&argv, &Policies::builtin()).expect("the run succeeds");
    std::fs::read_to_string(out).expect("the result file")
}

/// C06: over a seed's four rotations every listed arm takes every seat once,
/// and rotation 0 seats the arms in listed order.
#[test]
fn every_listed_arm_sits_at_every_seat() {
    use crate::pair::seats::{listed_at, seat_of};
    for i in 0..4 {
        let mut seats: Vec<usize> = (0..4).map(|r| seat_of(i, r, 4)).collect();
        seats.sort_unstable();
        assert_eq!(seats, [0, 1, 2, 3], "arm {i}");
        assert_eq!(seat_of(i, 0, 4), i);
        for r in 0..4 {
            assert_eq!(listed_at(seat_of(i, r, 4), r, 4), i, "arm {i} rotation {r}");
        }
    }
}

/// C06: `--seats` takes exactly four names and no two-arm flag, and its
/// default result path names the four arms.
#[test]
fn seats_takes_four_names_and_no_two_arm_flag() {
    let parse = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::pair::parse(&argv)
    };
    let base = ["--seeds", "1..2", "--commit", "x"];
    let ok = parse(&[&base[..], &["--seats", "a,b,c,d"]].concat()).expect("four names parse");
    assert_eq!(
        ok.out_path().expect("a default path"),
        std::path::PathBuf::from("target/pair/seats-a-b-c-d-1-2.json")
    );
    let bracketed = parse(
        &[
            &base[..],
            &[
                "--seats",
                "search-tree-20[signals=life,hand,permanents;weights=1.2.3],hbot,hbot,hbot",
            ],
        ]
        .concat(),
    )
    .expect("commas inside [...] do not split --seats");
    assert_eq!(
        bracketed.seats.as_ref().expect("seats")[0],
        "search-tree-20[signals=life,hand,permanents;weights=1.2.3]"
    );
    for bad in [
        &["--seats", "a,b,c"][..],
        &["--seats", "a,b,,d"],
        &["--seats", "a,b,c,d,e"],
        &["--seats", "a[x,b,c,d"],
        &["--seats", "a],b,c,d"],
        &["--seats", "a,b,c,d", "--candidate", "a"],
        &["--seats", "a,b,c,d", "--self-check", "a"],
    ] {
        assert!(parse(&[&base[..], bad].concat()).is_err(), "{bad:?}");
    }
}

/// C06: one arm at every seat with `--seats-self-check` scores every arm
/// exactly the null with no width (the run's own check fails otherwise), in a
/// document of its kind.
#[test]
fn one_arm_at_every_seat_scores_exactly_the_null() {
    let text = run_to(
        &[
            "--seats",
            "hbot,hbot,hbot,hbot",
            "--seats-self-check",
            "--seeds",
            "1..2",
        ],
        "target/pair-tests/seats-self.json",
    );
    assert!(text.contains("\"kind\": \"seats\""), "{text}");
    assert_eq!(
        text.matches("\"win_share\": {\"mean\": 0.25, \"lo\": 0.25, \"hi\": 0.25,")
            .count(),
        4,
        "{text}"
    );
    assert_eq!(
        text.matches("\"place\": {\"mean\": 2.5, \"lo\": 2.5, \"hi\": 2.5,")
            .count(),
        4,
        "{text}"
    );
    assert!(text.contains("\"games\": 8,"), "{text}");
}

/// C06: a four-arm run is a function of its arguments: the same seeds give
/// the same bytes, and each seed's four win shares sum to 1.
#[test]
fn a_four_arm_run_repeats_byte_for_byte() {
    let args = [
        "--seats",
        "hbot,heuristic,search-tree-4,hbot",
        "--seeds",
        "1..1",
        "--cap",
        "4000",
    ];
    let out = "target/pair-tests/seats-repeat.json";
    let one = run_to(&args, out);
    let two = run_to(&args, out);
    assert_eq!(one, two);
    assert!(one.contains("\"stalled\": 0,"), "{one}");
    let blocks: f64 = one
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"blocks\": {\"win_share\": ["))
        .map(|rest| {
            rest.split(']')
                .next()
                .unwrap_or("")
                .parse::<f64>()
                .expect("one block")
        })
        .sum();
    assert!((blocks - 1.0).abs() < 1e-12, "{one}");
}

/// R1b: a `[rule]` table and the flags that say the same give the same
/// document, but for the command and the `rule` field naming the table.
#[test]
fn a_rule_table_writes_its_flags_document() {
    let run = "--candidate heuristic --field random --seeds 1..3 --cap 4000";
    let flags = "--seq 0.05 --seq-alpha 0.04 --seq-beta 0.03 --seq-start 2 --seq-cap 3";
    let table = "[rule]\ndelta = 0.05\nalpha = 0.04\nbeta = 0.03\nstart = 2\ncap = 3\n";
    let p = crate::pair::seq::rule::tests::file("pair.toml", table);
    let rule = format!("{run} --rule {}", p.display());
    let by_flags: Vec<&str> = format!("{run} {flags}").leak().split(' ').collect();
    let by_table: Vec<&str> = rule.split(' ').collect();
    let one = run_to(&by_flags, "target/pair-tests/rule-flags.json");
    let two = run_to(&by_table, "target/pair-tests/rule-table.json");
    let body = |doc: &str| -> Vec<String> {
        let keep = |l: &&str| !l.starts_with("  \"command\"") && !l.starts_with("  \"rule\"");
        doc.lines().filter(keep).map(str::to_owned).collect()
    };
    assert_eq!(body(&one), body(&two));
    assert!(!one.contains("\"rule\""), "{one}");
    assert!(one.contains("\"alpha\": 0.04"), "{one}");
    let rule = format!(
        "  \"rule\": {{\"path\": \"{}\", \"read\": null",
        p.display()
    );
    assert!(two.contains(&rule), "{two}");
}

/// R1b: `X@twin` is `X` deciding on salted seeds, for A/A runs: `X` against
/// `X@twin` gives blocks that are not all 0.25, `X` against `X` still does.
/// Under drop-seed the document lists the dropped seeds (none here). Games 5
/// and 6, not 1 and 2: since #6238 hashed game numbers, all 8 games of 1 and 2
/// reach the 4000-decision cap, and a capped game is 0.25 to every seat.
#[test]
fn a_twin_is_its_arm_on_other_seeds() {
    let run = |field: &str, out: &str| {
        let args = "--candidate random --seeds 5..6 --cap 4000 --stall-policy drop-seed --field";
        run_to(&args.split(' ').chain([field]).collect::<Vec<_>>(), out)
    };
    let blocks = |doc: &str| {
        let line = doc
            .lines()
            .find_map(|l| l.trim().strip_prefix("\"blocks\": {\"win_share\": ["));
        line.and_then(|l| l.split(']').next())
            .unwrap_or("")
            .to_owned()
    };
    let same = run("random", "target/pair-tests/twin-same.json");
    assert_eq!(blocks(&same), "0.25, 0.25", "{same}");
    assert!(same.contains("\n  \"dropped_seeds\": [],\n"), "{same}");
    let twin = run("random@twin", "target/pair-tests/twin.json");
    assert_ne!(blocks(&twin), "0.25, 0.25", "{twin}");
    assert!(twin.contains("\"field\": \"random@twin\""), "{twin}");
}

#[test]
fn train_all_seats_flag_and_zero_record_digest_without_game_record() {
    let parse = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::pair::parse(&argv)
    };
    let base = [
        "--candidate",
        "search-tree-4",
        "--field",
        "search-tree-4",
        "--seeds",
        "1..1",
        "--commit",
        "x",
    ];
    // `--train-all-seats` without `--train-record` is refused.
    assert!(parse(&[&base[..], &["--train-all-seats"]].concat()).is_err());
    // Default is false; with `--train-all-seats` it is true.
    let a = parse(&[&base[..], &["--train-record", "target/pair-tests"]].concat()).unwrap();
    assert!(!a.train_all_seats);
    let b = parse(
        &[
            &base[..],
            &["--train-record", "target/pair-tests", "--train-all-seats"],
        ]
        .concat(),
    )
    .unwrap();
    assert!(b.train_all_seats);
    // Without `--record`, the gxtrain/1 header records `record == 0`, and
    // `--train-all-seats` records samples from multiple seats.
    let out = "target/pair-tests/train-all-seats.json";
    let train_file = std::path::Path::new("target/pair-tests/train-all-seats.gxtrain.zst");
    let _ = std::fs::remove_file(train_file);
    run_to(
        &[
            "--self-check",
            "search-tree-4",
            "--seeds",
            "1..1",
            "--cap",
            "200",
            "--train-record",
            "target/pair-tests",
            "--train-all-seats",
        ],
        out,
    );
    let bytes = std::fs::read(train_file).expect("gxtrain written");
    let r = gx_log::train::read(&bytes).expect("gxtrain parses");
    assert_eq!(r.header.record, 0, "no --record means record == 0");
    let seats: std::collections::BTreeSet<u8> = r
        .games
        .iter()
        .flat_map(|g| g.samples.iter().map(|s| s.seat))
        .collect();
    assert!(
        seats.len() > 1,
        "expected samples from multiple seats, got {seats:?}"
    );
    let _ = std::fs::remove_file(train_file);
}

#[test]
fn train_pol_min_sims_gates_fast_moves_only() {
    let parse = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::pair::parse(&argv)
    };
    let base = [
        "--candidate",
        "search-tree-4",
        "--field",
        "search-tree-4",
        "--seeds",
        "1..1",
        "--commit",
        "x",
    ];
    // `--train-pol-min-sims` without `--train-record` is refused.
    assert!(parse(&[&base[..], &["--train-pol-min-sims", "8"]].concat()).is_err());
    // Non-integer value is refused.
    assert!(
        parse(
            &[
                &base[..],
                &[
                    "--train-record",
                    "target/pair-tests",
                    "--train-pol-min-sims",
                    "abc",
                ],
            ]
            .concat()
        )
        .is_err()
    );
    // Default is 0; explicit value is parsed.
    let a = parse(&[&base[..], &["--train-record", "target/pair-tests"]].concat()).unwrap();
    assert_eq!(a.train_pol_min_sims, 0);
    let b = parse(
        &[
            &base[..],
            &[
                "--train-record",
                "target/pair-tests",
                "--train-pol-min-sims",
                "200",
            ],
        ]
        .concat(),
    )
    .unwrap();
    assert_eq!(b.train_pol_min_sims, 200);

    // End-to-end: with sims_pool=2/12 and --train-pol-min-sims 10, fast moves
    // (2 sims) write value-only samples (cands empty, value non-zero) while
    // full-depth moves (12 sims) write full policy targets (cands non-empty).
    let out = "target/pair-tests/train-pol-gated.json";
    let train_file = std::path::Path::new("target/pair-tests/train-pol-gated.gxtrain.zst");
    let _ = std::fs::remove_file(train_file);
    run_to(
        &[
            "--self-check",
            "search-tree-12[sims_pool=2/12;temp=0.5]",
            "--seeds",
            "1..1",
            "--cap",
            "200",
            "--train-record",
            "target/pair-tests",
            "--train-all-seats",
            "--train-pol-min-sims",
            "10",
        ],
        out,
    );
    let bytes = std::fs::read(train_file).expect("gxtrain written");
    let r = gx_log::train::read(&bytes).expect("gxtrain parses");
    let mut gated = 0usize;
    let mut full = 0usize;
    for g in &r.games {
        for s in &g.samples {
            if s.cands.is_empty() {
                gated += 1;
                // Value target is still preserved on gated fast moves.
                assert!(
                    s.value.iter().any(|&v| v > 0),
                    "gated sample should still carry root value"
                );
            } else {
                full += 1;
                let visits: u32 = s.cands.iter().map(|c| c.visits).sum();
                assert!(
                    visits >= 10,
                    "ungated sample should have >= 10 visits, got {visits}"
                );
            }
        }
    }
    assert!(gated > 0, "expected some policy-gated fast moves");
    assert!(full > 0, "expected some full-depth policy moves");
    let _ = std::fs::remove_file(train_file);
}

#[test]
fn rotations_flag_validation_and_game_count() {
    let parse = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::pair::parse(&argv)
    };
    let base = [
        "--candidate",
        "hbot",
        "--field",
        "hbot",
        "--seeds",
        "1..2",
        "--commit",
        "x",
    ];
    // Default is 4 rotations.
    assert_eq!(parse(&base).expect("default parses").rotations, 4);
    assert_eq!(
        parse(&[&base[..], &["--rotations", "1"]].concat())
            .expect("rotations=1 parses")
            .rotations,
        1
    );
    // Out-of-range and non-integer values are rejected.
    for bad in ["0", "5", "abc"] {
        assert!(
            parse(&[&base[..], &["--rotations", bad]].concat()).is_err(),
            "--rotations {bad} should fail"
        );
    }
    // `--rotations 1` cannot be combined with `--self-check`.
    assert!(
        parse(&[
            "--self-check",
            "hbot",
            "--seeds",
            "1..2",
            "--commit",
            "x",
            "--rotations",
            "1",
        ])
        .is_err()
    );
    // Running `pair` with `--rotations 1` produces 1 game per seed (2 seeds -> 2 games).
    let two_arm = run_to(
        &[
            "--candidate",
            "hbot",
            "--field",
            "heuristic",
            "--seeds",
            "1..2",
            "--cap",
            "400",
            "--rotations",
            "1",
        ],
        "target/pair-tests/rotations-1-two-arm.json",
    );
    assert!(two_arm.contains("\"games\": 2,"), "{two_arm}");

    // `--seats` with identical arms and `--rotations 1` skips self-check and plays 1 game/seed.
    let seats_rot1 = run_to(
        &[
            "--seats",
            "hbot,hbot,hbot,hbot",
            "--seeds",
            "1..2",
            "--cap",
            "400",
            "--rotations",
            "1",
        ],
        "target/pair-tests/rotations-1-seats.json",
    );
    assert!(seats_rot1.contains("\"games\": 2,"), "{seats_rot1}");

    // Default (`--rotations 4`) produces 4 games per seed (2 seeds -> 8 games).
    let default_rot = run_to(
        &[
            "--candidate",
            "hbot",
            "--field",
            "heuristic",
            "--seeds",
            "1..2",
            "--cap",
            "400",
        ],
        "target/pair-tests/rotations-4-default.json",
    );
    assert!(default_rot.contains("\"games\": 8,"), "{default_rot}");
}

/// `--decks A,B,C,D` picks four stems of a `--lists` directory that holds
/// more than four; the refusals come before the card release is read.
#[test]
fn decks_pick_four_stems_of_a_larger_directory() {
    let parse = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::pair::parse(&argv)
    };
    let base = ["--candidate", "a", "--field", "b", "--seeds", "1..1"];
    let base = [&base[..], &["--commit", "x"]].concat();
    let ok = parse(&[&base[..], &["--lists", "d", "--decks", "001,002,004,005"]].concat())
        .expect("four stems parse");
    assert_eq!(
        ok.decks.as_deref().expect("decks").join(","),
        "001,002,004,005"
    );
    for bad in [
        &["--decks", "001,002,004,005"][..],
        &["--lists", "d", "--decks", "001,002,004"],
        &["--lists", "d", "--decks", "001,,004,005"],
        &["--lists", "d", "--decks", "001,002,004,005,006"],
    ] {
        assert!(parse(&[&base[..], bad].concat()).is_err(), "{bad:?}");
    }
    let dir = std::path::Path::new("target/pair-tests/decks-five");
    std::fs::create_dir_all(dir).expect("a test directory");
    for stem in ["001", "002", "004", "005", "093"] {
        std::fs::write(dir.join(format!("{stem}.ids.tsv")), "").expect("a list file");
    }
    let refused = |decks: Option<&[&str]>| {
        let decks: Option<Vec<String>> = decks.map(|d| d.iter().map(|s| (*s).to_owned()).collect());
        match game::lists(dir, decks.as_deref(), false) {
            Ok(_) => panic!("{decks:?}: refused before the link"),
            Err(e) => e,
        }
    };
    assert!(refused(None).contains("found 5; name four with --decks"));
    assert!(refused(Some(&["001", "002", "004", "006"])).contains("006.ids.tsv is not a file"));
    assert!(refused(Some(&["001", "002", "004", "001"])).contains("named twice"));
}

/// An arm that answers past every legal list: the engine refuses it.
struct Broken;

impl Arm for Broken {
    fn name(&self) -> &str {
        "broken"
    }

    fn reset(&mut self, _: u64, _: u8) {}

    fn answer(&mut self, _: &mut Pos<'_, '_>, _: &Decision, _: &[u32], _: &PolCtx) -> u16 {
        u16::MAX
    }
}

/// A game the engine refuses is returned with its decision, reported with its
/// seed and rotation, and fails the run; no capacity stall is involved.
#[test]
fn a_refused_game_is_reported_with_its_seed_and_fails_the_run() {
    let Ok(t) = game::fixed() else {
        assert!(
            std::env::var_os("GX_ORACLE_REQUIRE").is_none(),
            "card data is required"
        );
        eprintln!("skip: no card-data release");
        return;
    };
    let mut arms: Vec<Box<dyn Arm + '_>> =
        (0..4).map(|_| Box::new(Broken) as Box<dyn Arm>).collect();
    let why = game::play(&t, 11, &mut arms, CAP).expect_err("the engine refuses the answer");
    assert!(why.contains("decision 1"), "{why}");
    let n = stall::report(&t.source, [(11, 2, why.as_str())].into_iter());
    assert_eq!(n, 1, "{why}");
    assert!(stall::verdict(n).is_err());
}
