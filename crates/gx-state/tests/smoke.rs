//! Smoke test for `gx-state`: using it allocates nothing under the checking
//! allocator. That the crate is `no_std` without `alloc` is checked by the gate
//! (`tools/gate.sh` steps `no-std` and `no-alloc`), over every file of `src/`.
//!
//! Design: docs/hld/14-speed-alloc.md, "Invariants and verify".

gx_alloc::install!();

use std::hint::black_box;

#[test]
fn use_allocates_nothing() {
    let armed = gx_alloc::check::arm();
    let st = black_box(gx_state::store::n4::Store::EMPTY);
    assert_eq!(core::mem::size_of_val(&st), 131_072); // 215 pending rows (#6576)
    let h = black_box(st.header());
    assert_eq!(core::mem::size_of_val(&h), 64);
    assert_eq!(armed.disarm(), 0);
}
