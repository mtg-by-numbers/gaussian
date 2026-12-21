//! The per-card stage report (`examples/cards/mod.rs`, #6647): its id list and line forms, and on
//! the card-data release (skipped, saying so, when it is absent) that a named pool is judged
//! whatever the pool rule says of its cards: a card the rule leaves out gets a verdict, a pool
//! card gets the words the pool's census gives it, and an id the release does not hold is `absent`.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../examples/cards/mod.rs"]
mod cards;

use cards::Stage;
use gx_bench::real::RealBook;
use gx_front::lower::{self, Verdicts};
use gx_front::ogram::{self, Release};
use std::collections::BTreeSet;

#[test]
fn ids_skip_blank_lines_and_comments() {
    let got = cards::ids("# a set\n\n  b-2  \na-1\n#c-3\na-1\n");
    let want: BTreeSet<String> = ["a-1", "b-2"].map(str::to_owned).into();
    assert_eq!(got, want);
}

#[test]
fn each_stage_has_its_line() {
    assert_eq!(cards::line("i", &Stage::Supported), "i\tsupported");
    let lower = Stage::Lower(vec!["Kind::A".into(), "shape:b c".into()]);
    assert_eq!(cards::line("i", &lower), "i\tlower\tKind::A\tshape:b c");
    let compile = Stage::Compile("engine:x\ty\nz".into());
    assert_eq!(cards::line("i", &compile), "i\tcompile\tengine:x y z");
    assert_eq!(cards::line("i", &Stage::Absent), "i\tabsent");
}

#[test]
fn a_card_without_a_verdict_is_absent_and_a_refused_one_keeps_its_words() {
    let mut v = Verdicts::new();
    v.insert("r".into(), vec!["Kind::A".into()]);
    assert_eq!(cards::stage("none", &v, &[]), Stage::Absent);
    assert_eq!(cards::stage("r", &v, &[]), Stage::Lower(vec!["Kind::A".into()]));
    // Lowered by the verdicts, missing from the cards: never called supported.
    v.insert("l".into(), Vec::new());
    assert_eq!(cards::stage("l", &v, &[]), Stage::Absent);
}

#[test]
fn a_named_pool_is_judged_whatever_the_pool_rule_says() {
    let Some(dir) = ogram::default_dir() else {
        println!("cards_stage: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let pool = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let lowered = &pool.cards[0];
    let (refused, words) = pool
        .verdicts
        .iter()
        .find(|(_, w)| !w.is_empty())
        .expect("a pool card the front end refuses");
    // A card with a face that the pool rule leaves out (legal in no tracked format).
    let mut outside = None;
    rel.faces(|f, _| {
        if !f.pool && outside.is_none() {
            outside = Some(f.oracle_id.clone());
        }
    })
    .expect("faces");
    let outside = outside.expect("a face outside the pool");
    let made_up = "00000000-0000-0000-0000-000000000000".to_owned();
    let ids: BTreeSet<String> = [
        lowered.oracle_id.clone(),
        refused.clone(),
        outside.clone(),
        made_up.clone(),
    ]
    .into();
    let named = Release::open(&dir).expect("the pinned release checks");
    let got = cards::report(named, &ids).expect("the report runs");
    assert_eq!(got.len(), ids.len());
    let of = |id: &str| &got.iter().find(|(i, _)| i == id).expect("every id has a line").1;
    let want = match RealBook::of(&[lowered]) {
        Ok(_) => Stage::Supported,
        Err(reason) => Stage::Compile(reason),
    };
    assert_eq!(of(&lowered.oracle_id), &want);
    assert_eq!(of(refused), &Stage::Lower(words.clone()));
    assert_ne!(of(&outside), &Stage::Absent, "a card outside the pool rule gets a verdict");
    assert_eq!(of(&made_up), &Stage::Absent);
}
