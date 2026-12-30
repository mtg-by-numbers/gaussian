//! `gx-core::control::combat::solver::once`: attackers that must be blocked by exactly one creature if
//! able (CR 509.1c). The first creature obeys the requirement and a second one takes that away again; no
//! flow has such a price. So where something else may draw a second creature to the attacker, the question
//! is asked twice ([`BlockProblem::menace_branches`]): with at most one creature there, and with any number
//! and the requirement not obeyed. The better answer is the maximum, as each holds for what it allows.

use super::{BlockProblem, MAX_SIDE};

/// How many such requirements each attacker has, and how many creatures block it.
#[derive(Clone)]
pub(super) struct Once {
    weight: [u8; MAX_SIDE],
    have: [u8; MAX_SIDE],
    any: bool,
}

impl Once {
    pub(super) const NONE: Self = Self {
        weight: [0; MAX_SIDE],
        have: [0; MAX_SIDE],
        any: false,
    };

    /// Attacker `j` has `n` of them, and `have` creatures block it.
    pub(super) fn push(&mut self, j: usize, n: u16, have: usize) {
        if let (Some(w), Some(h)) = (self.weight.get_mut(j), self.have.get_mut(j)) {
            (*w, *h) = (n as u8, have.min(2) as u8);
            self.any |= n != 0;
        }
    }

    /// The requirements of attacker `j` and how many creatures block it, one more with `extra`.
    fn at(&self, j: usize, extra: bool) -> (u8, u8) {
        let get = |of: &[u8; MAX_SIDE]| of.get(j).copied().unwrap_or(0);
        (get(&self.weight), get(&self.have) + u8::from(extra))
    }

    /// Whether attacker `j` has one that a block could obey or break.
    pub(super) fn asks(&self, j: usize) -> bool {
        let (w, have) = self.at(j, false);
        self.any && w != 0 && have < 2
    }

    /// What one more block of attacker `j` obeys, or breaks.
    pub(super) fn gain(&self, j: usize) -> i32 {
        // Engine point (CR 509.1c): wrong, a second creature doesn't break the requirement.
        let at_least = at_least_one();
        match self.at(j, false) {
            (w, 0) => i32::from(w),
            (w, 1) if !at_least => -i32::from(w),
            _ => 0,
        }
    }

    /// Of attacker `j` in one branch, where `more` creatures than one may block it or not: how many more may,
    /// with what the first of them obeys, or `None` for no limit; and what is lost for certain.
    pub(super) fn of(&self, j: usize, extra: bool, more: bool) -> (Option<(u16, i16)>, i32) {
        if !self.asks(j) {
            return (None, 0);
        }
        // Engine point (CR 509.1c): wrong, at least one creature is enough and more don't break it.
        if at_least_one() {
            return match self.at(j, extra) {
                (w, 0) => (Some((u16::MAX, i16::from(w))), 0),
                _ => (None, 0),
            };
        }
        match (more, self.at(j, extra)) {
            (false, (w, 0)) => (Some((1, i16::from(w))), 0),
            (false, (_, 1)) => (Some((0, 0)), 0),
            (true, (w, 1)) => (None, i32::from(w)),
            _ => (None, 0),
        }
    }

    /// What `more` blocks of attacker `j` obey or break in all, `extra` being made before them.
    #[cfg(test)]
    pub(super) fn after(&self, j: usize, extra: bool, more: u8) -> i32 {
        let (w, have) = self.at(j, extra);
        i32::from(w) * (i32::from(have + more == 1) - i32::from(have == 1))
    }

    /// One more creature blocks attacker `j`.
    #[cfg(test)]
    pub(super) fn blocked(&mut self, j: usize) {
        self.have[j] += 1;
    }
}

impl BlockProblem {
    /// Whether some attacker must be blocked by exactly one creature.
    pub(in crate::control::combat) const fn asks_for_one(&self) -> bool {
        self.once.any
    }

    /// Whether something may draw more creatures than one to attacker `j`, which one alone should block.
    pub(super) fn draws_more(
        &self,
        j: usize,
        skip_mask: u64,
        force: u64,
        extra_a: Option<usize>,
    ) -> bool {
        let owes = |of: &[u8; MAX_SIDE]| of.get(j).is_some_and(|&n| n != 0);
        let rew = |of: &[u16; MAX_SIDE]| of.get(j).is_some_and(|&n| n != 0);
        self.together.is_some()
            || owes(&self.a_owed_min)
            || rew(&self.att_rew_2)
            || (rew(&self.att_rew) && (extra_a == Some(j) || self.once.at(j, false).1 != 0))
            || self.by_some.about(j)
            || (0..self.nb)
                .filter(|&i| skip_mask >> i & 1 == 0)
                .filter(|&i| self.free.get(i).is_some_and(|m| m >> j & 1 != 0))
                .any(|i| {
                    force >> i & 1 != 0
                        || self.blk_req.get(i).is_some_and(|&n| n != 0)
                        || self.pair_lure(i, j) > 0
                })
    }
}

/// Engine point (CR 509.1c): wrong, at least one creature is enough and more don't break it.
fn at_least_one() -> bool {
    gx_state::mutant::on("blocked-by-at-least-one")
}
