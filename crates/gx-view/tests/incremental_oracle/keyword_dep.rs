//! The oracle's keyword-dependency shape (CR 613.8a, 613.8b): a board with a
//! keyword-reading layer-6 scope beside a keyword grant and removal pair, then
//! one-slot changes to each object in turn. After each, the incremental
//! `chars` equals a rebuild from zero.

#[path = "../chars_layer6_dependency/board.rs"]
mod board;

use board::*;
use gx_state::scratch::n4::Scratch;

#[test]
fn a_one_slot_change_on_a_keyword_dependency_board_equals_a_rebuild() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    for slot in 0..BOARD.len() {
        let (mut g, mut d) = board(&BOARD, &p, &mut w);
        add_counter(&mut g, &mut d, slot);
        pull_all(&g, &mut d, &p, &mut w);
        assert!(rebuilt_same(&g, &d, &p, &mut w), "counter on slot {slot}");
    }
}
