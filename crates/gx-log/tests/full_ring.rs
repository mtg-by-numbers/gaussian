//! The `Full` ring: 64 KB pages allocated only inside `alloc_scope!(log.ring)`,
//! the `Full` journal mark, and rollback (docs/hld/03-events-journal.md "Undo
//! marks", "Cost and allocation"; docs/hld/14-speed-alloc.md).

gx_alloc::install!();

use gx_alloc::check;
use gx_alloc::pool::Ring;
use gx_log::log::{FullRing, PAGE_BYTES, ROWS_PER_PAGE, Row, SCOPE, SEED, chain};
use gx_state::event::Event;
use gx_state::journal::FullMark;
use gx_state::zone::Cause;

fn ev(i: u32) -> Event {
    Event::zone_move(
        (i % 7) as u16,
        i,
        i.wrapping_mul(2_654_435_761) & 0xFF_FFFF,
        Cause::Effect,
    )
}

/// Scope counters are process-wide: tests that read them run one at a time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn allocs_in(f: impl FnOnce()) -> u64 {
    let before = check::counters(SCOPE).0;
    f();
    check::counters(SCOPE).0 - before
}

/// The inherent methods carry `gx_state::journal::FullLog`'s exact signatures.
#[test]
fn full_log_signatures() {
    let _append: fn(&mut FullRing, &Event) = FullRing::append;
    let _mark: fn(&FullRing) -> FullMark = FullRing::mark;
    let _restore: fn(&mut FullRing, FullMark) = FullRing::restore;
}

#[test]
fn empty_ring_allocates_nothing() {
    let _s = serial();
    let armed = check::arm();
    let n = allocs_in(|| {
        let ring = FullRing::new();
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.hash(), SEED);
        assert_eq!(ring.pages(), 0);
        assert_eq!(
            ring.mark(),
            FullMark {
                ring_tail: 0,
                reserve: 0,
                chain_hash: SEED
            }
        );
    });
    assert_eq!(n, 0);
    assert_eq!(armed.disarm(), 0);
}

/// Pages come one per 4,096 rows, all inside `log.ring`; nothing else allocates.
#[test]
fn pages_allocate_only_in_log_ring() {
    let _s = serial();
    let armed = check::arm();
    let mut ring = FullRing::new();
    let first = allocs_in(|| ring.append(&ev(0)));
    assert!(first > 0);
    assert_eq!(ring.pages(), 1);
    assert!(ring.arena_bytes() >= PAGE_BYTES as u64);

    // The rest of the first page: no allocation at all.
    let same_page = allocs_in(|| {
        for i in 1..ROWS_PER_PAGE as u32 {
            ring.append(&ev(i));
        }
    });
    assert_eq!(same_page, 0);

    let more = allocs_in(|| {
        for i in ROWS_PER_PAGE as u32..10_000 {
            ring.append(&ev(i));
        }
    });
    assert!((2..=4).contains(&more), "{more}");
    assert_eq!(ring.pages(), 3);
    assert!(ring.arena_bytes() >= 3 * PAGE_BYTES as u64);
    assert_eq!(ring.len(), 10_000);
    assert_eq!(ring.event(1234), Some(ev(1234)));
    assert_eq!(ring.event(10_000), None);
    drop(ring); // frees inside the scope too
    assert_eq!(armed.disarm(), 0);
}

/// Restore truncates to the mark's tail and restores its hash; replaying the
/// same events after it gives the same hash and reuses the kept pages.
#[test]
fn mark_and_restore() {
    let _s = serial();
    let armed = check::arm();
    let mut ring = FullRing::new();
    for i in 0..5000 {
        ring.append(&ev(i));
    }
    let m = ring.mark();
    assert_eq!(m.ring_tail, 5000);
    assert_eq!(m.chain_hash, ring.hash());
    let at_mark = ring.hash();
    for i in 5000..9000 {
        ring.append(&ev(i));
    }
    let full = ring.hash();
    let rows: Vec<Row> = {
        gx_alloc::alloc_scope!(log.ring);
        ring.rows().copied().collect()
    };

    ring.restore(m);
    assert_eq!(ring.len(), 5000);
    assert_eq!(ring.hash(), at_mark);
    assert_eq!(ring.hash(), chain(&rows[..5000]));
    assert_eq!(ring.event(5000), None);

    // A different branch after the mark, then back again.
    ring.append(&ev(77));
    assert_ne!(ring.hash(), chain(&rows[..5001]));
    ring.restore(m);

    let again = allocs_in(|| {
        for i in 5000..9000 {
            ring.append(&ev(i));
        }
    });
    assert_eq!(again, 0, "kept pages are reused");
    assert_eq!(ring.hash(), full);
    assert!(ring.rows().eq(rows.iter()));

    // Nested marks restore innermost first.
    let outer = ring.mark();
    ring.append(&ev(1));
    let inner = ring.mark();
    ring.append(&ev(2));
    ring.restore(inner);
    assert_eq!(ring.len(), 9001);
    ring.restore(outer);
    assert_eq!(ring.hash(), full);
    rows_scope(rows);
    drop(ring);
    assert_eq!(armed.disarm(), 0);
}

fn rows_scope(v: Vec<Row>) {
    gx_alloc::alloc_scope!(log.ring);
    drop(v);
}

#[test]
#[should_panic(expected = "past the ring tail")]
fn restore_past_tail_panics() {
    let _s = serial();
    let mut ring = FullRing::new();
    ring.append(&ev(0));
    let m = FullMark {
        ring_tail: 2,
        reserve: 0,
        chain_hash: 0,
    };
    ring.restore(m);
}

/// The same events give the same hash on every run and every ring.
#[test]
fn hash_is_stable_across_rings() {
    let _s = serial();
    let mut a = FullRing::new();
    let mut b = FullRing::new();
    for i in 0..3000 {
        a.append(&ev(i));
        b.append(&ev(i));
    }
    assert_eq!(a.hash(), b.hash());
    assert_eq!(a.hash(), chain(a.rows()));
}

/// Export copies rows into a ring allocated up front; exporting allocates nothing.
#[test]
fn export_allocates_nothing() {
    let _s = serial();
    let out: Ring<Row> = Ring::new(SCOPE, 16);
    let mut ring = FullRing::new();
    for i in 0..10 {
        ring.append(&ev(i));
    }
    let armed = check::arm();
    let n = allocs_in(|| {
        let cur = ring.export(0, &out);
        assert_eq!(cur, 10);
        assert_eq!(ring.export(cur, &out), 10);
    });
    assert_eq!(n, 0);
    assert_eq!(armed.disarm(), 0);
    for i in 0..10 {
        assert_eq!(out.pop(), Some(ev(i).to_bytes()));
    }
    assert_eq!(out.pop(), None);
}
