//! The proof templates (docs/hld/16-scenarios.md, "Proof templates"): every card a template reads
//! is played, and what the engine did is held against what the rules say it does. A template must
//! have passing boards for at least as many cards as it did, differ only on the cards listed here, and fail on
//! nearly every case when the effect is taken out of the engine.
//!
//! A card counted here has boards that pass. No ability is switched off, so this is not proof that
//! a board would notice a missing ability; `tests/proof_shown/` holds that.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::proof::shown::shown;
use gx_scenario::proof::{self, PROOFS, Proof, board::Stock};
use gx_scenario::run::engine::{CoreEngine, Mutation, without};
use gx_scenario::run::{par_map, threads};
use gx_scenario::template::{Verdict, judge};
use gx_scenario::template::face::Corpus;
use std::collections::BTreeMap;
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
    ("proof-offers", 2627, &[]),
];

/// The share, in percent, of the cases that must show a wrong engine or lowering and do.
const CAUGHT: usize = 98;

/// Each wrong engine and lowering plays one in this many of the cases that must show it;
/// `gx-template --proof` plays them all.
const STEP: usize = 8;

/// Cards per ability part played on a pull request across all eight templates.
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
        bad.push(format!("{name}: {} cards whose boards pass, {min} before", proved.len()));
    }
    say(&format!("{name}: {} cards whose boards pass; {} cases", proved.len(), cases.len()));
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
    // To write the boards takes most of the time: one template on each thread.
    let samples = par_map(PROOFS, threads(), |p| {
        proof::sample(p, &corpus, &stock, PR_PER_SHAPE)
    });
    for ((p, &(wname, _, known)), cases) in PROOFS.iter().zip(WANT).zip(samples) {
        assert_eq!(p.name, wname);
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

/// Per template, a line per card with a passing board: the first eight characters of its Oracle
/// id and, in hex, the bits of the abilities such a board shows (it fails without them; 0 = the
/// card has a board and no bit). A line only goes, or loses a bit, by hand.
const SHOWN: &[&str] = &[
    include_str!("proof_shown/proof-spell.ids"),
    include_str!("proof_shown/proof-enters.ids"),
    include_str!("proof_shown/proof-activated.ids"),
    include_str!("proof_shown/proof-mana.ids"),
    include_str!("proof_shown/proof-triggers.ids"),
    include_str!("proof_shown/proof-stands.ids"),
    include_str!("proof_shown/proof-keywords.ids"),
    include_str!("proof_shown/proof-offers.ids"),
];

/// With `GX_SHOWN_WRITE` naming `tests/proof_shown`, tries every ability and adds what is new.
fn still_shown(k: usize) {
    let (at, of) = process();
    let p = &PROOFS[k];
    let write = std::env::var_os("GX_SHOWN_WRITE");
    let Some(corpus) = Corpus::open().expect("release opens") else {
        say(&format!("{}: no .cards/oracle-grammar; skipped (no card played)", p.name));
        return;
    };
    let stock = Stock::new(&corpus).expect("the board's cards are in the release");
    let mut listed: BTreeMap<&str, u64> = SHOWN[k]
        .lines()
        .map(|l| {
            let (id, mask) = l.split_once(' ').expect("id mask");
            (id, u64::from_str_radix(mask, 16).expect("hex"))
        })
        .collect();
    let mine: BTreeMap<&str, u64> = listed
        .iter()
        .enumerate()
        .filter(|x| x.0 % of == at)
        .map(|(_, (id, m))| (*id, *m))
        .collect();
    let cases = proof::cases_of(p, &corpus, &stock, |id| {
        write.is_some() || mine.contains_key(&id[..8])
    });
    let printed: BTreeMap<&str, Vec<String>> = corpus
        .faces
        .iter()
        .map(|f| {
            let kinds = f.abilities.iter().map(|a| a.kind.clone()).collect();
            (f.oracle_id.as_str(), kinds)
        })
        .collect();
    let kinds = |id: &str| printed.get(id).cloned().unwrap_or_default();
    let got = shown(&cases, &pin(), kinds, |id| match write {
        Some(_) => u64::MAX,
        None => mine[&id[..8]],
    });
    let mut short = BTreeMap::new();
    for (id, m) in &got {
        let twice = short.insert(&id[..8], *m);
        assert!(twice.is_none(), "two cards begin {}: lengthen the ids", &id[..8]);
    }
    say(&format!(
        "{}: {} cards, {} abilities shown",
        p.name,
        short.len(),
        short.values().map(|m| m.count_ones()).sum::<u32>()
    ));
    if let Some(dir) = write {
        for (id, m) in &short {
            *listed.entry(id).or_default() |= m;
        }
        let text: String = listed.iter().map(|(id, m)| format!("{id} {m:x}\n")).collect();
        let file = std::path::Path::new(&dir).join(format!("{}.ids", p.name));
        std::fs::write(file, text).expect("write ids");
        return;
    }
    let lost: Vec<_> = mine
        .iter()
        .filter_map(|(id, m)| match short.get(id) {
            None => Some(format!("{}: {id}: no board of it passes now", p.name)),
            Some(now) if m & !now != 0 => Some(format!(
                "{}: {id}: abilities {:x} were shown by a board and are not now",
                p.name,
                m & !now
            )),
            Some(_) => None,
        })
        .collect();
    assert!(lost.is_empty(), "{} problems:\n{}", lost.len(), lost.join("\n"));
}

macro_rules! shown_test {
    ($($fn:ident => $k:expr),+ $(,)?) => {$(
        #[test]
        #[ignore = "full proof run: manual, not in CI"]
        fn $fn() { still_shown($k); }
    )+};
}

shown_test!(
    every_ability_a_spell_board_showed_is_still_shown_shard_h => 0,
    every_ability_an_enters_board_showed_is_still_shown_shard_i => 1,
    every_ability_an_activated_board_showed_is_still_shown_shard_j => 2,
    every_ability_a_mana_board_showed_is_still_shown_shard_k => 3,
    every_ability_a_triggered_board_showed_is_still_shown_shard_l => 4,
    every_ability_a_standing_board_showed_is_still_shown_shard_m => 5,
    every_ability_a_keyword_board_showed_is_still_shown_shard_n => 6,
    every_ability_an_offer_board_showed_is_still_shown_shard_p => 7,
);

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
    a_player_is_offered_what_one_ability_allows_shard_o => 7,
);

/// A card that comes back onto the battlefield enters tapped as its own entry says (CR 614.1d).
/// The template reads that itself, so a program built without the entry fails its board.
#[test]
fn a_program_without_the_tapped_entry_fails_the_board() {
    let Some(corpus) = Corpus::open().expect("release opens") else {
        return say("enters tapped: no .cards/oracle-grammar; skipped (no card played)");
    };
    let stock = Stock::new(&corpus).expect("the board's cards are in the release");
    let p = PROOFS.iter().find(|p| p.name == "proof-activated");
    let face = corpus.faces.iter().find(|f| f.oracle_id.starts_with("e5762815"));
    let (p, face) = (p.expect("template"), face.expect("card"));
    let cases = (p.make)(&stock, 0, face).cases;
    let case = cases.iter().find(|s| s.case.text.contains("tapped @s"));
    let case = &case.expect("a board that expects it tapped").case;
    let play = || judge(case, &pin(), &mut CoreEngine::mutant(Mutation::None));
    assert_eq!(play(), Verdict::Pass, "{}", case.text);
    let printed: Vec<String> = face.abilities.iter().map(|a| a.kind.clone()).collect();
    // The entry is printed first.
    let without_entry = without(&face.oracle_id, 0, &printed, play);
    assert!(matches!(without_entry, Verdict::Finding(_)), "{without_entry:?}");
}

/// A card's boards come from the card and the board cards alone, so adding or removing other
/// cards leaves them, and what the lists under `tests/proof_shown/` hold, as they were.
#[test]
fn a_cards_boards_do_not_depend_on_the_other_cards() {
    let Some(corpus) = Corpus::open().expect("release opens") else {
        return say("same boards: no .cards/oracle-grammar; skipped (no card played)");
    };
    let stock = Stock::new(&corpus).expect("the board's cards are in the release");
    let p = PROOFS.iter().find(|p| p.name == "proof-spell").expect("template");
    let boards = |ids: &[&str], of: &str| -> Vec<String> {
        let keep = |id: &str| ids.iter().any(|w| id.starts_with(w));
        let cases = proof::cases_of(p, &corpus, &stock, keep).into_iter();
        let mine = cases.filter(|(id, _)| id.starts_with(of));
        mine.map(|(_, s)| s.case.text).collect()
    };
    // The second card's first targets give no whole board, so later ones are tried.
    let pair = ["359ceca4", "6c75b92a"];
    for of in pair {
        let alone = boards(&[of], of);
        assert!(!alone.is_empty(), "{of}");
        assert_eq!(alone, boards(&pair, of), "{of}");
    }
}
