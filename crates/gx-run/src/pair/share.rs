//! The card data a `pair --batch` run shares between its jobs (issue #5025).
//!
//! A single run loads the card pool for its deck link and drops it. A batch
//! ([`share_pool`]) keeps the pool, and the stand-in stock the first job that
//! needs one loads, for every later job: each is read, never loaded again, and
//! the pool keeps the cards it has lowered.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use gx_bench::real_cmdr::link::Pool;
use gx_bench::real_cmdr::standins::Stock;
use gx_prog::format::FormatId;
use gx_state::scratch::n4::Scratch;

use super::game::{Dv, St, missing};
use super::pool::{DeckSplit, LoadedDecks};

/// Whether the card data is kept for the process.
static SHARING: AtomicBool = AtomicBool::new(false);
/// The pool of a batch, loaded by the first job that links a list.
static POOL: OnceLock<Result<Arc<Pool>, String>> = OnceLock::new();
/// The stand-in stock of a batch, loaded by the first job that needs one.
static STOCK: OnceLock<Result<Stock, String>> = OnceLock::new();

/// Key identifying a loaded deck directory (independent of seeds/schedule/turns).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DeckPoolKey {
    pub dir: PathBuf,
    pub standins: bool,
    pub split: u8,
    pub holdout_bits: u64,
    pub seats: usize,
    pub format: u8,
}

impl DeckPoolKey {
    pub(super) fn new(
        dir: PathBuf,
        standins: bool,
        split: DeckSplit,
        holdout: f64,
        seats: usize,
        format: FormatId,
    ) -> Self {
        Self {
            dir,
            standins,
            split: split as u8,
            holdout_bits: holdout.to_bits(),
            seats,
            format: format as u8,
        }
    }
}

type DeckCell = Arc<OnceLock<Result<Arc<LoadedDecks>, String>>>;

static DECK_POOLS: OnceLock<Mutex<BTreeMap<DeckPoolKey, DeckCell>>> = OnceLock::new();

/// Returns a shared `Arc<Pool>` when batch-sharing is active, else loads a fresh one.
pub(super) fn load_pool() -> Result<Arc<Pool>, String> {
    if SHARING.load(Ordering::Relaxed) {
        return POOL
            .get_or_init(|| Pool::load().map(Arc::new).map_err(|m| missing(&m)))
            .as_ref()
            .map(Arc::clone)
            .map_err(Clone::clone);
    }
    Pool::load().map(Arc::new).map_err(|m| missing(&m))
}

/// Returns a cached [`LoadedDecks`] for `key` in `--batch` mode (single-flight
/// across concurrent open batch jobs), or loads via `build`.
pub(super) fn load_decks(
    key: DeckPoolKey,
    build: impl FnOnce() -> Result<LoadedDecks, String>,
) -> Result<(Arc<LoadedDecks>, bool), String> {
    if !SHARING.load(Ordering::Relaxed) {
        return Ok((Arc::new(build()?), false));
    }
    let map = DECK_POOLS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let cell = {
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(OnceLock::new())),
        )
    };
    let mut built_here = false;
    let res = cell.get_or_init(|| {
        built_here = true;
        build().map(Arc::new)
    });
    res.as_ref()
        .map(|d| (Arc::clone(d), !built_here))
        .map_err(Clone::clone)
}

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
    let pool = load_pool()?;
    f(&pool)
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
