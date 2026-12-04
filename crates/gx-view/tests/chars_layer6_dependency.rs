//! Layer 6 keyword-filter dependency under a one-slot change (CR 613.8a,
//! 613.8b; invariant 8): a layer-6 static that reads keywords waits for the
//! effect that grants or removes a keyword it reads, and an incremental walk
//! after one object changes decides that over every object a provider
//! reaches, not only the changed one, so `chars` equals a rebuild.

gx_alloc::install!();

#[path = "chars_layer6_dependency/board.rs"]
mod board;

use board::*;
use gx_state::scratch::n4::Scratch;
use gx_view::chars::{self, kw};

/// CR 613.8a: the lord depends on the giver through the bear, so the order is
/// strip, giver, lord and the flyer is indestructible. A +1/+1 counter on the
/// flyer must not change that.
#[test]
fn a_counter_on_the_flyer_keeps_the_keyword_dependency_order() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let (mut g, mut d) = board(&BOARD, &p, &mut w);
    assert_ne!(special(&d) & SP_ABILITY_REACHED, 0, "the pair sets the bit");
    assert!(chars::has(&entry(&d, 0), kw::INDESTRUCTIBLE), "built");
    assert!(rebuilt_same(&g, &d, &p, &mut w), "built equals a rebuild");
    add_counter(&mut g, &mut d, 0);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(
        chars::has(&entry(&d, 0), kw::INDESTRUCTIBLE),
        "a counter on the flyer leaves it indestructible, as a rebuild does"
    );
    assert!(
        rebuilt_same(&g, &d, &p, &mut w),
        "incremental equals a rebuild"
    );
}
