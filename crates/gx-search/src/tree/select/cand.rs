//! The root's one random candidate (`Config::cand_random`, [`super::super::random`]):
//! kept in a child module of `select` so that file stays under the 750-line cap.

use gx_policy::Policy;

use super::Searcher;
use crate::sim::{Config, Root};
use crate::tree::key::Cands;
use crate::tree::macros::declaration;
use crate::tree::pay::Ask;
use crate::tree::random;

impl<P: Policy + Clone> Searcher<'_, P> {
    /// Draws the last root slot from the moves the cut left out, when
    /// `cfg.cand_random` is on and the root is not a declaration; the slot,
    /// or `None`. `at` is the cap and the base answer. A code the repeat
    /// guard bans is never drawn.
    pub(super) fn draw_random(
        &self,
        root: &Root<'_>,
        seed: u64,
        cfg: &Config,
        at: (usize, u16),
        rc: &mut Cands,
    ) -> Option<u8> {
        if !cfg.cand_random || declaration(&root.dec) {
            return None;
        }
        let seat = root.answerer();
        let ask = Ask {
            dec: &root.dec,
            searching: seat,
            codes: root.codes,
            base: at.1,
            cap: at.0,
            edge_state: cfg.edge_state,
        };
        let (hist, rk) = (&self.repeat[usize::from(seat)], &self.root_seen);
        let banned = |i: u16| {
            let code = root.codes.get(usize::from(i));
            rk.as_ref()
                .zip(code)
                .is_some_and(|(r, &k)| r.banned(hist, k))
        };
        random::draw(&self.world.g, &ask, rc, seed, banned)
    }
}
