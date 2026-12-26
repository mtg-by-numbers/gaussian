//! The packed payment search (docs/hld/05-cast-resolve.md "Packed rows") asked about the payments of
//! the games of every scenario, and its answers held against the rules code: a play that it can pay for
//! ends paid by its plan, made with real steps; one that it cannot pay for is not paid by any answers
//! that the game takes. A debug build only.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_core::control::monitor::LIVE;
use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, trials};

#[test]
fn the_search_says_what_the_game_says() {
    if !LIVE {
        return eprintln!("asked: SKIP: a debug build only");
    }
    let only = std::env::var("GX_ASKED_ONLY").unwrap_or_default();
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let mut files = run::files(&root);
    files.retain(|p| p.to_string_lossy().contains(&only));
    let done = run::par_map(&files, run::threads(), |path| {
        let play = || run::run_file(&root, path, &inputs.pin, &mut CoreEngine::new());
        let (r, said) = trials::asked(play);
        (r.path, said)
    });
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let (mut wrong, mut n) = (Vec::new(), 0);
    for (path, said) in &done {
        for q in said {
            n += 1;
            let kind = if q.code.is_some() { "play" } else { "window" };
            let listed = if q.listed { "listed" } else { "not listed" };
            let answer = match q.answer {
                Some(true) if q.why.is_empty() => "yes",
                Some(true) => &format!("yes {}", q.why),
                Some(false) => "no",
                None => &q.why,
            };
            let ends = match q.paid {
                Some(true) => "paid",
                Some(false) => "not paid",
                None if q.answer.is_some() => "not settled",
                None => "",
            };
            let cause = format!("{kind} {listed}: {answer}: {ends}");
            *counts.entry(cause.clone()).or_default() += 1;
            if q.why.starts_with("limit") && std::env::var_os("GX_ASKED_LIMITS").is_some() {
                println!("limit {path}: {} {:x?}: {cause}", q.name, q.code);
            }
            if q.answer.is_some() && q.paid.is_some() && q.answer != q.paid {
                wrong.push(format!("{path}: {} {:x?}: {cause}: {}", q.name, q.code, q.ends));
            }
        }
    }
    println!("asked: {} scenarios, {n} questions", files.len());
    for (cause, n) in &counts {
        println!("{n:8} {cause}");
    }
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.join("\n"));
}
