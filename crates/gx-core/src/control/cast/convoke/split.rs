//! `gx-core::control::cast::convoke::split`: which pips the permanents just tapped to pay stand
//! for, when they can stand for more than one set of them (CR 601.2h, 702.51a, 702.126a).
//!
//! The pick list asks which permanents to tap, not what each pays, so the engine answers that
//! for the caster. One creature of two colours can pay either; the pool, the sources still
//! untapped and the creatures not yet tapped have to pay the rest. The first matching, the one
//! with the most coloured pips, stands for as long as its rest can be paid now or later: the
//! caster may still make mana for it before paying (CR 601.2g comes before 601.2h), so mana that
//! would pay beside another assignment now is no reason to change it. It cannot be paid when the
//! payment judge ([`crate::judge`]) says no, or does not know and the window's own supply does
//! not pay it either (`pay::open`'s test). Only then [`choose`] takes another: one whose rest the
//! pool pays, else one the judge says yes to, else one the supply pays, and else the first again.
//!
//! Both read the permanents as they are. When a replacement effect still asks about a tap
//! (CR 614.1, 118.11), the staged ones are neither tapped nor recorded as spent, and whether they
//! will be tapped is not known. Both may then count one of them once more: as a creature that
//! helps, for its own mana, or given up for mana. That can only make a rest look payable, so the
//! first matching is kept where it would have been left, and no payment is lost by it.
//!
//! Cost: nothing past one mask when the tapped permanents pay one way only (improvise always).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#payment-order-6012h).

use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::mana::CELLS;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::question::{self, Change};
use super::super::super::{Ctx, FrameRef, GameStore, StepError, activate, admit, pay};
use super::assign::assign_pips;
use crate::judge::{Answer, Yield};
use crate::mana;

/// Assignments looked at, and those besides the first that the judge is asked about.
const TRIES: u16 = 512;
const ASKS: usize = 32;

/// The ways the tapped permanents can be given pips of `plan`: how many of each kind they pay
/// together.
pub(super) struct Splits<'a> {
    plan: &'a Pips,
    /// The pips each permanent may pay.
    a: &'a [u8],
    /// The kinds, generic aside, that both `plan` has and a permanent may pay.
    kinds: u8,
    at: Option<Pips>,
    tries: u16,
}

impl<'a> Splits<'a> {
    pub(super) fn new(plan: &'a Pips, a: &'a [u8]) -> Self {
        let any = a.iter().fold(0, |m, &x| m | x);
        let mut kinds = 0u8;
        for (k, &p) in plan.iter().enumerate().take(GENERIC) {
            kinds |= u8::from(p != 0 && any & (1 << k) != 0) << k;
        }
        let at = Some([0; 8]);
        Self {
            plan,
            a,
            kinds,
            at,
            tries: 0,
        }
    }

    /// Whether [`TRIES`] is enough for every way.
    pub(super) fn whole(&self) -> bool {
        let kinds = self.plan.iter().take(GENERIC).enumerate();
        let ways = kinds.filter(|&(k, _)| self.kinds & (1 << k) != 0);
        let ways = ways.map(|(_, &n)| u32::from(n) + 1);
        ways.fold(1, u32::saturating_mul) <= u32::from(TRIES)
    }

    /// The count after `d`, kind by kind; `None` past the last.
    fn after(&self, mut d: Pips) -> Option<Pips> {
        for k in (0..GENERIC).filter(|&k| self.kinds & (1 << k) != 0) {
            let (n, &max) = (d.get_mut(k)?, self.plan.get(k)?);
            if *n < max {
                *n += 1;
                return Some(d);
            }
            *n = 0;
        }
        None
    }
}

impl Iterator for Splits<'_> {
    type Item = Pips;

    fn next(&mut self) -> Option<Pips> {
        while let Some(mut d) = self.at.filter(|_| self.tries < TRIES) {
            self.tries += 1;
            self.at = self.after(d);
            let typed: usize = d.iter().map(|&n| usize::from(n)).sum();
            let rest = self.a.len().checked_sub(typed);
            let Some(g) = rest.and_then(|g| u8::try_from(g).ok()) else {
                continue;
            };
            if g > self.plan[GENERIC] {
                continue;
            }
            d[GENERIC] = g;
            if assign_pips(&d, self.a).is_some() {
                return Some(d);
            }
        }
        None
    }
}

/// `plan` less what `paid` pays of it.
pub(super) fn less(plan: &Pips, paid: &Pips) -> Pips {
    let mut t = *plan;
    for (x, &d) in t.iter_mut().zip(paid) {
        *x = x.saturating_sub(d);
    }
    t
}

/// The pips of `plan` (frame `f`'s) that the first `a.len()` staged permanents, tapped to pay
/// and able to pay the kinds `a`, stand for: `first`, the matching that takes the most coloured
/// pips, unless its rest cannot be paid (module doc).
pub(super) fn choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (plan, a): (&Pips, &[u8]),
    first: Pips,
) -> Result<Pips, StepError> {
    let others = || Splits::new(plan, a).filter(move |d| *d != first);
    // Engine point (wrong): what the pool and the other sources pay is not looked at.
    if others().next().is_none() || gx_state::mutant::on("tap-pay-pips-without-the-rest") {
        return Ok(first);
    }
    let seat = pay::payer(cx, f);
    let (pool, spend) = (mana::pool(cx.g, seat), admit::admit(cx, f)?);
    let now = |d: &Pips| mana::plan(&pool, &less(plan, d), spend).is_some();
    // Engine point (wrong): what the pool pays now goes before what the first could still be.
    let eager = gx_state::mutant::on("tap-pay-pips-for-the-pool-first");
    if now(&first) {
        return Ok(first);
    }
    if eager && let Some(d) = others().find(now) {
        return Ok(d);
    }
    let asked = question::window(cx, f, Yield::default()).ok();
    // What is staged may not be tapped in the end, and the question may count it once more.
    let staged = super::pull_tap_repl(cx)?;
    let judged = |d: &Pips| {
        let c = Change {
            total: Some(less(plan, d)),
            ..Change::default()
        };
        let a = asked.as_ref()?;
        Some(match staged {
            true => a.partial().says(&c),
            false => a.says(&c),
        })
    };
    let of_first = judged(&first);
    if of_first == Some(Answer::Yes) {
        return Ok(first);
    }
    let bar = pay::bar(cx, f)?;
    let mut s = mana::Supply::of([0; CELLS]);
    activate::try_potential_into_bar(cx, seat, &bar, &mut s)?;
    let only = super::frame_units(cx, f, seat, spend, &mut s)?;
    let later = |d: &Pips| {
        let mut t = less(plan, d);
        t[GENERIC] = t[GENERIC].saturating_sub(only);
        mana::pays(&s, &t, spend)
    };
    let yes = |d: &Pips| judged(d) == Some(Answer::Yes);
    // Not known: a way that surely pays goes before one the supply only counts. Engine point
    // (wrong): the supply's count will do.
    if matches!(of_first, Some(Answer::Unknown(_)))
        && !gx_state::mutant::on("tap-pay-pips-kept-in-doubt")
        && let Some(d) = others().take(ASKS).find(|d| now(d) || yes(d))
    {
        return Ok(d);
    }
    if of_first != Some(Answer::No) && later(&first) {
        return Ok(first);
    }
    let other = others().find(now);
    let other = other.or_else(|| others().take(ASKS).find(yes));
    Ok(other.or_else(|| others().find(later)).unwrap_or(first))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Different ways, each once.
    struct Ways([Pips; 64], usize);

    impl Ways {
        fn all(&self) -> &[Pips] {
            &self.0[..self.1]
        }
        fn add(&mut self, d: Pips) {
            if !self.all().contains(&d) {
                self.0[self.1] = d;
                self.1 += 1;
            }
        }
    }

    /// Every way to give each permanent a pip it may pay within `plan`, by hand.
    fn by_hand(plan: &Pips, a: &[u8], at: Pips, out: &mut Ways) {
        let Some((&can, rest)) = a.split_first() else {
            return out.add(at);
        };
        for k in (0..8).filter(|&k| can & (1 << k) != 0 && at[k] < plan[k]) {
            let mut next = at;
            next[k] += 1;
            by_hand(plan, rest, next, out);
        }
    }

    /// CR 702.51a: the ways looked at are all there are, each once, the first matching among them.
    #[test]
    fn every_way_is_looked_at_once() {
        const G: u8 = 1 << GENERIC;
        let able = [
            G | 1,
            G | 1 << 4,
            G | 1 | 1 << 4,
            G | 0x1f,
            G,
            1 << 1 | 1 << 2,
        ];
        for plan in [
            [2, 0, 0, 0, 1, 0, 0, 0],
            [1, 0, 0, 0, 1, 0, 0, 2],
            [1, 1, 1, 1, 1, 1, 0, 1],
            [0, 0, 0, 0, 0, 0, 0, 3],
        ] {
            for code in 0..able.len().pow(3) {
                let pick = |n: usize| able[code / able.len().pow(n as u32) % able.len()];
                let all = [pick(0), pick(1), pick(2)];
                for a in [&all[..1], &all[..2], &all[..]] {
                    let mut want = Ways([[0; 8]; 64], 0);
                    by_hand(&plan, a, [0; 8], &mut want);
                    let got = || Splits::new(&plan, a);
                    if let Some(first) = assign_pips(&plan, a) {
                        assert!(got().any(|d| d == first), "{plan:?} {a:?} {first:?}");
                    }
                    assert!(
                        want.all().iter().all(|w| got().any(|d| d == *w)),
                        "{plan:?} {a:?}"
                    );
                    assert_eq!(got().count(), want.1, "{plan:?} {a:?}");
                }
            }
        }
    }
}
