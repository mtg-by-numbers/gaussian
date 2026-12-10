//! The four pools allocate only inside the scope they are built with, and
//! report their arena's bytes.
//!
//! Design: docs/hld/14-speed-alloc.md, "LLD / Data" (pools) and "Algorithms".
//! The search and encode benches of the pool story do not exist yet, so each
//! pool is driven directly on an armed thread: any allocation outside its scope
//! fails the test when the guard drops.

gx_alloc::install!();

use gx_alloc::check::{self, ScopeId};
use gx_alloc::pool::{BumpArena, NODES_PER_CHUNK, NodeSlab, PAGE, Ring, StoreSlab};
use std::hint::black_box;

const STORE: ScopeId = check::lookup("alloc.test.store-slab");
const NODE: ScopeId = check::lookup("alloc.test.node-slab");
const BUMP: ScopeId = check::lookup("alloc.test.bump-arena");
const RING: ScopeId = check::lookup("alloc.test.ring");

/// The scope counters are process-wide and the test harness runs tests on
/// parallel threads, so every test here holds this lock: two tests sharing a
/// scope would otherwise count each other's allocations.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Allocations counted in `id` while `f` runs.
fn allocs_in(id: ScopeId, f: impl FnOnce()) -> u64 {
    let before = check::counters(id).0;
    f();
    check::counters(id).0 - before
}

#[test]
fn store_slab_allocates_only_in_its_scope() {
    gx_alloc::alone!();
    let _s = serial();
    let armed = check::arm();
    // One fork (store + `derived`) at four seats: 141,392 B, from the byte ledger in
    // docs/hld/01-store-identity-zones.md ("Data", fork row; D8, D17).
    let mut slab = StoreSlab::new(STORE, 141_392, 4);
    assert_eq!(slab.block_bytes() % PAGE, 0);
    assert_eq!(slab.arena_bytes(), 0);

    // The first take carves a chunk: allocations, all in scope.
    let grew = allocs_in(STORE, || {
        let a = slab.take();
        slab.bytes_mut(&a)[0] = 7;
        assert_eq!(slab.bytes(&a).as_ptr() as usize % PAGE, 0);
        slab.give(a);
    });
    assert!(grew > 0);
    let bytes = slab.arena_bytes();
    assert!(bytes >= 4 * slab.block_bytes() as u64, "{bytes}");

    // Forks within a chunk reuse the free list: no allocation at all.
    let reused = allocs_in(STORE, || {
        for _ in 0..1000 {
            black_box(Vec::<u8>::new()); // empty: never allocates
            let x = slab.take();
            let y = slab.take();
            slab.bytes_mut(&y).fill(1);
            slab.give(x);
            slab.give(y);
        }
    });
    assert_eq!(reused, 0);
    assert_eq!(slab.blocks(), 4);

    // Exhausting the chunk grows by one more, still in scope.
    let held: [_; 5] = core::array::from_fn(|_| slab.take());
    assert_eq!(slab.blocks(), 8);
    assert!(slab.arena_bytes() > bytes);
    for b in held {
        slab.give(b);
    }
    drop(slab);
    assert_eq!(armed.disarm(), 0);
}

#[test]
#[should_panic(expected = "given back twice")]
fn store_slab_refuses_a_free_block() {
    let _s = serial();
    let mut slab = StoreSlab::new(STORE, PAGE, 2);
    let a = slab.take();
    slab.give(a);
    // Block 0 of another slab, given to this one whose block 0 is free.
    let mut other = StoreSlab::new(STORE, PAGE, 2);
    slab.give(other.take());
}

#[test]
fn node_slab_allocates_one_chunk_per_4096_nodes() {
    gx_alloc::alone!();
    let _s = serial();
    let armed = check::arm();
    let mut nodes: NodeSlab<[u32; 4]> = NodeSlab::new(NODE);
    let n = allocs_in(NODE, || {
        for i in 0..(2 * NODES_PER_CHUNK as u32 + 1) {
            nodes.push([i, 0, 0, 0]);
        }
    });
    // Three chunks, plus the chunk table growing.
    assert!((3..=6).contains(&n), "{n}");
    assert_eq!(nodes.len(), 2 * NODES_PER_CHUNK as u32 + 1);
    assert_eq!(nodes.get(gx_alloc::pool::NodeId(4097))[0], 4097);
    nodes.get_mut(gx_alloc::pool::NodeId(0))[1] = 9;
    assert_eq!(nodes.get(gx_alloc::pool::NodeId(0))[1], 9);
    assert!(nodes.arena_bytes() >= 3 * NODES_PER_CHUNK as u64 * 16);
    nodes.reset();
    assert!(nodes.is_empty());
    drop(nodes);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn bump_arena_allocates_once_and_resets() {
    gx_alloc::alone!();
    let _s = serial();
    let armed = check::arm();
    let mut arena = BumpArena::new(BUMP, 4096);
    assert!(arena.arena_bytes() >= 4096);
    let after_new = check::counters(BUMP).0;
    for batch in 0..100u8 {
        arena.reset();
        let a = arena.push(&[batch; 10]).unwrap();
        let b = arena.alloc(64, 64).unwrap();
        // Aligned from the arena's start, not the heap address (F35).
        assert_eq!(b.off as usize % 64, 0);
        arena.row_mut(b)[0] = batch;
        assert_eq!(arena.row(a), &[batch; 10]);
        assert!(arena.used() >= 74);
    }
    assert!(
        arena.alloc(8192, 1).is_none(),
        "a full arena refuses, never grows"
    );
    assert_eq!(check::counters(BUMP).0, after_new);
    drop(arena);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn ring_allocates_once_and_counts_stalls() {
    gx_alloc::alone!();
    let _s = serial();
    let armed = check::arm();
    let ring: Ring<u64> = Ring::new(RING, 8);
    assert!(ring.arena_bytes() >= 64);
    let after_new = check::counters(RING).0;
    for i in 0..8 {
        ring.push(i);
    }
    assert_eq!(ring.try_push(99), Err(99));
    assert_eq!(ring.pop(), Some(0));
    ring.push(8);
    assert_eq!(ring.len(), 8);
    assert_eq!(ring.stalls(), 0);
    assert_eq!(check::counters(RING).0, after_new);
    assert_eq!(armed.disarm(), 0);

    // A writer on a full ring blocks until the consumer drains: one stall.
    // The consumer waits until the writer has counted its stall, so the
    // count is exactly one.
    std::thread::scope(|s| {
        s.spawn(|| ring.push(9));
        while ring.stalls() == 0 {
            std::thread::yield_now();
        }
        let mut got = Vec::new();
        while got.len() < 9 {
            got.push(ring.pop_wait());
        }
        assert_eq!(got, (1..=9).collect::<Vec<u64>>());
    });
    assert_eq!(ring.stalls(), 1);
    assert!(ring.is_empty());
}

#[test]
fn every_pool_reports_its_own_arena() {
    gx_alloc::alone!();
    let _s = serial();
    let slab = StoreSlab::new(STORE, PAGE, 1);
    let mut other = StoreSlab::new(STORE, PAGE, 1);
    let b = other.take();
    assert_eq!(slab.arena_bytes(), 0, "a pool's bytes are its own arena's");
    assert!(other.arena_bytes() >= PAGE as u64);
    other.give(b);
    eprintln!("backend: {}", gx_alloc::BACKEND);
}
