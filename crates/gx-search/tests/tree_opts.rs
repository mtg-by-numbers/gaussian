//! `tree_opts`: the tree's default-off search knobs over the real four-seat
//! Commander roots of `tests/tree/roots.rs` (shared with `tests/tree.rs`), in
//! their own target so neither passes the test-time gate:
//! - opponent narrowing (`Config::opponent_nodes`, `Config::opponent_limit`):
//!   with opponents' nodes off, or narrowed to one candidate, every node is the
//!   searching seat's (`tree_opts/opp.rs`, SRCH-N2);
//! - `Config::skip_pass`: a priority pass outside a main phase with an empty
//!   stack is played instead of searched, and off changes nothing
//!   (`tree_opts/skip.rs`, SRCH-S1);
//! - `Config::land_first`: a land the base plays is played instead of
//!   searched, and off changes nothing (`tree_opts/land.rs`, landmiss).
//!
//! Every test that runs a tree takes [`GATE`] for reading, as in `tests/tree.rs`.

gx_alloc::install!();

#[path = "tree_opts/base_prior.rs"]
mod base_prior;
#[path = "tree_opts/land.rs"]
mod land;
#[path = "tree_opts/opp.rs"]
mod opp;
// `tests/tree.rs` reads the whole fixture; this target reads part of it.
#[allow(dead_code)]
#[path = "tree/roots.rs"]
mod roots;
#[path = "tree_opts/selfplay.rs"]
mod selfplay;
#[path = "tree_opts/skip.rs"]
mod skip;

use std::sync::RwLock;

use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::{Outcome, Searcher};
use gx_view::ce::part::Program;

/// The decision seed every test searches at, unless it says otherwise.
pub const SEED: u64 = 0x5eed_12b2;

/// Read by every tree run; nothing in this target takes it for writing, and
/// it is kept so the modules read the same as `tests/tree.rs`'s.
pub static GATE: RwLock<()> = RwLock::new(());

/// The evaluator with the base-policy prior off: the search before D31's
/// default of `base_prior_own = 0.7`, for tests that pin the uniform prior.
pub fn no_base_prior() -> gx_search::eval::Evaluator {
    let mut s = gx_search::eval::Spec::DEFAULT;
    s.set_prior_base(Some(0), Some(0));
    s.resolve()
}

/// A root's tree outcome under `cfg`, with `Never` as the stop.
pub fn outcome(
    s: &mut Searcher<'_>,
    r: &roots::Root,
    program: &dyn Program,
    seed: u64,
    cfg: &Config,
) -> Outcome {
    let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
    s.run(&root, &SearchCtx { seed }, cfg, &mut Never)
}
