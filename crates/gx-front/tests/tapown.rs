//! No pool card loses "you control" in a choice of any number of creatures to
//! tap (CR 608.2d, 109.5): the pinned release once read one card so (#4441),
//! and g0.22.0 reads it right. A reading without a controller is refused
//! (`tests/tap_any_controller.rs`); this lint names a card whose text has the
//! words and whose reading does not.

gx_alloc::install!();

use gx_front::lower;

/// The card the release read wrong before g0.22.0.
const ONCE_MISREAD: &str = "f758bad0-8f36-4985-ad1d-66b695f3bbb6";

#[test]
fn no_pool_card_loses_the_controller_of_its_tap_choice() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("tapown: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let text = rel.rules_text_shared().expect("rules text");
    let (mut lost, mut read) = (Vec::new(), false);
    rel.faces(|f, _| match lower::lower(f) {
        Err(e) if e.starts_with("shape:tap any controller") => lost.push(f.oracle_id.clone()),
        Ok(_) => read |= f.oracle_id == ONCE_MISREAD,
        Err(_) => {}
    })
    .expect("faces");
    lost.retain(|i| text.get(i).is_some_and(|t| t.to_lowercase().contains("you control")));
    assert!(lost.is_empty(), "the data loses the controller of {lost:?}");
    assert!(read, "the card the release once misread lowers as read");
}
