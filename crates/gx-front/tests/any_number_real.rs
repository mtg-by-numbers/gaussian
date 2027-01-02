//! "Any number" in the shapes the release gives as `Count::AnyNumber`
//! (Part of #5754): the crew cost of a Vehicle token an ability creates
//! (CR 702.122a), a saga chapter's target word of any number of cards
//! (CR 714.2b, 601.2c) and a cast of any number (CR 608.2g, 107.1c). Real
//! cards, cited by Oracle id. Skips, saying so, when the release is absent.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::lower;
use gx_front::ogram;

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("any_number_real: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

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

/// Four cards whose any-number target word has a total mana value or power cap
/// (a number, or the source's cast X; a graveyard ability included).
const TOTALED: [&str; 4] = [
    "9d2b9f3b-9ba1-4f28-8cd9-490803190e24",
    "ad5ff61f-79d6-4dd9-b4fe-17f7a0055c44",
    "d37e8f75-c7cb-4270-bb2f-0125e972ed15",
    "e790f7e6-45f5-45df-b8e5-bcbda4f69f8a",
];
/// A modal trigger whose mode has a capped word: still refused, by name.
const MODAL_TOTALED: &str = "85aa53e8-f062-4d02-bc69-1413f7f0dcf1";

/// Cap rows the capped words lower to (CR 601.2c): none are dropped.
#[test]
fn real_totaled_cards_lower_with_their_caps() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("any_number_real.rs")) else {
        return;
    };
    let (mut seen, mut modal) = (0, 0);
    for f in faces {
        if !f.pool || f.status != "unique" {
            continue;
        }
        let id = f.oracle_id.as_str();
        if TOTALED.contains(&id) {
            seen += 1;
            let low = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            let debug = format!("{:?}", low.card);
            assert!(debug.contains("totals: [TargetTotal"), "{id}: no cap row kept");
        } else if id == MODAL_TOTALED {
            modal += 1;
            let low = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            let debug = format!("{:?}", low.card);
            assert!(
                debug.contains("totals: [TargetTotal") && debug.contains("RunWord"),
                "{id}: expected modal totaled run word, got {debug}"
            );
        }
    }
    assert_eq!((seen, modal), (4, 1), "all five cards are in the release");
}

/// An Aura whose static makes the enchanted permanent a Vehicle with crew 5
/// (CR 205.1a, 702.122a): it lowers whole. So does a Vehicle that enters as a copy
/// with crew 3 and a type change among its exceptions (CR 707.9a).
const CREW_GIVEN: [&str; 2] = [
    "5d47e820-913f-441a-a6cc-37ab3181d79a",
    "f434e266-d9d6-4058-96ff-a1bd4029d8dc",
];

#[test]
fn real_crew_given_beside_other_changes_drops_the_count() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("any_number_real.rs")) else {
        return;
    };
    let mut seen = 0;
    for f in faces {
        if !f.pool || f.status != "unique" || !CREW_GIVEN.contains(&f.oracle_id.as_str()) {
            continue;
        }
        seen += 1;
        let id = f.oracle_id.as_str();
        if id == CREW_GIVEN[0] {
            let low = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            let debug = format!("{:?}", low.card);
            assert!(debug.contains("Vehicle") && debug.contains("Crew"), "{id}: {debug}");
            continue;
        }
        let low = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let debug = format!("{:?}", low.card);
        // The copy is an artifact and a Vehicle only, and has crew 3 (CR 707.9a, 702.122a).
        assert!(
            debug.contains(r#"add_subtypes: ["Vehicle"], subtypes_only: true"#)
                && debug.contains("add_types: [Artifact], types_only: true")
                && debug.contains("add_abilities: [Activated { cost: Cost { parts: [TapPower { power: 3"),
            "{id}: {debug}"
        );
    }
    assert_eq!(seen, 2, "both cards are in the release");
}

#[test]
fn real_any_number_cards_lower() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("any_number_real.rs")) else {
        return;
    };
    let (mut seen, mut exempt) = (0, 0);
    for f in faces {
        if !f.pool || f.status != "unique" {
            continue;
        }
        let id = f.oracle_id.as_str();
        if CREWED.contains(&id) || id == SAGA || id == KICKED {
            seen += 1;
            let low = lower::judge(&schema, f);
            assert!(low.is_ok(), "{id}: {:?}", low.err());
            if id == KICKED {
                let s = format!("{:?}", low.unwrap().card);
                assert!(s.contains("UnkickedOnly(") && s.contains("UpTo("), "{id}: {s}");
            }
        } else if EXEMPT.contains(&id) {
            exempt += 1;
            if let Err(rs) = lower::judge(&schema, f) {
                assert!(!rs.iter().any(|r| r == "Count::AnyNumber"), "{id}: {rs:?}");
            }
        }
    }
    assert_eq!((seen, exempt), (6, 3), "all nine cards are in the release");
}

/// An activated ability that casts any number of spells from its controller's
/// hand without paying their mana costs (CR 608.2g, 107.1c).
const CAST_ANY: &str = "775617cd-7264-4365-94c4-ffae4eb9ec8b";
/// A cast of any number of exiled cards beside a search of every player's
/// library: the cards are what all those searches moved, one kept set (CR 608.2c).
const CAST_ANY_SEARCH: &str = "2274c7ae-5a40-4fd4-a4ac-6f56b23034e4";

#[test]
fn real_cast_of_any_number_lowers() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("any_number_real.rs")) else {
        return;
    };
    let mut seen = 0;
    for f in faces {
        if !f.pool || f.status != "unique" {
            continue;
        }
        let id = f.oracle_id.as_str();
        if id == CAST_ANY {
            seen += 1;
            let low = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            let s = format!("{:?}", low.card);
            assert!(s.contains("count: 255"), "{id}: {s}");
        } else if id == CAST_ANY_SEARCH {
            seen += 1;
            let low = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            let s = format!("{:?}", low.card);
            assert!(s.contains("Kept(129, Library(Put { from: Selected(0), to: Zone(Exile)"), "{id}: {s}");
            assert!(s.contains("PlayCards { set: Moved(129), copies: None, free: true, instead: None, by: You, count: 255"), "{id}: {s}");
        }
    }
    assert_eq!(seen, 2, "both cards are in the release");
}
