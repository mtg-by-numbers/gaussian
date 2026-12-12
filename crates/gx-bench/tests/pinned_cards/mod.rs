// card-data: none of its own (a helper the pinned-card tests share)
//! Lowers only the cards a test names, by Oracle id, through the release's
//! lowered index ([`Index::lower`]), as `real_cmdr::load_fixed` does. A test
//! that needs one to three cards then no longer lowers the whole release
//! (`lower::cached`), which costs several seconds of CPU once per process. A
//! test that checks every pool card keeps `lower::cached`.

#![allow(dead_code)]

use gx_front::lower::Lowered;
use gx_front::lower::index::Index;
use gx_front::ogram;

/// The five basic lands, Plains, Island, Swamp, Mountain and Forest, as the
/// first plain basic of each subtype in Oracle-id order (the card a scan of the
/// pool by shape finds).
pub const BASICS: [&str; 5] = [
    "ac8cc74d-e43b-4118-bba0-dfa8b9c04d45",
    "5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0",
    "56719f6a-1a6c-4c0a-8d21-18f7d7350b68",
    "a3fb7228-e76b-4e96-a40e-20b5fed75685",
    "5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d",
];

/// The pinned release, `None` (saying so, labelled `name`) when it is absent.
pub fn release(name: &str) -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("{name}: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// The lowered cards of `ids` (Oracle ids), in the order asked, read from the
/// release's index alone. Panics on an id the release lacks, as a scan of the
/// pool for it would.
pub fn lower_ids(rel: &ogram::Release, ids: &[&str]) -> Vec<Lowered> {
    let index = Index::open(rel).expect("the lowered index opens");
    for id in ids {
        assert!(index.position(id).is_some(), "{id} is in the release");
    }
    index.lower(ids).expect("the pinned cards lower")
}

/// [`lower_ids`] of `ids` followed by [`BASICS`], so the basics are card ids
/// `ids.len() + 1` to `ids.len() + 5`.
pub fn lower_with_basics(rel: &ogram::Release, ids: &[&str]) -> Vec<Lowered> {
    let all: Vec<&str> = ids.iter().chain(BASICS.iter()).copied().collect();
    lower_ids(rel, &all)
}
