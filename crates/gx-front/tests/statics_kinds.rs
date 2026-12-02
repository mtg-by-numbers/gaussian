//! `statics::KINDS` lists every kind `statics.rs` has a lowering arm for,
//! `Change::SetController` (layer 2, CR 613.1b) included.
//! Needs no card data.

gx_alloc::install!();

use gx_front::lower::statics;

#[test]
fn set_controller_is_a_static_kind() {
    assert!(statics::KINDS.contains(&"Change::SetController"));
}
