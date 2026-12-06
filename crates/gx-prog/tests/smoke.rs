//! Smoke test for `gx-prog`: using it allocates nothing under the checking
//! allocator. That the crate is `no_std` without `alloc` is checked by the gate
//! (`tools/gate.sh` steps `no-std` and `no-alloc`), over every file of `src/`.
//!
//! Design: docs/hld/14-speed-alloc.md, "Invariants and verify".

gx_alloc::install!();

use std::hint::black_box;

#[test]
fn use_allocates_nothing() {
    let armed = gx_alloc::check::arm();
    black_box(gx_prog::op::Opcode::from_code(0));
    assert_eq!(armed.disarm(), 0);
}
