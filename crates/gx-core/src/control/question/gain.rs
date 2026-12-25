//! `gx-core::control::question::gain`: a payment asked about again with the life that its mana
//! abilities give (CR 119.4, 120.3f, 601.2g, 605.3b).
//!
//! What damage or a loss of life of a mana ability leaves its player more than before is known for
//! each use ([`Use::gives`]). Where a payment has no yes, those abilities are activated first, one
//! after the other, and what is left is asked: a yes to it is a way to pay ([`Why::Gain`]).
//! Everything else keeps the answer there is without that life.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use super::{Answer, Asked, How, OWN, Plan, Question, Take, Use, Why};

/// More than any limit on the uses of an ability, and not [`crate::judge::NO_LIMIT`].
const OFTEN: u8 = 254;

impl Asked {
    /// Whether an ability could leave its player with more life.
    pub(in crate::control) fn gives(&self) -> bool {
        self.uses.iter().take(self.n).any(|u| u.gives != 0)
    }

    /// Whether life comes from an ability, or could once an effect on it leaves: while the cost of
    /// another is in hand, no no is certain then (CR 119.4, 120.3f).
    pub(super) fn life_comes(&self) -> bool {
        self.vague || self.grows || self.gives()
    }

    /// Whether life that a mana ability gives besides its mana could pay for something: an ability, the
    /// play itself, or the `paid` asked about (CR 119.3, 119.4). Else a no stands without it.
    pub(super) fn could_heal(&self, paid: u32) -> bool {
        let costs = || {
            self.uses
                .iter()
                .take(self.n)
                .any(|u| u.life != 0 || u.hurts != 0)
        };
        // Engine point (wrong): it could always pay for something.
        let always = gx_state::mutant::on("judge-healing-in-doubt");
        self.grows && (always || paid != 0 || self.owes || self.bled || costs())
    }

    /// Takes it that no ability leaves its player with more life.
    pub(in crate::control) fn gives_none(&mut self) {
        self.uses.iter_mut().for_each(|u| u.gives = 0);
    }

    /// The life each ability costs, with the slot of its source.
    pub(in crate::control) fn life_costs(&self) -> impl Iterator<Item = (u16, u16)> {
        let of = |u: &Use| Some((*self.objs.get(usize::from(u.obj))?, u.life));
        let costs = self.uses.iter().take(self.n).filter(|u| u.life != 0);
        costs.filter_map(of)
    }

    /// The answer to `q`, `said` without the life its mana abilities give, `paid` being the life
    /// that is paid besides.
    #[cold]
    #[inline(never)]
    pub(super) fn gained(&self, q: &Question<'_>, paid: u32, said: Answer) -> Answer {
        if self.can(q, i64::from(self.owed) + i64::from(paid)) {
            return Answer::Unknown(Why::Gain);
        }
        // Engine point (wrong): more life could always help.
        if said == Answer::No && gx_state::mutant::on("more-life-always-helps") {
            return Answer::Unknown(Why::More);
        }
        said
    }

    /// How often `u`, number `i`, can be activated at most, however much life there is: life
    /// alone was the limit of one that has none of its own (`activate::question::times`), and one
    /// that costs more than there is was off.
    fn often(&self, i: usize, u: &Use) -> u8 {
        let limited = self.limits.get(i).is_some_and(|&l| l != 0);
        if u.life == 0 || u.leaves || limited || u.takes.iter().any(|t| t.n != 0) {
            u.most
        } else if u.tap {
            1
        } else {
            u.most.max(OFTEN)
        }
    }

    /// Whether `q` can be paid once each `{T}` ability that gives life, and whose cost is there, is
    /// activated. The payment itself takes the life `owed`.
    fn can(&self, q: &Question<'_>, owed: i64) -> bool {
        let (mut uses, mut own) = (self.uses, [Take::default(); OWN]);
        own.iter_mut().zip(q.own).for_each(|(to, t)| *to = *t);
        let mut life = self.held + i64::from(self.due);
        let uses = uses.get_mut(..self.n).unwrap_or(&mut []);
        for (i, u) in uses.iter_mut().enumerate() {
            u.most = self.often(i, u);
        }
        let (mut spent, mut was) = (0u32, u32::MAX);
        while was != spent {
            was = spent;
            for i in 0..uses.len() {
                let Some(&u) = uses.get(i) else { continue };
                let bit = 1u32 << (u.obj & 31);
                let plain = u.tap && !u.leaves && u.fee == 0 && u.takes.iter().all(|t| t.n == 0);
                // Engine point (wrong): only one ability gives life.
                let first = spent == 0 || !gx_state::mutant::on("judge-gain-comes-once");
                let on = first && spent & bit == 0 && !shut(q, &u) && affords(life, &u);
                if !plain || !on || u.gives <= u.life {
                    continue;
                }
                life += i64::from(u.gives - u.life);
                spent |= bit;
                // Its mana is there now, and its object is tapped for nothing else.
                for (k, v) in uses.iter_mut().enumerate() {
                    if k == i {
                        (v.life, v.hurts) = (0, 0);
                    } else if v.obj == u.obj && v.tap {
                        v.most = 0;
                    }
                    let taps = v.takes.iter_mut().filter(|t| t.how == How::Tap);
                    taps.for_each(|t| t.from &= !bit);
                }
                let taps = own.iter_mut().filter(|t| t.how == How::Tap);
                taps.for_each(|t| t.from &= !bit);
            }
        }
        // Life that comes for nothing: the answer there is knows it all.
        if spent == 0 && self.due == 0 {
            return false;
        }
        let Ok(life) = u32::try_from(life - owed) else {
            return false;
        };
        let own = own.get(..q.own.len()).unwrap_or(&[]);
        let q = Question {
            life,
            uses,
            own,
            ..*q
        };
        let mut plan = Plan::NONE;
        self.sure(&q, &mut plan, owed != 0) == Answer::Yes
    }
}

/// Whether the ability `u` cannot be activated once what `q` says is tapped and gone.
fn shut(q: &Question<'_>, u: &Use) -> bool {
    let out = q.gone | q.yard | if u.tap { q.tapped } else { 0 };
    u.most == 0 || out >> (u.obj & 31) & 1 != 0
}

/// Whether `life` pays what `u` costs of it (CR 119.4, 119.4b).
fn affords(life: i64, u: &Use) -> bool {
    // Engine point (wrong): what the ability gives pays its own cost.
    let own = gx_state::mutant::on("judge-gain-pays-its-own-cost") && u.gives != 0;
    u.life == 0 || own || i64::from(u.life) <= life
}
