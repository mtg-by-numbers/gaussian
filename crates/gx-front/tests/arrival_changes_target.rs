//! A target put onto the battlefield with its arrival changed lowers to the plain put and an
//! effect with no end on what arrived (CR 400.7, 608.2c, 611.2c, 613.1d): the changes are
//! read from the arrival, never dropped, and the put's own effect index is the one they name.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::lower;
use gx_front::ogram::{self, Release};

/// A sorcery that returns up to X targets and, when X is large, makes them 4/4 creatures.
const X_TARGETS: &str = "fdfac093-a5c0-47b4-9052-e0af517d83cf";
/// An ability that returns one target and adds a creature type to it.
const ONE_TARGET: &str = "301d1d8e-d3fc-4010-8b29-4724fa0b31cd";
/// An instant that puts a set of cards onto the battlefield as artifacts and nothing else.
const GROUP: &str = "4d891515-39da-492e-ac19-1aa524245449";

fn release() -> Option<Release> {
    let dir = ogram::default_dir()?;
    Some(Release::open(&dir).expect("the pinned release checks"))
}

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
    assert!(t.contains("Created(0)"), "{t}");
    assert!(t.contains("Put {"), "{t}");
}

#[test]
fn a_one_target_return_with_a_changed_arrival_lowers() {
    let Some(t) = text(ONE_TARGET) else { return };
    assert!(t.contains("Created(0)"), "{t}");
}

/// CR 611.2e: a group put onto the battlefield as something else enters already
/// changed. The engine changes it only once it is there, so the card refuses by name.
#[test]
fn a_group_that_enters_with_other_card_types_refuses() {
    let Some((schema, faces)) =
        named_faces::faces(release, include_str!("arrival_changes_target.rs"))
    else {
        return;
    };
    let f = faces.iter().find(|f| f.oracle_id == GROUP).expect("in the release");
    let why = lower::judge(&schema, f).expect_err("the group form is refused");
    assert_eq!(why, ["shape:group enters with other types"]);
}
