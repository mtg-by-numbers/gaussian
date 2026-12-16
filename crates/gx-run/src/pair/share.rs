//! The card data a `pair --batch` run shares between its jobs (issue #5025).
//!
//! A single run loads the card pool for its deck link and drops it. A batch
//! ([`share_pool`]) keeps the pool, and the stand-in stock the first job that
//! needs one loads, for every later job: each is read, never loaded again, and
//! the pool keeps the cards it has lowered.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gx_bench::real_cmdr::link::Pool;
use gx_bench::real_cmdr::standins::Stock;
use gx_state::scratch::n4::Scratch;

use super::game::{Dv, St, missing};

/// Whether the card data is kept for the process.
static SHARING: AtomicBool = AtomicBool::new(false);
/// The pool of a batch, loaded by the first job that links a list.
static POOL: OnceLock<Result<Pool, String>> = OnceLock::new();
/// The stand-in stock of a batch, loaded by the first job that needs one.
static STOCK: OnceLock<Result<Stock, String>> = OnceLock::new();

/// From now on the card data is loaded once for this process and kept.
pub fn share_pool() {
    SHARING.store(true, Ordering::Relaxed);
}

/// Whether this process plays a batch: its jobs overlap, so a row counted for
/// the process (search cost, `--cpu-limit`, `--report qgap`) belongs to no one job.
pub(super) fn batch() -> bool {
    SHARING.load(Ordering::Relaxed)
}

/// `f` over the card pool: the process's own when sharing, else one loaded
/// for this call and dropped after it.
pub(super) fn with_pool<R>(f: impl FnOnce(&Pool) -> Result<R, String>) -> Result<R, String> {
    if SHARING.load(Ordering::Relaxed) {
        let pool = POOL
            .get_or_init(|| Pool::load().map_err(|m| missing(&m)))
            .as_ref()
            .map_err(Clone::clone)?;
        return f(pool);
    }
    f(&Pool::load().map_err(|m| missing(&m))?)
}

/// The stand-in stock over `pool`: the process's own when sharing, else one
/// loaded into `own` for this call.
pub(super) fn stock<'a>(pool: &Pool, own: &'a mut Option<Stock>) -> Result<&'a Stock, String> {
    if SHARING.load(Ordering::Relaxed) {
        return STOCK
            .get_or_init(|| Stock::load(pool).map_err(|m| missing(&m)))
            .as_ref()
            .map_err(Clone::clone);
    }
    Ok(own.insert(Stock::load(pool).map_err(|m| missing(&m))?))
}

type LiveBufs = (Box<St>, Box<Dv>, Box<Scratch>);

thread_local! {
    static LIVE_BUFS: RefCell<Option<LiveBufs>> = const { RefCell::new(None) };
}

/// Takes a thread-local recycled `(St, Dv, Scratch)` triple, zeroed for a new game.
pub(super) fn take_live_bufs() -> LiveBufs {
    LIVE_BUFS.with(|cell| match cell.borrow_mut().take() {
        Some((mut g, mut d, mut x)) => {
            *g = St::EMPTY;
            *d = Dv::ZERO;
            *x = Scratch::ZERO;
            (g, d, x)
        }
        None => (
            Box::new(St::EMPTY),
            Box::new(Dv::ZERO),
            Box::new(Scratch::ZERO),
        ),
    })
}

/// Returns `(St, Dv, Scratch)` to the thread-local cache for reuse by the next game.
pub(super) fn put_live_bufs(g: Box<St>, d: Box<Dv>, x: Box<Scratch>) {
    let _ = LIVE_BUFS.try_with(|cell| {
        *cell.borrow_mut() = Some((g, d, x));
    });
}
