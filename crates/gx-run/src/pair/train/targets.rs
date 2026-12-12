//! The training targets read off a search's root (`Outcome`), moved out of
//! the parent module unchanged.

use gx_log::train::Cand;
use gx_search::sim::leaf::POT;
use gx_search::tree::Outcome;

use super::{Asked, Trainer};

impl Trainer {
    pub(super) fn view_targets(
        &self,
        acting: bool,
        asked: &Asked<'_>,
        root: Option<&Outcome>,
    ) -> (u16, Vec<Cand>, Vec<i64>, bool) {
        let seats = usize::from(self.h.seats);
        match (acting, root) {
            (true, Some(o)) => {
                let (cands, value, gated) = self.root_targets(o);
                (o.choice, cands, value, gated)
            }
            (true, None) => (asked.choice, Vec::new(), vec![0; seats], false),
            (false, _) => (0, Vec::new(), vec![0; seats], false),
        }
    }

    /// Root candidates, backed-up root values, and whether policy was gated.
    pub(super) fn root_targets(&self, o: &Outcome) -> (Vec<Cand>, Vec<i64>, bool) {
        let n = usize::from(o.root_n);
        let visits: i64 = (0..n).map(|i| i64::from(o.root_visits[i])).sum();
        let value: Vec<i64> = o.root_value[..usize::from(self.h.seats)]
            .iter()
            .map(|v| v / visits.max(1))
            .collect();
        let gated = o.sims < self.pol_min_sims;
        let cands = if gated {
            Vec::new()
        } else {
            let uniform = (POT / n.max(1) as i64) as u32;
            (0..n)
                .map(|i| Cand {
                    option: o.root_codes[i],
                    visits: o.root_visits[i],
                    prior: if o.root_prior[i] != 0 {
                        o.root_prior[i]
                    } else {
                        uniform
                    },
                    q: o.root_q[i],
                })
                .collect()
        };
        (cands, value, gated)
    }

    /// The index in `cands` of the root's random candidate (`Outcome::root_random`),
    /// for the acting seat's sample of a recording that marks; `None` when nothing
    /// was drawn or the candidates were gated away.
    pub(super) fn random_of(
        &self,
        acting: bool,
        root: Option<&Outcome>,
        cands: &[Cand],
    ) -> Option<u16> {
        let i = u16::from(root.filter(|_| acting && self.marks)?.root_random?);
        (usize::from(i) < cands.len()).then_some(i)
    }
}
