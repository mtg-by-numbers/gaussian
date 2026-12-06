//! `gx-search::clair`: clairvoyant research settings. They cheat, by name.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A clairvoyant search knows something the searching seat may not (12
//! "Redact"): the cards in the opponents' hands, every hidden card and the
//! order of every library, or the value of a leaf measured by playing it out.
//! It is a ceiling to measure the honest search against, never a seat: the
//! masked contract ([`Config`](crate::sim::Config), [`Root`](crate::sim::Root),
//! [`SearchCtx`](crate::sim::SearchCtx)) holds none of these settings, so no
//! seat that is built from it can reach them. The one way in is
//! [`Searcher::clairvoyant`](crate::tree::Searcher::clairvoyant), a call only
//! a research harness makes (`gx-run`'s `clair-` arms); the run file and the
//! hosted server refuse those names.
//!
//! - [`Sight::Masked`] is the honest redeal (the default, and a no-op here).
//! - [`Sight::Hands`]: every slot hidden from the searching seat is redealt
//!   but those in a hand, which keep their true cards; libraries and other
//!   hidden zones are redealt among themselves, owner by owner. The ceiling
//!   of a perfect belief over hands.
//! - [`Sight::Peek`]: nothing is redealt: every hidden card and every
//!   library's order is the true one. The header generator is still reseeded,
//!   so a future shuffle or coin flip is not known. The ceiling of hidden
//!   information.
//! - [`Oracle`]: a new leaf is scored by `playouts` games played out from it
//!   in the simulation's world (the base policy at every seat, chance reseeded
//!   per playout, at most `cap` decisions each), the mean of their leaf
//!   vectors (a finished game's pot, a capped one's static leaf). With
//!   [`Sight::Peek`] that world is the true one. The ceiling of the leaf.

use crate::determinise::Redeal;

/// What the world maker deals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sight {
    /// Every slot hidden from the searching seat is redealt: the honest arm.
    #[default]
    Masked,
    /// Hidden slots outside a hand are redealt; hands keep their true cards.
    Hands,
    /// Nothing is redealt; only the header generator is reseeded.
    Peek,
}

/// A leaf scored by playing it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oracle {
    /// Playouts per leaf, at least one.
    pub playouts: u32,
    /// Decisions one playout may answer before its static leaf is read.
    pub cap: u32,
}

/// One clairvoyant setting: the sight, and the leaf oracle when there is one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clair {
    /// What the world maker deals.
    pub sight: Sight,
    /// The leaf oracle; `None` is the static leaf.
    pub oracle: Option<Oracle>,
}

impl Clair {
    /// Nothing on: the honest search, through the clairvoyant path.
    pub const MASKED: Clair = Clair {
        sight: Sight::Masked,
        oracle: None,
    };

    /// Whether this setting knows anything the masked search does not.
    pub fn cheats(&self) -> bool {
        *self != Self::MASKED
    }
}

/// The oracle's playout stream: `stream(sim seed, ORACLE, k)` for playout `k`
/// (eight ASCII bytes, as `gx_policy::seed`'s tags are).
pub const ORACLE: u64 = u64::from_be_bytes(*b"clairorc");

/// A world maker that deals by `sight`: the redeal a clairvoyant search uses,
/// for a harness or a test that builds worlds itself. [`Sight::Masked`] is
/// [`Redeal::new`].
pub fn redeal(sight: Sight) -> Redeal {
    let mut r = Redeal::new();
    r.set_sight(sight);
    r
}
