//! The per-card status writer: one carddb-shaped `support` row per
//! tracked-format pool card of the pinned release (engine `gaussian`):
//! `compiled` (lowers and compiles the census's way, below), `lowered`
//! (lowers, the compiler or the engine refuses it) or `not_lowered` (the
//! front end refuses it), with the first refusing kind as the reason. Rows hold Oracle ids and kind names,
//! never card text, and go only to a gitignored directory: the test runs
//! only when `GX_SUPPORT_OUT` names it, and skips, saying so, otherwise or
//! when the release is absent. Design: docs/hld/19-analytics.md (card
//! reach); `python3 -I tools/analytics/analytics.py support` drives it.
//!
//! A second file, `support-reasons.tsv`, holds every reason per card, the way
//! the census compiles it (`compile_lowered` over every face, with Class
//! levels and Case marks, one name table of every lowered card): `oracle_id`,
//! `stage`, `layer` (`front`, `engine`, `compile`, or `-` when compiled) and
//! `reasons` (`;`-joined, `-` when none). A card the front end refuses lists all its refusals; one it lowers
//! lists the compiler's refusal. `tools/cover/cover.py refresh` drives it
//! (docs/agents/coverage.md).

gx_alloc::install!();

use gx_front::{lower, ogram};
use std::fmt::Write as _;

#[test]
fn support_rows() {
    let Some(out) = std::env::var_os("GX_SUPPORT_OUT") else {
        println!("support: SKIP: GX_SUPPORT_OUT is unset");
        return;
    };
    let Some(dir) = ogram::default_dir() else {
        println!("support: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let verdicts = lower::verdicts_shared(&rel).expect("the faces decode");
    let lowered = lower::cached_shared(&rel).expect("the faces decode");
    let st = names(&lowered);
    let mut rows = String::from("oracle_id\tengine\tstatus\twhy\n");
    let mut li = lowered.iter().peekable();
    for (id, refusals) in verdicts.iter() {
        let card = li.next_if(|l| &l.oracle_id == id);
        let (status, why) = match (refusals.first(), card) {
            (Some(k), _) => ("not_lowered", k.clone()),
            (None, Some(l)) => match compile_one(l, &st) {
                Ok(()) => ("compiled", "-".to_string()),
                Err(k) => ("lowered", k),
            },
            (None, None) => ("lowered", "lowered cache miss".to_string()),
        };
        let why = why.replace(['\t', '\n', '\r'], " ");
        writeln!(rows, "{id}\tgaussian\t{status}\t{why}").expect("a string takes writes");
    }
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).expect("make the output directory");
    std::fs::write(out.join("support-gaussian.tsv"), rows).expect("write the rows");
    std::fs::write(out.join("support-reasons.tsv"), reason_rows(&verdicts, &lowered))
        .expect("write the reasons");
    println!("support: {} cards", verdicts.len());
}

/// The layer a reason belongs to: the compiler's refusals carry a prefix.
fn layer(reason: &str) -> &'static str {
    if reason.starts_with("engine:") {
        "engine"
    } else if reason.starts_with("compile:") {
        "compile"
    } else {
        "front"
    }
}

/// A reason as one table cell: no tab, newline or `;`.
fn cell(reason: &str) -> String {
    reason.replace(['\t', '\n', '\r'], " ").replace(';', ",")
}

/// One table for every card, holding every lowered card's name, as the
/// census's (CR 201.4).
fn names(lowered: &[lower::Lowered]) -> gx_compile::filter::Subtypes {
    let st = gx_compile::filter::Subtypes::default();
    st.set_card_names(lowered.iter().enumerate().map(|(i, l)| (l.name.as_str(), i as u16 + 1)));
    st
}

/// One lowered card through the census's compile path: every face, Class
/// levels, Case marks, the names in `st`.
fn compile_one(l: &lower::Lowered, st: &gx_compile::filter::Subtypes) -> Result<(), String> {
    let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let levels: Vec<gx_compile::class::ClassBar> = l
        .levels
        .iter()
        .map(|lv| gx_compile::class::ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect();
    let case = l.case.map(|m| gx_compile::case::CaseBar {
        to_solve: m.to_solve,
        solved_first: m.solved_first,
    });
    st.next_judged();
    gx_compile::layout::compile_lowered(&faces, l.layout, &levels, case, st)
        .map(|_| ())
        .map_err(|k| k.to_string())
}

/// The `support-reasons.tsv` text: one row per pool card, in Oracle-id order.
fn reason_rows(verdicts: &lower::Verdicts, lowered: &[lower::Lowered]) -> String {
    let st = names(lowered);
    let mut rows = String::from("oracle_id\tstage\tlayer\treasons\n");
    let mut li = lowered.iter().peekable();
    for (id, refusals) in verdicts {
        let card = li.next_if(|l| &l.oracle_id == id);
        let (stage, reasons): (&str, Vec<String>) = match (refusals.is_empty(), card) {
            (false, _) => ("not_lowered", refusals.clone()),
            (true, None) => ("lowered", vec!["lowered cache miss".into()]),
            (true, Some(l)) => match compile_one(l, &st) {
                Ok(()) => ("compiled", Vec::new()),
                Err(k) => ("lowered", vec![k]),
            },
        };
        let layer = reasons.first().map_or("-", |r| layer(r));
        let reasons = if reasons.is_empty() {
            "-".to_string()
        } else {
            reasons.iter().map(|r| cell(r)).collect::<Vec<_>>().join(";")
        };
        writeln!(rows, "{id}\t{stage}\t{layer}\t{reasons}").expect("a string takes writes");
    }
    rows
}

/// The table's compiled cards are the census's compiled count: the census
/// test walks the same cards through the same call.
#[test]
fn reasons_compiled_equals_census() {
    let Some(dir) = ogram::default_dir() else {
        println!("support: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let rows = reason_rows(&run.verdicts, &run.cards);
    let compiled = rows
        .lines()
        .filter(|l| l.split('\t').nth(1) == Some("compiled"))
        .count();
    let st = names(&run.cards);
    let census = run.cards.iter().filter(|l| compile_one(l, &st).is_ok()).count();
    assert_eq!(compiled, census, "the table and the census differ");
    assert_eq!(rows.lines().count() - 1, run.verdicts.len(), "one row per pool card");
}

#[test]
fn a_reason_is_one_table_cell() {
    assert_eq!(cell("a\tb;c\nd"), "a b,c d");
    assert_eq!(layer("engine:x"), "engine");
    assert_eq!(layer("compile:x"), "compile");
    assert_eq!(layer("x"), "front");
}

#[test]
fn every_refusal_of_a_refused_card_is_listed() {
    let mut v = lower::Verdicts::new();
    v.insert("a".into(), vec!["k1".into(), "k2".into()]);
    v.insert("b".into(), vec!["only".into()]);
    let text = reason_rows(&v, &[]);
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(rows[1], "a\tnot_lowered\tfront\tk1;k2");
    assert_eq!(rows[2], "b\tnot_lowered\tfront\tonly");
}
