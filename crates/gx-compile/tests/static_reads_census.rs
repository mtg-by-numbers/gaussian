//! The statics whose source or host filter makes a read the layer walk has no
//! live answer for (#5508, #2736): which cards, by the read. Prints
//! `static reads: <read> <where> <oracle id>` for every lowered card the compile
//! step refuses with `engine:static source matches reads <read>` or
//! `engine:static host matches reads <read>`, and pins the count per refusal
//! as of the pinned release (measured at main 323faea6d: 13 cards, 4 of them
//! the history read this lane lowers, so none is left on `history`). No card
//! reads a mark, a chosen value or the defender in a static's source or host
//! filter in this release, so no refusal names those yet. Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_front::{lower, ogram};
use std::collections::BTreeMap;

#[test]
fn static_reads_by_kind() {
    let Some(dir) = ogram::default_dir() else {
        println!("static reads: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = gx_compile::filter::Subtypes::default();
    let mut by = BTreeMap::<String, Vec<String>>::new();
    for l in run.cards.iter() {
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar { cost: lv.cost, first: lv.first })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        if let Err(k) = gx_compile::layout::compile_lowered(&faces, l.layout, &levels, case, &st)
            && (k.starts_with("engine:static source matches reads")
                || k.starts_with("engine:static host matches reads"))
        {
            by.entry(k).or_default().push(l.oracle_id.clone());
        }
    }
    for (k, ids) in &by {
        for id in ids {
            println!("static reads: {k} {id}");
        }
    }
    let got: Vec<(&str, usize)> = by.iter().map(|(k, v)| (k.as_str(), v.len())).collect();
    println!("static reads: {got:?}");
    assert_eq!(
        got,
        [
            ("engine:static host matches reads characteristic", 3),
            ("engine:static host matches reads status", 3),
            ("engine:static source matches reads characteristic", 3),
        ]
    );
}
