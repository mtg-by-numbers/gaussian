//! `gx-scenario::run::engine::observe::amounts`: `offered amount LO..HI`,
//! `offered amount N` and `not-offered amount N`, the numbers the pending
//! amount choice lists (16-scenarios.md, "Grammar"): a combat damage
//! division's bounds (CR 510.1c, 702.19b) or another amount picked as a
//! `CHOOSE | n` entry. It never writes the run's state.

use super::super::{Game, Layout};
use super::{broken, check};
use crate::dsl::Arg;
use crate::run::Observed;
use gx_core::legal::{arg_of, class, class_of, code};

impl<G: Layout> Game<G> {
    /// `rest` is `[LO, HI]` (the listed amounts are exactly `LO` to `HI`) or
    /// `[N]` (whether `N` is listed, as `want` says). Each amount is read
    /// through `listed`, so a wrong engine's read of the list counts.
    pub(super) fn amounts_offered(&mut self, want: bool, rest: &[Arg]) -> Observed {
        let int = |a: &Arg| match a {
            Arg::Int(i) => u32::try_from(*i).ok(),
            _ => None,
        };
        let (lo, hi, exact) = match rest {
            [n] => match int(n) {
                Some(n) => (n, n, false),
                None => return Observed::Broken(format!("offered amount {n:?}")),
            },
            [lo, hi] => match (int(lo), int(hi)) {
                (Some(lo), Some(hi)) => (lo, hi, true),
                _ => return Observed::Broken(format!("offered amount {rest:?}")),
            },
            _ => return Observed::Broken(format!("offered amount {rest:?}")),
        };
        let got = match self.amounts_listed(lo, hi) {
            Ok(v) => v,
            Err(e) => return broken("offered amount", e),
        };
        if !exact {
            let has = got.contains(&lo);
            return check(
                has == want,
                format!("offered {has}, amounts {}", shown(&got)),
            );
        }
        let holds = got.len() as u64 == u64::from(hi - lo) + 1
            && got.first() == Some(&lo)
            && got.last() == Some(&hi);
        check(holds, format!("amounts {}", shown(&got)))
    }

    /// The amounts the pending decision lists, ascending: each `CHOOSE | n`
    /// of its legal list, and each `n` from `lo` to `hi`, kept when
    /// `listed` holds it. No decision lists none.
    fn amounts_listed(&mut self, lo: u32, hi: u32) -> Result<Vec<u32>, crate::run::Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(Vec::new());
        };
        let mut ns: Vec<u32> = self
            .legal_codes(&dec)?
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .map(arg_of)
            .chain(lo..=hi)
            .collect();
        ns.sort_unstable();
        ns.dedup();
        let mut out = Vec::with_capacity(ns.len());
        for n in ns {
            if self.listed(code(class::CHOOSE, n))? {
                out.push(n);
            }
        }
        Ok(out)
    }
}

/// Listed amounts for a report: `none`, `LO..HI` when they run without a
/// gap, else each of them.
fn shown(ns: &[u32]) -> String {
    match (ns.first(), ns.last()) {
        (None, _) | (_, None) => "none".into(),
        (Some(&a), Some(&b)) if u64::from(b - a) + 1 == ns.len() as u64 => format!("{a}..{b}"),
        _ => ns.iter().map(u32::to_string).collect::<Vec<_>>().join(" "),
    }
}
