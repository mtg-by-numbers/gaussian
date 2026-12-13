//! Aftermath (CR 702.127a) and Fuse (CR 702.102a) lower on split cards.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::keyword::Keyword;
use gx_front::lower;
use gx_front::ogram::{self, Release};

/// An Aftermath card.
const AFTERMATH: &str = "16da9e4b-c6ee-4e70-8653-31ca147f3b01";
/// A Fuse card.
const FUSE: &str = "0741151a-fec0-4ed3-9295-0d0f56d24165";

fn lowered(id: &str) -> Option<lower::Lowered> {
    let Some(dir) = ogram::default_dir() else {
        println!("split_mechs: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    Some(
        lower::cached_shared(&rel)
            .expect("census")
            .iter()
            .find(|l| l.oracle_id == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} lowers")),
    )
}

fn count(c: &Card, k: Keyword) -> usize {
    c.abilities
        .iter()
        .filter(|a| matches!(a, Ability::Keyword(x) if *x == k))
        .count()
}

#[test]
fn aftermath_lowers_on_the_right_half() {
    let Some(l) = lowered(AFTERMATH) else { return };
    assert_eq!(count(&l.faces[0], Keyword::Aftermath), 0);
    assert_eq!(count(&l.faces[1], Keyword::Aftermath), 1);
    // Face 0 carries neither: the compiler reads them off the halves.
    assert_eq!(count(&l.card, Keyword::Aftermath), 0);
}

#[test]
fn fuse_lowers_on_both_halves() {
    let Some(l) = lowered(FUSE) else { return };
    assert_eq!(count(&l.faces[0], Keyword::Fuse), 1);
    assert_eq!(count(&l.faces[1], Keyword::Fuse), 1);
    assert_eq!(count(&l.card, Keyword::Fuse), 0);
}
