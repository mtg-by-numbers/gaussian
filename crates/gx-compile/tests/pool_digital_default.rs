//! A tracked-format plain land whose kept printing is digital-only (Oracle id
//! `f0367926-4380-4d22-8cb8-46c2076f102a`, on M3 list 095) is a pool card that
//! lowers with no refusal and compiles. Needs card data.

gx_alloc::install!();

use gx_front::{lower, ogram};

const ID: &str = "f0367926-4380-4d22-8cb8-46c2076f102a";

#[test]
fn the_digital_default_land_lowers_and_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("pool_digital_default: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    assert!(
        run.verdicts
            .iter()
            .any(|(id, refusals)| id == ID && refusals.is_empty()),
        "no refusal for the card"
    );
    let l = run
        .cards
        .iter()
        .find(|l| l.oracle_id == ID)
        .expect("the card lowers");
    let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let st = gx_compile::filter::Subtypes::default();
    gx_compile::layout::compile_lowered(&faces, l.layout, &[], None, &st)
        .unwrap_or_else(|k| panic!("the card compiles, refused on {k}"));
}
