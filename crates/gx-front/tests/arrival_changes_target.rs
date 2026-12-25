//! A target put onto the battlefield with its arrival changed lowers to the plain put and an
//! effect with no end on what arrives, as it enters (CR 400.7, 608.2c, 611.2e, 613.1d): the changes are
//! read from the arrival, never dropped, and the put's own effect index is the one they name.

gx_alloc::install!();

use gx_front::lower;
use gx_front::ogram::{self, Release};

/// A sorcery that returns up to X targets and, when X is large, makes them 4/4 creatures.
const X_TARGETS: &str = "fdfac093-a5c0-47b4-9052-e0af517d83cf";
/// An ability that returns one target and adds a creature type to it.
const ONE_TARGET: &str = "301d1d8e-d3fc-4010-8b29-4724fa0b31cd";
/// An instant that puts a set of cards onto the battlefield as artifacts and nothing else.
const GROUP: &str = "4d891515-39da-492e-ac19-1aa524245449";
/// Every card with permanents that enter as its text says they are.
const ENTER_CHANGED: &[&str] = &[
    "301d1d8e-d3fc-4010-8b29-4724fa0b31cd",
    "39e32fdf-93bf-4390-8275-0d7d10ad7360",
    "4d891515-39da-492e-ac19-1aa524245449",
    "4e769107-0f32-4181-9e57-ffebc2228d3a",
    "71ac4d8c-5b58-4ea8-996b-f0289717c4bb",
    "7fca595e-1902-40fd-a359-622caa612b6a",
    "8110f092-41b0-4e53-a7d7-f7e3cbc4a52a",
    "86be501c-6f05-4ce0-adb0-7adb135bfb93",
    "9038a457-ce01-4f6d-9e2b-5220f08b4290",
    "922c6e1b-abcf-40e0-847e-9ebb7d0b6fd4",
    "b047cd3f-9129-41cc-8b91-b0dc970f5068",
    "b48a149c-aead-43b2-a99e-c964d6d28aa0",
    "c4b6dd8f-cdef-413a-a820-ec47e168b3bd",
    "cb905eb0-bb20-41c0-9695-0f5c71972561",
    "cffb615c-2de0-4c65-9d0b-08a649ba0695",
    "fdfac093-a5c0-47b4-9052-e0af517d83cf",
];

fn text(id: &str) -> Option<String> {
    let Some(dir) = ogram::default_dir() else {
        println!("arrival_changes_target: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let l = lower::cached_shared(&rel)
        .expect("census")
        .iter()
        .find(|l| l.oracle_id == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} lowers"));
    Some(format!("{:?}", l.card.abilities))
}

#[test]
fn an_arrival_change_reads_the_put_that_made_the_arrival() {
    let Some(t) = text(X_TARGETS) else { return };
    // The put is effect 0 of the branch; the change names it.
    assert!(t.contains("Entering(0)"), "{t}");
    assert!(t.contains("Put {"), "{t}");
}

#[test]
fn a_one_target_return_with_a_changed_arrival_lowers() {
    let Some(t) = text(ONE_TARGET) else { return };
    assert!(t.contains("Entering(0)"), "{t}");
}

/// CR 611.2e: a group whose text says what it is enters so.
#[test]
fn a_group_that_enters_with_other_card_types_lowers() {
    let Some(t) = text(GROUP) else { return };
    assert!(t.contains("Entering(0)"), "{t}");
}

/// CR 611.2e: the release has no verb, so the cards read as "is" or "has" are listed. Read the text
/// of a card that is new here: one that says "becomes" or "gains" must not be.
#[test]
fn every_card_whose_permanents_enter_changed_is_listed() {
    let Some(dir) = ogram::default_dir() else {
        println!("arrival_changes_target: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let mut ids: Vec<String> = lower::cached_shared(&rel)
        .expect("census")
        .iter()
        .filter(|l| format!("{:?}", l.card.abilities).contains("Entering("))
        .map(|l| l.oracle_id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids, ENTER_CHANGED);
}
