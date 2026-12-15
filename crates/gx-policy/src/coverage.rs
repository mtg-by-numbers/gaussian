//! The `coverage` baseline: `fixed-commander`, except that at a mode, an
//! option or a "may" it sometimes takes another answer, so a run reaches
//! every branch of a card (not a policy to win with).
//!
//! Design: `docs/hld/26-policies.md` (baselines) and `docs/hld/00-overview.md`
//! (module map row `gx-policy`).
//!
//! # The spec
//!
//! [`Coverage`] asks [`Fixed::commander`] first. At a `Choose` decision whose
//! topic is [`Topic::Announce`] (a mode, an X, a kicker count or a gift,
//! CR 601.2b, 700.2a, 702.33a) or [`Topic::YesNo`] (an optional action or cost,
//! CR 118.8, 609.3, 702.33a) with at least two listed codes, a
//! one [`draw`] with the `coverage` tag over `SHARE * (n - 1)` values leaves
//! the default answer one time in [`SHARE`], for a uniform pick among the
//! other `n - 1` codes. Every other decision,
//! and the other `SHARE - 1` of these, is `fixed-commander`'s answer, so a
//! mana window, a target and a priority are played as before.
//!
//! The answer is a function of `(cx.seed, cx.seat, cx.ordinal)` and the list,
//! like `random`'s, and the policy keeps `fixed-commander`'s memory only.
//! A run takes it as a `[[seat]]` with `policy = "coverage"` (the soak and
//! the ledger run read a run file's seats).

use gx_core::control::step::id as stepid;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::{class, class_of};
use gx_encode::{Pending, SeatView};

use crate::draw::draw;
use crate::fixed::Fixed;
use crate::seed::tag;
use crate::{Ctx, Info, Policy, Tier};

/// Activations the policy adds in one precombat main phase at most.
pub const PRE_COMBAT: u32 = 2;

/// One in `SHARE` of the options and modes leaves the default answer.
pub const SHARE: u32 = 2;

/// `coverage`'s description.
pub static INFO: Info = Info {
    name: "coverage",
    tier: Tier::Baseline,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: core::mem::size_of::<Coverage>() as u16,
};

/// `fixed-commander` that sometimes takes the other mode or option.
#[derive(Clone, Copy, Debug)]
pub struct Coverage {
    base: Fixed,
    /// The turn and the precombat activations the policy added in it.
    pre: (u32, u32),
}

impl Coverage {
    /// A fresh policy.
    pub const fn new() -> Self {
        Coverage {
            base: Fixed::commander(),
            pre: (u32::MAX, 0),
        }
    }
}

impl Default for Coverage {
    fn default() -> Self {
        Self::new()
    }
}

/// The index to answer in place of `default` among `n` codes, or `default`:
/// one draw over `SHARE * (n - 1)` values, the first `n - 1` of which name
/// one of the other codes (so one time in `SHARE` it leaves the default).
pub fn depart(cx: &Ctx, n: usize, default: u16) -> u16 {
    let n = u32::try_from(n).unwrap_or(u32::MAX);
    if n < 2 {
        return default;
    }
    let k = draw(cx, tag::COVERAGE, SHARE.saturating_mul(n - 1));
    if k >= n - 1 {
        return default;
    }
    let other = if k >= u32::from(default) { k + 1 } else { k };
    other as u16
}

/// The listed activation to take in the precombat main phase in place of a
/// pass among `n`, or `None` to pass: one draw over `SHARE * n` values, the
/// first `n` of which name an activation. A vehicle crewed here is a creature
/// when attackers are declared (CR 702.122a, 508.1a); `fixed-commander`
/// activates only after combat, where the crew's effect ends with the turn.
pub fn precombat(cx: &Ctx, n: usize) -> Option<usize> {
    let n = u32::try_from(n).unwrap_or(u32::MAX);
    if n == 0 {
        return None;
    }
    let k = draw(cx, tag::COVERAGE, SHARE.saturating_mul(n));
    (k < n).then_some(k as usize)
}

/// The index of the `k`th pick when a permanent or card is chosen from `n`
/// (no `done` listed): uniform, so a casualty or gift sacrifice, a discard or
/// a crew tap reaches every candidate and not the first listed
/// (CR 702.153a, 702.174a, 701.9).
pub fn pick(cx: &Ctx, n: usize) -> usize {
    let n = u32::try_from(n).unwrap_or(u32::MAX);
    draw(cx, tag::COVERAGE, n) as usize
}

impl Policy for Coverage {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.pre = (u32::MAX, 0);
        self.base.reset(seed, seat);
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        let i = self.base.choose(v, p, cx);
        if p.kind == DecisionKind::Priority
            && v.active() == 0
            && v.stack_len() == 0
            && v.step() == stepid::MAIN1
            && p.codes
                .get(usize::from(i))
                .is_some_and(|&c| class_of(c) == class::PASS)
        {
            let t = v.turn();
            if self.pre.0 != t {
                self.pre = (t, 0);
            }
            let n = p
                .codes
                .iter()
                .filter(|&&c| class_of(c) == class::ACTIVATE)
                .count();
            if self.pre.1 < PRE_COMBAT
                && let Some(k) = precombat(cx, n)
                && let Some(at) = p
                    .codes
                    .iter()
                    .enumerate()
                    .filter(|&(_, &c)| class_of(c) == class::ACTIVATE)
                    .nth(k)
                    .map(|(at, _)| at)
            {
                self.pre.1 += 1;
                return at as u16;
            }
            return i;
        }
        // A permanent or card pick lists no `done` (a casualty or gift
        // sacrifice, a discard, a crew tap): `fixed-commander` takes the
        // first listed, so draw one.
        if p.kind == DecisionKind::Choose
            && matches!(p.topic, Topic::Permanent | Topic::Hand)
            && p.codes.len() > 1
            && !p
                .codes
                .iter()
                .any(|&c| class_of(c) == class::DONE || class_of(c) == class::MANA)
            && p.codes.iter().all(|&c| class_of(c) == class::CHOOSE)
        {
            return pick(cx, p.codes.len()) as u16;
        }
        let optional =
            p.kind == DecisionKind::Choose && matches!(p.topic, Topic::Announce | Topic::YesNo);
        if optional {
            depart(cx, p.codes.len(), i)
        } else {
            i
        }
    }
}
