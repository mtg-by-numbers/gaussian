//! The card data a `pair --batch` run shares between its jobs (issue #5025).
//!
//! A single run loads the card pool for its deck link and drops it. A batch
//! ([`share_pool`]) keeps the pool, and the stand-in stock the first job that
//! needs one loads, for every later job: each is read, never loaded again, and
//! the pool keeps the cards it has lowered.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gx_bench::real_cmdr::link::Pool;
use gx_bench::real_cmdr::standins::Stock;

use super::game::missing;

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
