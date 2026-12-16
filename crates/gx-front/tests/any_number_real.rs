//! "Any number" in two shapes the release gives as `Count::AnyNumber`
//! (Part of #5754): the crew cost of a Vehicle token an ability creates
//! (CR 702.122a), and a saga chapter's target word of any number of cards
//! (CR 714.2b, 601.2c). Real cards, cited by Oracle id. Skips, saying so,
//! when the release is absent.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::lower;
use gx_front::ogram;

/// Four cards whose triggered ability creates a Vehicle token with crew.
const CREWED: [&str; 4] = [
    "30bb01c1-9253-4251-80e7-fb8236b3d858",
    "31cb87bf-1020-4fd5-95f7-8ecb197d823b",
    "715cb547-726f-4bc8-ad46-297d4dccb881",
    "aaafcd69-6295-4d79-8e67-98df0c9bae88",
];
/// A saga whose chapter III targets any number of cards in its controller's graveyard.
const SAGA: &str = "bc475376-54eb-4846-9cfc-5fa2e7908905";
/// A kicked instant whose kicked branch targets any number of creatures you control.
const KICKED: &str = "4f6e2e47-34df-4bf3-a546-e06b42840167";
/// Three more cards whose `Count::AnyNumber` sits in a kicked branch, modal trigger
/// or reflexive trigger (exempt from the census gate even if another shape refuses).
const EXEMPT: [&str; 3] = [
    "169a4a77-12ff-4997-9550-bdcd456aa2f7",
    "faffc9fb-32b3-4015-8c3f-e6b45002c050",
    "c8de07d4-9bc1-4bfe-b5a4-0a58e05af022",
];

#[test]
fn real_any_number_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("any_number_real: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let (mut seen, mut exempt) = (0, 0);
    rel.faces(|f, _| {
        if !f.pool || f.status != "unique" {
            return;
        }
        let id = f.oracle_id.as_str();
        if CREWED.contains(&id) || id == SAGA || id == KICKED {
            seen += 1;
            let low = lower::judge(&schema, f);
            assert!(low.is_ok(), "{id}: {:?}", low.err());
        } else if EXEMPT.contains(&id) {
            exempt += 1;
            if let Err(rs) = lower::judge(&schema, f) {
                assert!(!rs.iter().any(|r| r == "Count::AnyNumber"), "{id}: {rs:?}");
            }
        }
    })
    .expect("faces decode");
    assert_eq!((seen, exempt), (6, 3), "all nine cards are in the release");
}
