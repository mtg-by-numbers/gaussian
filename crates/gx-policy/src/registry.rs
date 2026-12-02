//! The baseline policies by name.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! An enum, not a `Box<dyn Policy>`: a driver holds a [`Baseline`] by
//! value, so choosing a policy by name allocates nothing and the policy
//! forks with `Clone`. Each later baseline adds an arm to [`Baseline`],
//! [`names`], [`baseline`] and [`info`].

use gx_encode::{Pending, SeatView};

use crate::first::{self, First};
use crate::random::{self, Random};
use crate::{Ctx, Info, Policy};

/// Every registered baseline, by value.
#[derive(Clone, Copy, Debug)]
pub enum Baseline {
    /// [`First`].
    First(First),
    /// [`Random`].
    Random(Random),
}

/// The registered names, in registry order.
pub fn names() -> &'static [&'static str] {
    &["first", "random"]
}

/// The baseline called `name`, fresh.
pub fn baseline(name: &str) -> Option<Baseline> {
    match name {
        "first" => Some(Baseline::First(First)),
        "random" => Some(Baseline::Random(Random)),
        _ => None,
    }
}

/// The description of the baseline called `name`.
pub fn info(name: &str) -> Option<&'static Info> {
    match name {
        "first" => Some(&first::INFO),
        "random" => Some(&random::INFO),
        _ => None,
    }
}

impl Policy for Baseline {
    fn info(&self) -> &'static Info {
        match self {
            Baseline::First(p) => p.info(),
            Baseline::Random(p) => p.info(),
        }
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        match self {
            Baseline::First(p) => p.reset(seed, seat),
            Baseline::Random(p) => p.reset(seed, seat),
        }
    }
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        match self {
            Baseline::First(q) => q.choose(v, p, cx),
            Baseline::Random(q) => q.choose(v, p, cx),
        }
    }
}
