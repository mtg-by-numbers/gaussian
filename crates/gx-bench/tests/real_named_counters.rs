// card-data: the pinned oracle-grammar release (skips, saying so, when absent)
//! Real cards that use a named counter (CR 122.1): the card whose ability puts
//! a gold counter on itself and removes it as a cost lowers and compiles into
//! the book; the others name the refusal they still carry.
//!
//! Oracle id prefixes: `8cf77dc4` (gold), `4de0ccab` (incubation).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::lower;
use gx_front::ogram;

/// One card's verdict: its Oracle id, its refusals and its lowering.
type Verdict = (String, Vec<String>, Option<lower::Lowered>);

/// The verdict of each card whose Oracle id starts with one of `prefixes`:
/// its id and the refusals, empty when it lowers.
fn verdicts(prefixes: &[&str]) -> Option<Vec<Verdict>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_named_counters: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = gx_front::census::Schema::new(&rel.schema).expect("schema types");
    let mut out = Vec::new();
    rel.faces(|f, _| {
        if prefixes.iter().any(|p| f.oracle_id.starts_with(p)) {
            match lower::judge(&schema, f) {
                Ok(l) => out.push((f.oracle_id.clone(), Vec::new(), Some(l))),
                Err(r) => out.push((
                    f.oracle_id.clone(),
                    r.iter().map(|x| format!("{x:?}")).collect(),
                    None,
                )),
            }
        }
    })
    .expect("faces read");
    Some(out)
}

/// CR 122.1, 602.2b: the gold-counter card lowers and compiles whole.
#[test]
fn the_gold_counter_card_lowers_and_compiles() {
    let Some(v) = verdicts(&["8cf77dc4"]) else {
        return;
    };
    let [(id, refusals, Some(l))] = v.as_slice() else {
        panic!("the gold card must lower: {v:?}");
    };
    assert!(refusals.is_empty(), "{id}: {refusals:?}");
    RealBook::of(&[l]).expect("the gold card compiles");
}

/// CR 122.1: the incubation card's two abilities lower and compile.
#[test]
fn the_incubation_counter_card_lowers_and_compiles() {
    let Some(v) = verdicts(&["4de0ccab"]) else {
        return;
    };
    let [(id, refusals, Some(l))] = v.as_slice() else {
        panic!("the incubation card must lower: {v:?}");
    };
    assert!(refusals.is_empty(), "{id}: {refusals:?}");
    RealBook::of(&[l]).expect("the incubation card compiles");
}
