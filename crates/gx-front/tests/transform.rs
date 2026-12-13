//! Transform and convert lower (CR 701.27a, 701.28a, 712.6): "transform this"
//! becomes `Effect::Transform`, "convert this" `Effect::Convert`, "whenever
//! this transforms" `TriggerEvent::Transforms`; an object the lowering cannot
//! name (the result of an earlier instruction) still refuses by its kind.

gx_alloc::install!();

use gx_front::ir::card::Layout;
use gx_front::lower;
use gx_front::ogram::{self, Release};

/// A transforming card whose front face says "transform this".
const TRANSFORM_THIS: &str = "0272ca81-e727-4f4b-b06e-072d70bb5558";
/// A transforming card that triggers when it transforms.
const WHEN_TRANSFORMS: &str = "1374498c-58fd-40b9-b63b-f87fedc42e58";
/// A card whose only gap is putting a permanent onto the battlefield
/// transformed (`BattlefieldState::Transformed`, CR 701.27j): not built here.
const ENTERS_TRANSFORMED: &str = "99d42ae8-8cee-449b-812b-98a81a593077";
/// A card with a convert instruction on its source.
const CONVERT_THIS: &str = "3e924a35-0e08-4050-b33a-a143d2ab5aea";

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("transform: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(Release::open(&dir).expect("the pinned release checks"))
}

/// The card's front face and back faces, as one debug text of their abilities.
fn text(rel: &Release, id: &str) -> (Layout, String) {
    let l = lower::cached_shared(rel)
        .expect("census")
        .iter()
        .find(|l| l.oracle_id == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} lowers"));
    (l.layout, format!("{:?}", l.card.abilities))
}

#[test]
fn transform_this_lowers_to_a_transform_of_the_source() {
    let Some(rel) = release() else { return };
    let (layout, front) = text(&rel, TRANSFORM_THIS);
    // CR 701.27a, 712.6.
    assert_eq!(layout, Layout::Transforming);
    assert!(front.contains("Transform(One(Source))"), "{front}");
}

#[test]
fn a_transforms_trigger_lowers() {
    let Some(rel) = release() else { return };
    let (layout, front) = text(&rel, WHEN_TRANSFORMS);
    assert_eq!(layout, Layout::Transforming);
    assert!(front.contains("Transforms("), "{front}");
}

#[test]
fn convert_this_no_longer_refuses_on_convert() {
    let Some(rel) = release() else { return };
    // CR 701.28a: the instruction lowers; the card may refuse on other kinds.
    let v = lower::verdicts_shared(&rel).expect("verdicts");
    assert!(
        v[CONVERT_THIS]
            .iter()
            .all(|k| k != "KeywordAction::Convert"),
        "{:?}",
        v[CONVERT_THIS]
    );
}

#[test]
fn entering_transformed_still_refuses_by_name() {
    let Some(rel) = release() else { return };
    let v = lower::verdicts_shared(&rel).expect("verdicts");
    let ks = &v[ENTERS_TRANSFORMED];
    assert_eq!(ks, &vec!["BattlefieldState::Transformed".to_string()]);
}

#[test]
fn two_faced_counts() {
    let Some(rel) = release() else { return };
    let cards = lower::cached_shared(&rel).expect("census");
    let n = |l| cards.iter().filter(|c| c.layout == l).count();
    println!(
        "transform: lowered Transforming {} Modal {}",
        n(Layout::Transforming),
        n(Layout::Modal)
    );
    assert!(n(Layout::Transforming) > 10);
}
