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

/// What a template proves.
struct Want {
    name: &'static str,
    /// The cards it proves at least; raise it when a change proves more.
    floor: usize,
    /// The cards it is known to differ on, each with its reason; delete a line that passes.
    known: &'static [(&'static str, &'static str)],
}

const WANT: &[Want] = &[
    Want {
        name: "proof-spell",
        floor: 2525,
        known: &[],
    },
    Want {
        name: "proof-enters",
        floor: 1431,
        known: &[],
    },
    Want {
        name: "proof-activated",
        floor: 2943,
        known: &[],
    },
    Want {
        name: "proof-mana",
        floor: 996,
        known: &[],
    },
    Want {
        name: "proof-triggers",
        floor: 1375,
        known: &[],
    },
    Want {
        name: "proof-stands",
        floor: 1143,
        known: &[],
    },
    Want {
        name: "proof-keywords",
        floor: 3492,
        known: &[],
    },
];

/// The share, in percent, of the cases that must show a wrong engine or lowering and do.
const CAUGHT: usize = 98;

/// Each wrong engine and lowering plays one in this many of the cases that must show it;
/// `gx-template --proof` plays them all.
const STEP: usize = 8;

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

/// Prints a line past libtest's capture: a passing test's log must name what it skipped.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// Plays every case of `p`, prints what it proved and what it skipped, and says what is wrong.
fn problems(p: &Proof, want: &Want, corpus: &Corpus, stock: &Stock<'_>) -> Vec<String> {
    let (name, pin, mut bad) = (p.name, pin(), Vec::new());
    let made = proof::cases(p, corpus, stock);
    let real = proof::judge_all(&made.cases, &pin, Mutation::None);
    let [proved, blind] = proof::proved(&made.cases, &real);
    let differ = made
        .cases
        .iter()
        .zip(&real)
        .filter(|x| *x.1 != Verdict::Pass);
    for ((id, _), v) in differ {
        if !want.known.iter().any(|k| k.0 == *id) {
            bad.push(format!("{name}: {id}: {v:?}"));
        }
    }
    for (id, why) in want.known.iter().filter(|k| proved.contains(k.0)) {
        bad.push(format!("{name}: {id} passes now, delete its line ({why})"));
    }
    if proved.len() < want.floor {
        let (n, floor) = (proved.len(), want.floor);
        bad.push(format!("{name}: {n} cards proved, {floor} before"));
    }
    let (n, cases) = (proved.len(), made.cases.len());
    say(&format!("{name}: {n} cards proved; {cases} cases"));
    let ids = blind.iter().copied().collect::<Vec<_>>().join(" ");
    say(&format!(
        "{name}: not counted, a wrong number or player would pass: {}: {ids}",
        blind.len()
    ));
    for s in made.skips() {
        say(&format!("{name}: {s}"));
    }
    for c in proof::caught(p, &made.cases, &pin, STEP) {
        let n = c.must - c.unseen.len();
        say(&format!(
            "{name}: {} fails {n} of the {} cases that must show it",
            c.wrong, c.must
        ));
        if n * 100 < c.must * CAUGHT || c.must == 0 {
            bad.push(format!("{name}: {} passes {}", c.wrong, c.unseen.join(" ")));
        }
    }
    bad
}

/// Plays the template at `k`: each has a test of its own, so they run side by side.
fn prove(k: usize) {
    let (p, want) = (&PROOFS[k], &WANT[k]);
    assert_eq!((PROOFS.len(), p.name), (WANT.len(), want.name));
    let Some(corpus) = Corpus::open().expect("release opens") else {
        say(&format!(
            "{}: no .cards/oracle-grammar; skipped (no card played)",
            p.name
        ));
        return;
    };
    let stock = Stock::new(&corpus).expect("the board's cards are in the release");
    let bad = problems(p, want, &corpus, &stock);
    assert!(
        bad.is_empty(),
        "{} problems:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn an_instant_or_sorcery_does_what_its_text_says() {
    prove(0);
}

#[test]
fn a_permanents_enters_trigger_does_what_its_text_says_shard_a() {
    prove(1);
}

#[test]
fn an_activated_ability_does_what_its_text_says_shard_b() {
    prove(2);
}

#[test]
fn a_mana_ability_adds_the_mana_its_text_says_shard_c() {
    prove(3);
}

#[test]
fn a_triggered_ability_does_what_its_text_says_shard_d() {
    prove(4);
}

#[test]
fn a_permanent_stands_there_as_its_text_says_shard_e() {
    prove(5);
}

#[test]
fn a_keyword_does_what_the_rules_say_shard_f() {
    prove(6);
}
