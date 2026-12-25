//! The packed rows of a payment (docs/hld/05-cast-resolve.md "Packed rows") held against the rules
//! code: at every decision of every scenario each closed step of the seat that decides is made both
//! ways, and the two boards have to be one. A debug build only.

gx_alloc::install!();

use gx_core::control::monitor::LIVE;
use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, trials};
use gx_state::mutant::trial as place;

/// Holds the rows in every scenario whose path has `only` in it, with the engine wrong in the way
/// `mutant` names: how many scenarios, what came apart, and the counts.
fn held(only: &str, mutant: Option<&'static str>) -> (usize, Vec<String>, [u64; 12]) {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut files = run::files(&root);
    files.retain(|p| p.to_string_lossy().contains(only));
    let done = run::par_map(&files, run::threads(), |path| {
        let play = || run::run_file(&root, path, &inputs.pin, &mut CoreEngine::new());
        let (r, held) = trials::packed(mutant, play);
        (r.path, held)
    });
    let (mut wrong, mut counts) = (Vec::new(), [0u64; 12]);
    for (path, held) in done {
        wrong.extend(held.apart.iter().take(2).map(|w| format!("{path}: {w}")));
        counts.iter_mut().zip(held.counts).for_each(|(a, b)| *a += b);
    }
    (files.len(), wrong, counts)
}

#[test]
fn packed_steps_are_the_real_ones() {
    if !LIVE {
        return eprintln!("packed: SKIP: a debug build only");
    }
    let only = std::env::var("GX_PACKED_ONLY").unwrap_or_default();
    let (n, wrong, counts) = held(&only, None);
    println!(
        "packed: {} scenarios, {} boards ({} with too much for a table), {} closed steps made both ways, {} of them after another, {} open, {} short of mana, {} neither allows, {} kept by the payment around them",
        n, counts[place::BOARDS], counts[place::FULL], counts[place::CLOSED], counts[place::PAIRS],
        counts[place::OPEN], counts[place::SHORT], counts[place::CANNOT], counts[place::KEPT],
    );
    assert!(wrong.is_empty(), "{} apart\n{}", wrong.len(), wrong.join("\n"));
}

/// The check sees a builder that is wrong.
#[test]
fn a_wrong_row_is_seen() {
    if !LIVE {
        return eprintln!("packed: SKIP: a debug build only");
    }
    for mutant in ["packed-every-object-inert", "packed-life-untold"] {
        let (n, wrong, _) = held("scenarios/60", Some(mutant));

        println!("packed: {mutant}: {} reports in {n} scenarios", wrong.len());
        assert!(!wrong.is_empty(), "{mutant} goes unseen");
    }
}
