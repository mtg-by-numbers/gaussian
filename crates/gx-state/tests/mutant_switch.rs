//! The test-only engine break switch (`gx_state::mutant`): scoped per thread,
//! restored on every exit including a panic, and allocation-free when armed.
//!
//! Design: `design-mutants-engine-1204.md` section 3B.

gx_alloc::install!();

use gx_state::mutant::{LIVE, on, with};
use std::panic::{AssertUnwindSafe, catch_unwind};

#[test]
fn live_in_a_debug_build() {
    const { assert!(LIVE) };
}

#[test]
fn off_outside_with() {
    assert!(!on("x"));
}

#[test]
fn with_turns_only_the_named_point_on() {
    with(Some("x"), || {
        assert!(on("x"));
        assert!(!on("y"));
    });
    assert!(!on("x"));
    with(None, || assert!(!on("x")));
}

#[test]
fn nesting_restores_the_outer_value() {
    with(Some("a"), || {
        with(Some("b"), || {
            assert!(on("b") && !on("a"));
        });
        assert!(on("a") && !on("b"));
        with(None, || assert!(!on("a")));
        assert!(on("a"));
    });
    assert!(!on("a"));
}

#[test]
fn a_panic_restores() {
    with(Some("outer"), || {
        let r = catch_unwind(AssertUnwindSafe(|| {
            with(Some("inner"), || {
                assert!(on("inner"));
                panic!("boom");
            })
        }));
        assert!(r.is_err());
        assert!(on("outer") && !on("inner"));
    });
    assert!(!on("outer"));
}

#[test]
fn threads_do_not_see_each_other() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let (tx2, rx2) = std::sync::mpsc::channel::<()>();
    let t = std::thread::spawn(move || {
        with(Some("t"), || {
            tx.send(()).unwrap();
            rx2.recv().unwrap();
            assert!(on("t") && !on("m"));
        });
    });
    with(Some("m"), || {
        rx.recv().unwrap();
        assert!(on("m") && !on("t"));
        tx2.send(()).unwrap();
    });
    t.join().unwrap();
    assert!(!on("m") && !on("t"));
}

#[test]
fn with_and_on_allocate_nothing() {
    // Warm the thread-local before arming.
    with(Some("w"), || assert!(on("w")));
    let armed = gx_alloc::check::arm();
    let hit = with(Some("z"), || on("z") && !on("q"));
    assert_eq!(armed.disarm(), 0);
    assert!(hit);
}
