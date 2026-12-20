//! A name inside an ability a static grants (CR 201.4, 201.5, 113.2c): an
//! enchantment grants "{2}, sacrifice this artifact: it deals damage equal to 1
//! plus the number of permanents named <the enchantment> you control". The name
//! is the card named, not the grantee: it resolves against the program's name
//! table, so the row compiles in the real-card program (card ids by position) and
//! refuses `engine:name filter` where the table lacks the name.
//!
//! Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::filter::Subtypes;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;

/// The pinned enchantment that grants the ability to artifacts.
const GRANTER: &str = "00571e7f-4e40-4a07-a529-34580e942338";

fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("granted_named: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

#[test]
fn the_granted_name_resolves_against_the_name_table() {
    let Some(pool) = pool() else { return };
    let card = pool
        .iter()
        .find(|l| l.oracle_id == GRANTER)
        .expect("pinned card lowers");
    let bare = gx_compile::layout::compile(&card.card, &Subtypes::default());
    assert_eq!(
        bare.err().as_deref(),
        Some("engine:name filter"),
        "no table, no name: the grantee is never the card named"
    );
    let st = Subtypes::default();
    st.set_card_names([(card.name.as_str(), 1)]);
    let row = gx_compile::layout::compile(&card.card, &st);
    assert!(row.is_ok(), "{:?}", row.err());
    assert!(RealBook::of(&[card]).is_ok(), "the real-card program builds");
}
