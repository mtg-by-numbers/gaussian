//! One object phases out (CR 702.26a, 702.26b), read as the census reads a card: the
//! whole judgement of a real face, the list of kinds that lower included. A test of the
//! lowering alone does not see a kind the list lacks (#2379). Real cards, cited by Oracle
//! id. Skips, saying so, when the release is absent.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::lower;
use gx_front::ogram;

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("phase_out_one: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// A card for each way the text names the object, and the object its phase-out must act on.
const ROWS: [(&str, &str); 7] = [
    // The source: by an activated ability, at a step, unless a cost is paid, in a mode.
    ("02a7d95a-0a45-4aa3-b5b8-01c0b36462d8", "PhaseOut(One(Source))"),
    ("82246ef2-4267-4daf-9463-908c2e142e7d", "PhaseOut(One(Source))"),
    ("66fc64db-7dc4-43fa-8087-281a72286c35", "PhaseOut(One(Source))"),
    ("2f4360f6-9ac7-499f-b0a5-769550ea15ba", "PhaseOut(One(Source))"),
    // A target: of a spell, of an activated ability.
    ("504d5c29-7c37-4c31-8549-2a49eeef74c8", "PhaseOut(One(Target(0)))"),
    ("ac935639-ba30-4b04-86f6-363527e85a8b", "PhaseOut(One(Target(0)))"),
    // The permanent the source is attached to, or last was.
    ("416f49e2-feb1-43e7-befc-b0e02181b202", "PhaseOut(One(AttachedToSourceLki))"),
];

/// Red before the kind was listed: each of these refused with `KeywordAction::PhaseOut`.
#[test]
fn one_object_that_phases_out_lowers_through_the_whole_judgement() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("phase_out_one.rs")) else {
        return;
    };
    for (id, act) in ROWS {
        let f = faces
            .iter()
            .find(|f| f.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} is not in the release"));
        let low = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let read = format!("{:?}", low.card);
        assert_eq!(read.matches("PhaseOut(").count(), 1, "{id}: one phase-out: {read}");
        assert!(read.contains(act), "{id}: not {act}: {read}");
    }
}
