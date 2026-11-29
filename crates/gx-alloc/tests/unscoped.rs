//! An allocation outside any signed-off `alloc_scope!` is caught.
//!
//! Design: docs/hld/14-speed-alloc.md, "Scenarios": a test that pushes to a
//! `Vec` outside any scope fails under the checking allocator.

gx_alloc::install!();

use gx_alloc::check;
use std::hint::black_box;

#[test]
fn unscoped_allocation_is_counted() {
    let armed = check::arm();
    let v: Vec<u64> = black_box(Vec::with_capacity(8));
    drop(black_box(v));
    assert_eq!(armed.disarm(), 1);
    assert!(check::failed());
}

#[test]
#[should_panic(expected = "outside a signed-off alloc_scope!")]
fn unscoped_allocation_fails_the_test() {
    let _armed = check::arm();
    let v: Box<u64> = Box::new(black_box(1));
    black_box(&v);
}

#[test]
fn no_allocation_passes() {
    let armed = check::arm();
    let a = black_box([0u64; 16]);
    black_box(a.iter().sum::<u64>());
    assert_eq!(armed.disarm(), 0);
}

/// REVIEW-neon F13: a nested guard counts its own allocations, and when it
/// ends the outer guard is still armed and still holds every count.
#[test]
fn nested_arm_keeps_the_outer_guard() {
    let outer = check::arm();
    let _ = black_box(vec![1u8; 8]);
    assert_eq!(outer.unscoped(), 1);
    let inner = check::arm();
    let _ = black_box(vec![2u8; 8]);
    assert_eq!(inner.disarm(), 1, "the inner guard counts from zero");
    assert_eq!(outer.unscoped(), 2, "the outer count keeps both");
    let _ = black_box(vec![3u8; 8]);
    assert_eq!(outer.unscoped(), 3, "the outer guard is still armed");
    assert_eq!(outer.disarm(), 3);
    let _ = black_box(vec![4u8; 8]);
    let again = check::arm();
    assert_eq!(again.disarm(), 0, "disarmed outside every guard");
}
