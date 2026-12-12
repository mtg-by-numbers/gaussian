//! Real-card lowering tests for the `m1p_choose` one-pick-list shapes of
//! `Operation::ChooseObjects` over battlefield permanents (CR 608.2d, 608.2c,
//! 400.3): tap any number, and move any number or up to N. No card names
//! appear here; oracle ids identify the faces in the pinned release.

gx_alloc::install!();

use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("choose_objects_shapes: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(Release::open(&dir).expect("the pinned release checks"))
}

const CASES: &[(&str, &str)] = &[
    // tap any number of untapped permanents you control, read the count
    (
        "38a3e144-93ad-497b-9b29-7040b6f337e1",
        "tap any number of untapped Gates, draw that many",
    ),
    (
        "6c943c9d-090b-41c1-9003-24c91601e589",
        "tap any number of untapped creatures, gain 4 life each",
    ),
    // return any number or up to N permanents (CHOOSE_OBJS)
    (
        "b1d43244-38b3-498d-8522-9b4011998a66",
        "return any number of Swamps to hand, target discards that many",
    ),
    (
        "cd76e1a4-d6ff-419a-a881-1b77eb6ae581",
        "return any number of Plains to hand, pump by count",
    ),
    (
        "121f6c96-2911-4ee3-b14e-d3b143eb14c3",
        "return up to two lands you control to hand",
    ),
    (
        "d9ecb346-7745-4106-a3e1-c467a3b91ec7",
        "return any number of Mountains to hand, deal 2 damage each",
    ),
    // exile any number until the source leaves (CR 610.3a)
    (
        "6bdc4996-f7d9-4dc4-b70a-aa63f6816b1d",
        "exile any number of permanents until the source leaves",
    ),
    (
        "cab092f9-b7ff-43b9-935f-310869a4daf8",
        "exile any number of permanents until the source leaves",
    ),
    (
        "e04f151a-66bb-4bc3-a625-91cd23cb1b18",
        "return up to two permanents you control to hand",
    ),
];

#[test]
fn refused_choose_objects_shapes_lower() {
    let Some(rel) = release() else { return };
    let ix = Index::open(&rel).expect("lowered index");
    for &(id, desc) in CASES {
        assert!(
            ix.lower_one(id).expect("read").is_some(),
            "{id} ({desc}) should lower"
        );
    }
}
