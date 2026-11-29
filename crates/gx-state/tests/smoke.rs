//! Smoke test for `gx-state`: the crate is `no_std` without `alloc`, and using
//! it allocates nothing under the checking allocator.
//!
//! Design: docs/hld/14-speed-alloc.md, "Invariants and verify".

gx_alloc::install!();

use std::hint::black_box;

const LIB: &str = include_str!("../src/lib.rs");

#[test]
fn crate_is_no_std_without_alloc() {
    assert!(LIB.lines().any(|l| l.trim() == "#![no_std]"));
    assert!(!LIB.contains("extern crate alloc"));
    assert!(!LIB.contains("extern crate std"));
}

#[test]
fn use_allocates_nothing() {
    let armed = gx_alloc::check::arm();
    let h = black_box(gx_state::store::HeaderPlaceholder::ZERO);
    assert_eq!(core::mem::size_of_val(&h), 64);
    assert_eq!(
        core::mem::align_of::<gx_state::store::HeaderPlaceholder>(),
        64
    );
    assert_eq!(armed.disarm(), 0);
}
