//! Real increment cards lower and compile (CR 702.191a): the mechanic that was
//! refused as `engine:mechanic Increment`. Prints `increment: compiled <n>
//! refused <m>`. A card whose only ability is increment must compile; the scenario card is
//! one. A card with other abilities may refuse for them, never for increment.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_front::{lower, ogram};
use gx_ir::card::Card;

/// The scenario's card (a 3/4 with reach and increment).
const SCENARIO_CARD: &str = "9494c499-6ead-491f-aeb0-6dbfac4d960c";

#[test]
fn real_increment_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut ok, mut no) = (0, 0);
    let mut seen = 0;
    for l in cards.iter() {
        st.next_judged();
        if !l.kinds.contains("Mechanic::Increment") {
            continue;
        }
        seen += 1;
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        match compile_card(&faces, l.layout, &st) {
            Ok(_) => ok += 1,
            Err(k) => {
                no += 1;
                println!("increment: {} refused {k}", l.oracle_id);
                assert!(!k.contains("Increment"), "{k}");
                assert!(!k.contains("intervening"), "{k}");
            }
        }
    }
    println!("increment: compiled {ok} refused {no}");
    assert!(seen > 0, "the release has increment cards");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == SCENARIO_CARD)
        .expect("the scenario card lowers");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st).expect("the scenario card compiles");
}
