//! The proof templates (docs/hld/16-scenarios.md, "Proof templates"): every card a template reads
//! is played, and what the engine did is held against what the rules say it does. A template must
//! prove at least as many cards as it did, differ only on the cards listed here, and fail on
//! nearly every case when the effect is taken out of the engine.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::proof::{self, PROOFS, Proof, board::Stock};
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::Verdict;
use gx_scenario::template::face::Corpus;
use std::io::Write;

type Known = &'static [(&'static str, &'static str)];

/// `(template, floor, known differences)` — delete any known line that passes.
const WANT: &[(&str, usize, Known)] = &[
    ("proof-spell", 2356, &[]),
    ("proof-enters", 1256, &[]),
    ("proof-activated", 2730, &[]),
    ("proof-mana", 996, &[]),
    ("proof-triggers", 1284, &[]),
    ("proof-stands", 1143, &[]),
    ("proof-keywords", 3492, &[]),
];

/// The share, in percent, of the cases that must show a wrong engine or lowering and do.
const CAUGHT: usize = 98;

/// Each wrong engine and lowering plays one in this many of the cases that must show it;
/// `gx-template --proof` plays them all.
const STEP: usize = 8;

/// Cards per ability part played on a pull request across all seven templates.
const PR_PER_SHAPE: usize = 1;
const PR_STEP: usize = 8;

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

/// Prints a line past libtest's capture: a passing test's log must name what it skipped.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// Bazel shard index and count when run under `shard_count`; `(0, 1)` otherwise.
fn process() -> (usize, usize) {
    let num = |name| std::env::var(name).ok().map(|v| v.parse::<usize>().expect("a number"));
    let Some(of) = num("TEST_TOTAL_SHARDS") else {
        return (0, 1);
    };
    let at = num("TEST_SHARD_INDEX").expect("TEST_SHARD_INDEX");
    assert!(at < of, "shard {at} of {of}");
    if let Some(p) = std::env::var_os("TEST_SHARD_STATUS_FILE") {
        let _ = std::fs::write(p, "");
    }
    (at, of)
}

fn check(
    p: &Proof,
    known: &[(&str, &str)],
    cases: &[(&str, proof::Shown)],
    pin: &ledger::Pin,
    step: usize,
    floor: Option<usize>,
) -> (Vec<Verdict>, Vec<String>) {
    let (name, mut bad) = (p.name, Vec::new());
    let real = proof::judge_all(cases, pin, Mutation::None);
    let [proved, blind] = proof::proved(cases, &real);
    for ((id, _), v) in cases.iter().zip(&real).filter(|x| *x.1 != Verdict::Pass) {
        if !known.iter().any(|k| k.0 == *id) {
            bad.push(format!("{name}: {id}: {v:?}"));
        }
    }
    for (id, why) in known.iter().filter(|k| proved.contains(k.0)) {
        bad.push(format!("{name}: {id} passes now, delete its line ({why})"));
    }
    if let Some(min) = floor
        && proved.len() < min
    {
        bad.push(format!("{name}: {} cards proved, {min} before", proved.len()));
    }
    say(&format!("{name}: {} cards proved; {} cases", proved.len(), cases.len()));
    let ids = blind.iter().copied().collect::<Vec<_>>().join(" ");
    say(&format!(
        "{name}: not counted, a wrong number or player would pass: {}: {ids}",
        blind.len()
    ));
    for c in proof::caught(p, cases, pin, step) {
        let n = c.must - c.unseen.len();
        say(&format!("{name}: {} fails {n} of the {} cases that must show it", c.wrong, c.must));
        if n * 100 < c.must * CAUGHT || (floor.is_some() && c.must == 0) {
            bad.push(format!("{name}: {} passes {}", c.wrong, c.unseen.join(" ")));
        }
    }
    (real, bad)
}

fn prove(k: usize) {
    let (at, of) = process();
    let (p, (wname, floor, known)) = (&PROOFS[k], WANT[k]);
    assert_eq!((PROOFS.len(), p.name), (WANT.len(), wname));
    let Some(corpus) = Corpus::open().expect("release opens") else {
        say(&format!("{}: no .cards/oracle-grammar; skipped (no card played)", p.name));
        return;
    };
    let stock = Stock::new(&corpus).expect("the board's cards are in the release");
    let made = proof::cases_slice(p, &corpus, &stock, (at, of));
    for s in made.skips() {
        say(&format!("{}: {s}", p.name));
    }
    let min = if of == 1 { floor } else { (floor / of).saturating_sub(20) };
    let (_, bad) = check(p, known, &made.cases, &pin(), STEP, Some(min));
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn a_sample_of_every_ability_shape_does_what_its_text_says() {
    assert_eq!(PROOFS.len(), WANT.len());
    let Some(corpus) = Corpus::open().expect("release opens") else {
        say("proof: no .cards/oracle-grammar; skipped (no card played)");
        return;
    };
    let stock = Stock::new(&corpus).expect("the board's cards are in the release");
    let pin = pin();
    let (mut bad, mut runs) = (Vec::new(), Vec::new());
    for (p, &(wname, _, known)) in PROOFS.iter().zip(WANT) {
        assert_eq!(p.name, wname);
        let cases = proof::sample(p, &corpus, &stock, PR_PER_SHAPE);
        let (real, errs) = check(p, known, &cases, &pin, PR_STEP, None);
        bad.extend(errs);
        runs.push((cases, real));
    }
    let slices: Vec<_> = runs.iter().map(|(c, v)| (c.as_slice(), v.as_slice())).collect();
    let c = proof::counts(&corpus, &slices);
    say(&format!(
        "proof-sample: {} cards >=1 ability; {} every ability; {} apart (one-sided)",
        c.some, c.every, c.every_one_sided
    ));
    for (w, n) in &c.unclaimed {
        say(&format!("clause not checked: {w}: {n} cards"));
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

macro_rules! shard_test {
    ($($fn:ident => $k:expr),+ $(,)?) => {$(
        #[test]
        #[ignore = "full proof run: manual, not in CI"]
        fn $fn() { prove($k); }
    )+};
}

shard_test!(
    an_instant_or_sorcery_does_what_its_text_says_shard_a => 0,
    a_permanents_enters_trigger_does_what_its_text_says_shard_b => 1,
    an_activated_ability_does_what_its_text_says_shard_c => 2,
    a_mana_ability_adds_the_mana_its_text_says_shard_d => 3,
    a_triggered_ability_does_what_its_text_says_shard_e => 4,
    a_permanent_stands_there_as_its_text_says_shard_f => 5,
    a_keyword_does_what_the_rules_say_shard_g => 6,
);
