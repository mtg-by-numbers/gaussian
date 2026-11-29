//! The per-card status writer: one carddb-shaped `support` row per
//! Commander-legal pool card of the pinned release (engine `gaussian`):
//! `compiled` (lowers and compiles), `lowered` (lowers, the compiler or the
//! engine refuses it) or `not_lowered` (the front end refuses it), with the
//! first refusing kind as the reason. Rows hold Oracle ids and kind names,
//! never card text, and go only to a gitignored directory: the test runs
//! only when `GX_SUPPORT_OUT` names it, and skips, saying so, otherwise or
//! when the release is absent. Design: docs/hld/19-analytics.md (card
//! reach); `python3 -I tools/analytics/analytics.py support` drives it.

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
    let verdicts = lower::verdicts(&rel).expect("the faces decode");
    let lowered = lower::cached(&rel).expect("the faces decode");
    let mut rows = String::from("oracle_id\tengine\tstatus\twhy\n");
    let mut li = lowered.iter().peekable();
    for (id, refusals) in &verdicts {
        let card = li.next_if(|l| &l.oracle_id == id);
        let (status, why) = match (refusals.first(), card) {
            (Some(k), _) => ("not_lowered", k.clone()),
            (None, Some(l)) => {
                match gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default())
                {
                    Ok(_) => ("compiled", "-".to_string()),
                    Err(k) => ("lowered", k),
                }
            }
            (None, None) => ("lowered", "lowered cache miss".to_string()),
        };
        let why = why.replace(['\t', '\n', '\r'], " ");
        writeln!(rows, "{id}\tgaussian\t{status}\t{why}").expect("a string takes writes");
    }
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).expect("make the output directory");
    std::fs::write(out.join("support-gaussian.tsv"), rows).expect("write the rows");
    println!("support: {} cards", verdicts.len());
}
