//! The packed rows of a payment (docs/hld/05-cast-resolve.md "Packed rows") held against the rules
//! code: at every decision of every scenario each closed step of the seat that decides is made both
//! ways, and the two boards have to be one. A debug build only. The scenarios are played in [`PARTS`] parts,
//! each a target of its own (`shards` in BUILD.bazel).

gx_alloc::install!();

use gx_core::control::monitor::LIVE;
use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, trials};
use gx_state::mutant::trial::{self as place, Forgets};
use std::ops::Range;

/// How many parts play the scenarios: one test each.
const PARTS: usize = 2;

/// Holds the rows in the scenarios of `parts` whose path has `only` in it, built by one that forgets `what`: how
/// many scenarios, what came apart, and the counts.
fn held(
    parts: Range<usize>,
    only: &str,
    what: Option<Forgets>,
) -> (usize, Vec<String>, [u64; place::COUNTS]) {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let all = run::files(&root).into_iter().enumerate();
    let mut files: Vec<_> = all
        .filter(|(i, _)| parts.contains(&(i % PARTS)))
        .map(|(_, p)| p)
        .collect();
    files.retain(|p| p.to_string_lossy().contains(only));
    let done = run::par_map(&files, run::threads(), |path| {
        let play = || run::run_file(&root, path, &inputs.pin, &mut CoreEngine::new());
        let (r, held) = trials::packed(what, play);
        (r.path, held)
    });
    let (mut wrong, mut counts) = (Vec::new(), [0u64; place::COUNTS]);
    for (path, held) in done {
        wrong.extend(held.apart.iter().take(2).map(|w| format!("{path}: {w}")));
        counts.iter_mut().zip(held.counts).for_each(|(a, b)| *a += b);
    }
    (files.len(), wrong, counts)
}

#[test]
fn packed_steps_are_the_real_ones_shard_a() {
    part(0);
}

#[test]
fn packed_steps_are_the_real_ones_shard_b() {
    part(1);
}

/// Plays part `part`.
fn part(part: usize) {
    if !LIVE {
        return eprintln!("packed: SKIP: a debug build only, part {part}");
    }
    let only = std::env::var("GX_PACKED_ONLY").unwrap_or_default();
    let (n, wrong, counts) = held(part..part + 1, &only, None);
    println!(
        "packed: {} scenarios, {} boards ({} with too much for a table), {} closed steps made both ways, {} of them after another, {} open, {} short of mana, {} neither allows, {} kept by the payment around them, {} with no answer; {} cards that change no row on their way to the stack, {} that could",
        n, counts[place::BOARDS], counts[place::FULL], counts[place::CLOSED], counts[place::PAIRS],
        counts[place::OPEN], counts[place::SHORT], counts[place::CANNOT], counts[place::KEPT], counts[place::LOST],
        counts[place::NEAR], counts[place::ASIDE],
    );
    assert!(wrong.is_empty(), "{} apart\n{}", wrong.len(), wrong.join("\n"));
}

/// The check sees a builder that is wrong, whatever it forgets: on the scenarios about mana abilities.
#[test]
fn a_wrong_row_is_seen() {
    if !LIVE {
        return eprintln!("packed: SKIP: a debug build only");
    }
    let mut unseen = Vec::new();
    for what in Forgets::ALL {
        let (n, wrong, _) = held(0..PARTS, "mana-ability-", Some(what));
        println!("packed: {what:?} forgotten: {} reports in {n} scenarios", wrong.len());
        if wrong.is_empty() {
            unseen.push(what);
        }
    }
    assert!(unseen.is_empty(), "unseen: {unseen:?}");
}
