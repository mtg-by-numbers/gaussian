//! The baseline policies by name.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! An enum, not a `Box<dyn Policy>`: a driver holds a [`Baseline`] by
//! value, so choosing a policy by name allocates nothing and the policy
//! forks with `Clone`. Each later baseline adds an arm to [`Baseline`],
//! [`names`], [`baseline`] and [`info`]. A policy defined outside the crate
//! registers into [`Policies`], the same names as a value.

mod policies;

pub use policies::{Policies, RegisterError};

use gx_encode::{Pending, SeatView};

use crate::coverage::{self, Coverage};
use crate::first::{self, First};
use crate::fixed::{self, Fixed};
use crate::hbot::{self, Hbot};
use crate::heuristic::{self, Heuristic};
use crate::random::{self, Random};
use crate::{Ctx, Info, Policy};

/// Every registered baseline, by value.
///
/// The variants are large and grow with each policy's memory (`hbot`'s block
/// plan and per-turn activation table are the widest today), which is the
/// point: a driver holds one by value and forks it with `Clone` without
/// allocating, and a box would undo both (the crate's policies are `Copy`).
/// Clippy's variant-size heuristic is therefore off for this enum.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug)]
pub enum Baseline {
    /// [`First`].
    First(First),
    /// [`Random`].
    Random(Random),
    /// [`Fixed`], plain or with the Commander extras.
    Fixed(Fixed),
    /// [`Heuristic`].
    Heuristic(Heuristic),
    /// [`Hbot`], the default policy port.
    Hbot(Hbot),
    /// [`Coverage`], `fixed-commander` that departs from its default at a mode or an option.
    Coverage(Coverage),
}

/// The registered names, in registry order.
pub fn names() -> &'static [&'static str] {
    &[
        "first",
        "random",
        "fixed",
        "fixed-commander",
        "heuristic",
        "hbot",
        "hbot-v1",
        "hbot-v3",
        "coverage",
    ]
}

/// The baseline called `name`, fresh.
pub fn baseline(name: &str) -> Option<Baseline> {
    match name {
        "first" => Some(Baseline::First(First)),
        "random" => Some(Baseline::Random(Random)),
        "fixed" => Some(Baseline::Fixed(Fixed::plain())),
        "fixed-commander" => Some(Baseline::Fixed(Fixed::commander())),
        "heuristic" => Some(Baseline::Heuristic(Heuristic::new())),
        "hbot" => Some(Baseline::Hbot(Hbot::new())),
        "hbot-v1" => Some(Baseline::Hbot(Hbot::v1())),
        "hbot-v3" => Some(Baseline::Hbot(Hbot::v3())),
        "coverage" => Some(Baseline::Coverage(Coverage::new())),
        _ => None,
    }
}

/// The description of the baseline called `name`.
pub fn info(name: &str) -> Option<&'static Info> {
    match name {
        "first" => Some(&first::INFO),
        "random" => Some(&random::INFO),
        "fixed" => Some(&fixed::PLAIN_INFO),
        "fixed-commander" => Some(&fixed::COMMANDER_INFO),
        "heuristic" => Some(&heuristic::INFO),
        "hbot" => Some(&hbot::INFO),
        "hbot-v1" => Some(&hbot::INFO_V1),
        "hbot-v3" => Some(&hbot::INFO_V3),
        "coverage" => Some(&coverage::INFO),
        _ => None,
    }
}

impl Policy for Baseline {
    fn info(&self) -> &'static Info {
        match self {
            Baseline::First(p) => p.info(),
            Baseline::Random(p) => p.info(),
            Baseline::Fixed(p) => p.info(),
            Baseline::Heuristic(p) => p.info(),
            Baseline::Hbot(p) => p.info(),
            Baseline::Coverage(p) => p.info(),
        }
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        match self {
            Baseline::First(p) => p.reset(seed, seat),
            Baseline::Random(p) => p.reset(seed, seat),
            Baseline::Fixed(p) => p.reset(seed, seat),
            Baseline::Heuristic(p) => p.reset(seed, seat),
            Baseline::Hbot(p) => p.reset(seed, seat),
            Baseline::Coverage(p) => p.reset(seed, seat),
        }
    }
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        match self {
            Baseline::First(q) => q.choose(v, p, cx),
            Baseline::Random(q) => q.choose(v, p, cx),
            Baseline::Fixed(q) => q.choose(v, p, cx),
            Baseline::Heuristic(q) => q.choose(v, p, cx),
            Baseline::Hbot(q) => q.choose(v, p, cx),
            Baseline::Coverage(q) => q.choose(v, p, cx),
        }
    }
    fn note(&self) -> crate::obs::Note {
        match self {
            Baseline::First(p) => p.note(),
            Baseline::Random(p) => p.note(),
            Baseline::Fixed(p) => p.note(),
            Baseline::Heuristic(p) => p.note(),
            Baseline::Hbot(p) => p.note(),
            Baseline::Coverage(p) => p.note(),
        }
    }
    fn forced(&mut self, kind: gx_core::control::DecisionKind) -> bool {
        match self {
            Baseline::First(p) => p.forced(kind),
            Baseline::Random(p) => p.forced(kind),
            Baseline::Fixed(p) => p.forced(kind),
            Baseline::Heuristic(p) => p.forced(kind),
            Baseline::Hbot(p) => p.forced(kind),
            Baseline::Coverage(p) => p.forced(kind),
        }
    }
}
