//! Real-card lowering tests for extended `Operation::ChooseObjects` shapes
//! (CR 608.2d, 700.2, 608.2c, 400.3, 610.3a): `m1p_choose` one-pick-list
//! shapes (tap any number, move any number / up to N, choose any number of
//! cards from hand or graveyard) and `m1_t15` generalized `ChooseMove` and
//! single-card hand moves. No card names appear here; oracle ids identify the
//! faces in the pinned release.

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
    // m1p_choose: tap any number of untapped permanents you control, read count
    (
        "38a3e144-93ad-497b-9b29-7040b6f337e1",
        "tap any number of untapped Gates, draw that many",
    ),
    (
        "6c943c9d-090b-41c1-9003-24c91601e589",
        "tap any number of untapped creatures, gain 4 life each",
    ),
    // m1p_choose: return / exile any number or up to N permanents (CHOOSE_OBJS)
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
        "6bdc4996-f7d9-4dc4-b70a-aa63f6816b1d",
        "exile any number of non-Angel creatures until source leaves",
    ),
    (
        "cab092f9-b7ff-43b9-935f-310869a4daf8",
        "exile any number of other nonland permanents until source leaves, create tokens",
    ),
    // m1p_choose: choose any number of cards from hand
    (
        "ff0ab867-b710-4b1a-baed-95fc3cf68f79",
        "put any number of cards from hand on bottom of library, draw count + 1",
    ),
    (
        "e7f735ce-e53b-40c0-b449-1f28fdfb2484",
        "modal: put any number of cards from hand on bottom of library, draw count + 1",
    ),
    (
        "8496a8f1-f505-403a-8007-c35aedb90e2d",
        "shuffle any number of cards from hand into library, draw that many",
    ),
    (
        "3999cd64-ff5c-4e2c-8aa6-d14f9f8a2b4c",
        "put any number of creature cards from hand onto battlefield",
    ),
    // m1_t15: single card from your hand to non-battlefield zone
    (
        "00749bad-dded-4fec-bf34-ff14cf561c26",
        "put a card from your hand on bottom of library",
    ),
    (
        "4f9942ee-d3fd-4c01-93eb-870d642ebd83",
        "shuffle a card from your hand into library",
    ),
    (
        "d565cd3d-68d4-4039-9e45-7e69e31d0ffb",
        "exile a card from your hand",
    ),
    // m1_t15: ChooseMove for other destinations and other choosers
    (
        "d9ecb346-7745-4106-a3e1-c467a3b91ec7",
        "return any number of Mountains to hand, deal 2 damage each",
    ),
    (
        "acc74d59-f587-46a2-a90b-865f721d494d",
        "put a creature you control on top of library",
    ),
    (
        "1820b6e9-83fd-40b9-953e-ba1a8ae69614",
        "event subject returns a creature they control to hand",
    ),
    (
        "5f0fa785-37ab-46a8-9ec0-6f8b29576d93",
        "target player returns a permanent they control to hand",
    ),
    (
        "c6c1e576-7197-4067-8cd1-aa535188e1b8",
        "target player exiles a permanent they control",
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
