//! The pool is every tracked-format card, whatever the printing the snapshot
//! kept: a plain land whose kept printing is digital-only (Oracle id
//! `f0367926-4380-4d22-8cb8-46c2076f102a`, on M3 list 095) is a pool card, so
//! the census lowers it and the compiler takes it. Needs card data.

gx_alloc::install!();

use gx_front::{lower, ogram};

const ID: &str = "f0367926-4380-4d22-8cb8-46c2076f102a";

#[test]
fn a_legal_card_with_a_digital_only_kept_printing_is_in_the_pool() {
    let Some(dir) = ogram::default_dir() else {
        println!("pool_digital_default: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    assert!(rel.pool_shared().expect("the pool builds").contains(ID));
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    assert!(
        cards.iter().any(|l| l.oracle_id == ID),
        "the card lowers in the census"
    );
}
