//! Worker-local buffer reuse for [`Searcher`] across seats and games.
//!
//! Each snapshot slot carries a ~220 KB `(St, Dv, codes)` block and each
//! searcher carries a `World` and `SeatRoot`. Sharing one [`ReusePool`] per
//! worker thread lets every seat in a game reuse the same snapshot and
//! held-world slabs (only one seat searches at a time) and lets consecutive
//! seeds recycle `World` and `SeatRoot` boxes without per-game page faults or
//! `__madvise` churn.

use gx_policy::Policy;
use gx_policy::repeat::TurnHistory;
use gx_view::ce::part::Program;

use crate::determinise::Redeal;
use crate::eval::Evaluator;
use crate::seat::root::SeatRoot;
use crate::sim::world::{Held, World};
use crate::sim::{CODES, SEATS};
use crate::tree::node::Tree;

use super::resume::{SnapBuf, Snaps};
use super::{Cands, Plans, Searcher, Trail};

/// Cap on recycled `World` and `SeatRoot` instances kept per worker thread.
const MAX_RECYCLED: usize = 8;

/// Reusable `'static` snapshot, held-world, world, and seat-root slabs shared
/// across seats and games on one worker thread.
#[derive(Default)]
pub struct ReusePool {
    snap_bufs: Vec<SnapBuf>,
    held: Vec<Held>,
    worlds: Vec<World>,
    seat_roots: Vec<SeatRoot>,
}

impl ReusePool {
    /// Pops a recycled `World` or allocates one.
    fn take_world(&mut self) -> World {
        self.worlds.pop().unwrap_or_default()
    }

    /// Pops a recycled `SeatRoot` or allocates one.
    fn take_seat_root(&mut self) -> SeatRoot {
        self.seat_roots.pop().unwrap_or_default()
    }

    /// Returns a `World` to the pool (up to [`MAX_RECYCLED`]).
    fn put_world(&mut self, mut w: World) {
        if self.worlds.len() < MAX_RECYCLED {
            // Keep any held-world slabs in the shared held vec rather than
            // tucked inside an idle World.
            let mut empty = Vec::new();
            w.swap_held(&mut empty);
            if empty.len() > self.held.len() {
                self.held = empty;
            }
            self.worlds.push(w);
        }
    }

    /// Returns a `SeatRoot` to the pool (up to [`MAX_RECYCLED`]).
    fn put_seat_root(&mut self, sr: SeatRoot) {
        if self.seat_roots.len() < MAX_RECYCLED {
            self.seat_roots.push(sr);
        }
    }
}

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// Builds a tree searcher over `program` and `pol`, reusing a `World` and
    /// `SeatRoot` from `pool` when available.
    pub fn with_policy_pooled(program: &'a dyn Program, mut pol: P, pool: &mut ReusePool) -> Self {
        pol.track_repeat(false);
        let pols = core::array::from_fn(|_| pol.clone());
        Self {
            probe: pol.clone(),
            pol,
            pols,
            world: pool.take_world(),
            redeal: Redeal::new(),
            seat_root: pool.take_seat_root(),
            tree: Tree::new(),
            tt: None,
            snaps: Box::new(Snaps::new()),
            oracle: None,
            eval: Evaluator::default(),
            sim_codes: Some(Box::new([0u32; CODES])),
            play_codes: Some(Box::new([0u32; CODES])),
            sim_trail: Some(Box::new(Trail::EMPTY)),
            sim_cands: Some(Box::new(Cands::default())),
            sim_plans: Some(Box::new(Plans::default())),
            program,
            repeat: [TurnHistory::NEW; SEATS],
            guard: false,
            root_seen: None,
            root_logits: Vec::new(),
        }
    }

    /// Swaps this searcher's snapshot and held-world slabs with `pool` in O(1),
    /// so all seats at a table share one slab across searches.
    pub fn swap_pool(&mut self, pool: &mut ReusePool) {
        self.snaps.swap_bufs(&mut pool.snap_bufs);
        self.world.swap_held(&mut pool.held);
    }

    /// Resets per-game state (repeat guard and last tree) so this searcher can
    /// play another game identically to a freshly constructed one.
    pub fn reset_game(&mut self) {
        self.repeat = [TurnHistory::NEW; SEATS];
        self.root_seen = None;
        self.root_logits.clear();
        self.tree.clear();
    }

    /// Consumes this searcher and returns its heavy buffers to `pool`.
    pub fn reclaim_into(mut self, pool: &mut ReusePool) {
        let mut snaps = Vec::new();
        self.snaps.swap_bufs(&mut snaps);
        if snaps.len() > pool.snap_bufs.len() {
            pool.snap_bufs = snaps;
        }
        pool.put_world(self.world);
        pool.put_seat_root(self.seat_root);
    }
}
