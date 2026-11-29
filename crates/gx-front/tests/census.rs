//! The kind census over the Commander-legal pool of the pinned release
//! (gx-front::lower): cards lowerable, refused, and the top refusing kinds.
//! Counts and kind names only. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_front::{lower, ogram};

#[test]
fn census_of_the_pool() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let (c, cards) = lower::census(&rel).expect("the faces decode");
    print!("{}", c.report(20));
    assert_eq!(c.lowerable, cards.len());
    assert_eq!(
        c.cards,
        c.lowerable + c.refused_by_kind + c.refused_by_shape
    );
    // The pool is the Commander-legal paper cards the release parses.
    assert!(c.cards > 31_000, "pool {}", c.cards);
    assert!(c.lowerable > 0);
}
