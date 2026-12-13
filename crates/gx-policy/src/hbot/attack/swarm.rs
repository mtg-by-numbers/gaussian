//! The AR9 swarm rule and its ordering helpers, split out of [`super`]
//! (`attack.rs`). Design: `docs/hld/00-overview.md` (module map row `gx-policy`).

use gx_encode::SeatView;
use gx_encode::view::MAX_SEATS;
use gx_state::zone::status;

use super::{Forced, GROUPS, PAIRS, Plan, Taken};
use crate::hbot::board::Board;
use crate::hbot::combat;

impl Plan {
    /// AR9: per defender, in the order the pairs list it, the smallest set by
    /// power descending whose damage reaches its life after it blocks the k
    /// biggest attackers with its k untapped creatures.
    pub(super) fn swarm(&self, v: &SeatView<'_>, b: &Board) -> Forced {
        let mut forced: Forced = [None; GROUPS];
        let mut taken: Taken = [false; GROUPS];
        let (order, n) = self.defenders();
        for &def in &order[..n] {
            self.swarm_one(v, b, def, &mut forced, &mut taken);
        }
        forced
    }

    /// The defenders, in first-seen pair order.
    pub(super) fn defenders(&self) -> ([u8; MAX_SEATS], usize) {
        let mut order = [0u8; MAX_SEATS];
        let mut n = 0usize;
        for opt in &self.opts[..self.n_opts] {
            if !order[..n].contains(&opt.def) && n < MAX_SEATS {
                order[n] = opt.def;
                n += 1;
            }
        }
        (order, n)
    }

    /// AR9 for one defender: force its prefix and mark its groups taken, so a
    /// later defender cannot reuse them.
    pub(super) fn swarm_one(
        &self,
        v: &SeatView<'_>,
        b: &Board,
        def: u8,
        forced: &mut Forced,
        taken: &mut Taken,
    ) {
        let life = v.seat_facts(def).life;
        if life <= 0 {
            return;
        }
        let (list, n_list) = self.ordered(def);
        let k = b.cre[..b.n_cre]
            .iter()
            .filter(|c| {
                c.controller == def && c.status & (status::TAPPED | status::PHASED_OUT) == 0
            })
            .count();
        let mut prefix = [0u16; PAIRS];
        let mut n_prefix = 0usize;
        let (mut out, mut through) = (0usize, 0i64);
        for &pair in &list[..n_list] {
            let at = self.opts[usize::from(pair)].at;
            let Some(gi) = self.atts[..self.n_atts].iter().position(|g| g.at == at) else {
                continue;
            };
            let g = self.atts[gi];
            if combat::power(&g.cre) <= 0 {
                break;
            }
            if taken[gi] || g.clock {
                continue;
            }
            prefix[n_prefix] = pair;
            n_prefix += 1;
            out += 1;
            if out > k {
                through += i64::from(combat::power(&g.cre));
                if through >= i64::from(life) {
                    for &pair in &prefix[..n_prefix] {
                        let at = self.opts[usize::from(pair)].at;
                        if let Some(j) = self.atts[..self.n_atts].iter().position(|g| g.at == at) {
                            forced[j] = Some(pair);
                            taken[j] = true;
                        }
                    }
                    return;
                }
            }
        }
    }

    /// The defender's pairs, power descending then attacker position
    /// ascending (a stable insertion sort over the declaration's list).
    pub(super) fn ordered(&self, def: u8) -> ([u16; PAIRS], usize) {
        let mut list = [0u16; PAIRS];
        let mut n = 0usize;
        for (i, opt) in self.opts[..self.n_opts].iter().enumerate() {
            if opt.def == def && n < PAIRS {
                list[n] = i as u16;
                n += 1;
            }
        }
        for i in 1..n {
            let mut j = i;
            while j > 0 {
                let (x, y) = (list[j - 1], list[j]);
                let (xa, ya) = (self.opts[usize::from(x)].at, self.opts[usize::from(y)].at);
                let (xp, yp) = (self.power_at(xa), self.power_at(ya));
                if xp > yp || (xp == yp && xa <= ya) {
                    break;
                }
                list.swap(j - 1, j);
                j -= 1;
            }
        }
        (list, n)
    }

    /// The power the pair's attacker deals, 0 when its census row is gone.
    pub(super) fn power_at(&self, at: u16) -> i32 {
        self.atts[..self.n_atts]
            .iter()
            .find(|g| g.at == at)
            .map_or(0, |g| combat::power(&g.cre))
    }
}
