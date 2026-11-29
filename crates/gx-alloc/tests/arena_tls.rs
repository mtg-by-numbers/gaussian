//! Review fixes in `gx-alloc` (F35): a bump arena's row offsets are the
//! same in every process (aligned from the logical cursor, not the heap
//! address, so ASLR never changes them); a scope or an armed guard dropped
//! during a thread's teardown does not panic (every thread-local the
//! checker reads is a const `Cell`, which registers no destructor).

gx_alloc::install!();

use std::cell::RefCell;

use gx_alloc::check::{self, Scope, ScopeId};
use gx_alloc::pool::BumpArena;

const BUMP: ScopeId = check::lookup("alloc.test.bump-arena");

/// Offsets depend only on the requests: after a 1-byte row, a 64-aligned
/// row starts at 64 in every arena, wherever its buffer landed.
#[test]
fn bump_offsets_do_not_depend_on_the_heap_address() {
    let mut arenas: Vec<BumpArena> = Vec::new();
    for i in 0..16 {
        // Shift the heap between arenas so their bases differ.
        let pad = vec![0u8; 8 + i * 24];
        arenas.push(BumpArena::new(BUMP, 4096));
        drop(pad);
    }
    for a in &mut arenas {
        let r0 = a.alloc(1, 1).unwrap_or_else(|| panic!("full"));
        let r1 = a.alloc(8, 64).unwrap_or_else(|| panic!("full"));
        assert_eq!((r0.off, r1.off), (0, 64));
    }
}

thread_local! {
    static HELD: RefCell<Option<Scope>> = const { RefCell::new(None) };
}

/// A scope held by a thread-local is dropped at thread exit, after the
/// checker's own thread-locals may be gone: no panic, no abort.
#[test]
fn a_scope_dropped_at_thread_exit_is_quiet() {
    let t = std::thread::spawn(|| {
        HELD.with(|h| *h.borrow_mut() = Some(Scope::enter(BUMP)));
    });
    assert!(t.join().is_ok());
}
