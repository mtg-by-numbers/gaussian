//! The `Full` ring: N = 32,768 rows of 16 B allocated once inside
//! `alloc_scope!(log.ring)`, a monotonic u64 tail, wrap over the oldest rows
//! with no capacity stall, the chain hash folding across wraps, and a `Full`
//! mark older than N rows refused (docs/hld/14-speed-alloc.md "`Full` journal
//! ring"; docs/hld/03-events-journal.md "Undo marks", "Cost and allocation").

gx_alloc::install!();

use gx_alloc::check;
use gx_alloc::pool::Ring;
use gx_log::log::{
    ExportError, FullRing, Overwritten, RING_BYTES, RING_ROWS, Row, SCOPE, SEED, chain,
};
use gx_state::event::Event;
use gx_state::journal::{FullLogError, FullMark};
use gx_state::zone::Cause;

fn ev(i: u64) -> Event {
    let i = i as u32;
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

const N: u64 = RING_ROWS as u64;

/// The inherent methods carry `gx_state::journal::FullLog`'s exact signatures.
#[test]
fn full_log_signatures() {
    gx_alloc::alone!();
    let _append: fn(&mut FullRing, &Event) = FullRing::append;
    let _mark: fn(&FullRing) -> FullMark = FullRing::mark;
    let _check: fn(&FullRing, FullMark) -> Result<(), FullLogError> = FullRing::check;
    let _restore: fn(&mut FullRing, FullMark) -> Result<(), FullLogError> = FullRing::restore;
    assert!(RING_ROWS.is_power_of_two());
    assert_eq!(RING_BYTES, 16 * RING_ROWS);
}

/// The ring's one allocation is at `new`, inside `log.ring`; appending past
/// several wraps, marking, restoring and dropping allocate nothing more.
#[test]
fn allocates_once_at_creation() {
    gx_alloc::alone!();
    let _s = serial();
    let armed = check::arm();
    let mut ring = None;
    let made = allocs_in(|| ring = Some(FullRing::new()));
    assert_eq!(made, 1);
    let mut ring = ring.unwrap();
    assert_eq!(ring.ring_bytes(), RING_BYTES);
    assert_eq!((ring.len(), ring.hash(), ring.oldest()), (0, SEED, 0));
    let more = allocs_in(|| {
        for i in 0..3 * N + 5 {
            ring.append(&ev(i));
        }
        let m = ring.mark();
        ring.append(&ev(1));
        ring.restore(m).unwrap();
    });
    assert_eq!(more, 0);
    assert_eq!(ring.len(), 3 * N + 5);
    drop(ring);
    assert_eq!(armed.disarm(), 0);
}

/// Past N rows the ring overwrites its oldest; the slot is tail mod N, the
/// chain hash covers every row since the start.
#[test]
fn wraps_over_the_oldest_rows() {
    gx_alloc::alone!();
    let _s = serial();
    let mut ring = FullRing::new();
    let mut h = SEED;
    for i in 0..N + 100 {
        ring.append(&ev(i));
        h = gx_log::log::step(h, &ev(i).to_bytes());
    }
    assert_eq!(ring.len(), N + 100);
    assert_eq!(ring.oldest(), 100);
    assert_eq!(ring.hash(), h);
    assert_eq!(ring.event(99), None);
    assert_eq!(ring.event(100), Some(ev(100)));
    assert_eq!(ring.event(N + 99), Some(ev(N + 99)));
    assert_eq!(ring.event(N + 100), None);
    assert_eq!(ring.rows().count() as u64, N);
    assert!(
        ring.rows().eq((100..N + 100)
            .map(|i| ev(i).to_bytes())
            .collect::<Vec<_>>()
            .iter())
    );
}

/// Restore truncates to the mark's tail and restores its hash; nested marks
/// restore innermost first; a mark past the tail is refused.
#[test]
fn mark_and_restore() {
    gx_alloc::alone!();
    let _s = serial();
    let mut ring = FullRing::new();
    for i in 0..5000 {
        ring.append(&ev(i));
    }
    let m = ring.mark();
    assert_eq!(m.ring_tail, 5000);
    let at_mark = ring.hash();
    for i in 5000..9000 {
        ring.append(&ev(i));
    }
    let full = ring.hash();
    let rows: Vec<Row> = ring.rows().copied().collect();
    ring.restore(m).unwrap();
    assert_eq!((ring.len(), ring.hash()), (5000, at_mark));
    assert_eq!(ring.hash(), chain(&rows[..5000]));
    assert_eq!(ring.event(5000), None);
    for i in 5000..9000 {
        ring.append(&ev(i));
    }
    assert_eq!(ring.hash(), full);
    let outer = ring.mark();
    ring.append(&ev(1));
    let inner = ring.mark();
    ring.append(&ev(2));
    ring.restore(inner).unwrap();
    ring.restore(outer).unwrap();
    assert_eq!(ring.hash(), full);
    let ahead = FullMark {
        ring_tail: 9001,
        chain_hash: 0,
    };
    assert_eq!(
        ring.restore(ahead),
        Err(FullLogError::Ahead {
            mark: 9001,
            tail: 9000
        })
    );
    assert_eq!(ring.hash(), full);
}

/// A `Full` mark older than N rows is refused as a checked error and changes
/// nothing; a mark exactly N rows old still restores.
#[test]
fn a_mark_older_than_n_rows_is_refused() {
    gx_alloc::alone!();
    let _s = serial();
    let mut ring = FullRing::new();
    let old = ring.mark();
    ring.append(&ev(0));
    let edge = ring.mark();
    for i in 1..=N {
        ring.append(&ev(i));
    }
    assert_eq!(ring.oldest(), 1);
    let (tail, hash) = (ring.len(), ring.hash());
    assert_eq!(
        ring.restore(old),
        Err(FullLogError::Overwritten { mark: 0, oldest: 1 })
    );
    assert_eq!((ring.len(), ring.hash()), (tail, hash));
    ring.restore(edge).unwrap();
    assert_eq!(ring.len(), 1);
}

/// The same events give the same hash on every run and every ring.
#[test]
fn hash_is_stable_across_rings() {
    gx_alloc::alone!();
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

/// Export copies rows into a ring allocated up front and allocates nothing;
/// rows the ring has wrapped over are refused.
#[test]
fn export_allocates_nothing() {
    gx_alloc::alone!();
    let _s = serial();
    let out: Ring<Row> = Ring::new(SCOPE, 16);
    let mut ring = FullRing::new();
    for i in 0..10 {
        ring.append(&ev(i));
    }
    let armed = check::arm();
    let n = allocs_in(|| {
        let cur = ring.export(0, &out).unwrap();
        assert_eq!(cur, 10);
        assert_eq!(ring.export(cur, &out), Ok(10));
    });
    assert_eq!(n, 0);
    assert_eq!(armed.disarm(), 0);
    for i in 0..10 {
        assert_eq!(out.pop(), Some(ev(i).to_bytes()));
    }
    assert_eq!(out.pop(), None);
    for i in 10..N + 20 {
        ring.append(&ev(i));
    }
    assert_eq!(
        ring.export(10, &out),
        Err(ExportError::Overwritten(Overwritten {
            from: 10,
            oldest: 20
        }))
    );
}

/// A restore after a wrap never lowers `oldest`, so the
/// slots the rolled-back rows overwrote are not read as history; an
/// export from past the tail is refused.
#[test]
fn restore_after_a_wrap_keeps_the_window() {
    gx_alloc::alone!();
    let _s = serial();
    let out: Ring<Row> = Ring::new(SCOPE, 16);
    let mut ring = FullRing::new();
    for i in 0..N {
        ring.append(&ev(i));
    }
    let m = ring.mark();
    for i in 0..10 {
        ring.append(&ev(1_000_000 + i));
    }
    assert_eq!(ring.oldest(), 10);
    ring.restore(m).unwrap();
    assert_eq!(ring.len(), N);
    assert_eq!(ring.oldest(), 10, "restore keeps the floor");
    assert_eq!(ring.row(0), None, "row 0 was overwritten");
    assert_eq!(ring.event(9), None);
    assert_eq!(ring.event(10), Some(ev(10)));
    assert_eq!(ring.rows().count() as u64, N - 10);
    assert!(ring.rows().all(|r| Event::from_bytes(r).a < 1_000_000));
    assert_eq!(
        ring.export(N + 5, &out),
        Err(ExportError::Ahead {
            from: N + 5,
            tail: N
        })
    );
    assert!(matches!(
        ring.export(0, &out),
        Err(ExportError::Overwritten(_))
    ));
    // An inner restore after the wrap does not re-admit an older outer mark.
    assert!(
        ring.check(gx_state::journal::FullMark { ring_tail: 5, ..m })
            .is_err()
    );
}

/// #1640: a ring resumed at a checkpoint holds no rows, so it is empty, until
/// the next append.
#[test]
fn a_resumed_ring_is_empty_until_a_row_is_appended() {
    gx_alloc::alone!();
    // Allocates (resume, new): hold the lock so it never lands inside another test's count.
    let _s = serial();
    let mut r = FullRing::resume(SEED, 40);
    assert!(r.is_empty());
    assert_eq!(r.len(), 40);
    r.append(&ev(0));
    assert!(!r.is_empty());
    assert!(FullRing::new().is_empty());
}
