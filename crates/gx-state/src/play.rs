//! `gx-state::play`: the play layout, the one layout the crates outside the core name.
//!
//! Design: D30 in [00-decisions.md](../../../docs/hld/00-decisions.md) and "Two-seat build" in
//! [13-multiplayer.md](../../../docs/hld/13-multiplayer.md#two-seat-build); module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`store::N`] is 4 by default and 2 under the Cargo feature `two-seat` (the two-seat build). The
//! feature changes these names and nothing else: every layout is built in both, the core never
//! names this module, and no manifest enables the feature, so feature unification cannot turn a
//! default build into a two-seat one.

#[cfg(not(feature = "two-seat"))]
pub use crate::{fork::n4 as fork, scratch::n4 as scratch, store::n4 as store};

#[cfg(feature = "two-seat")]
pub use crate::{fork::n2 as fork, scratch::n2 as scratch, store::n2 as store};
