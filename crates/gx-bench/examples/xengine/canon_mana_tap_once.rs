//! A payment plan taps each permanent once, and sacrifices it once (D-XPAR1;
//! CR 118.3, 601.2h, 602.2b).
//!
//! "Tap two untapped creatures you control: Add one mana" may tap a creature
//! that makes mana with `{T}` itself. The plan counts such a source as often as
//! its cost can be paid now, so a set could hold it and also the creatures it
//! needs. [`TapOnce`] looks for the best set that does not: where the best set
//! of `plan::best` taps a permanent twice, some source of the clash has to
//! go, and it tries each one left out in turn.
//!
//! The same holds for two sources that each sacrifice a creature. A creature
//! tapped for mana can still be sacrificed after it, so the two are counted
//! apart.

use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS};
use gx_prog::spell::{Ability, leg};
use gx_state::event::mana as unit;

use super::multi::{MAX_ALTS, Multi, Rank};

/// Most permanents one source's cost is read to choose from.
pub(super) const MAX_TAPPED: usize = 64;
/// Most sources with such a cost one window checks.
pub(super) const MAX_TAPPERS: usize = 4;
/// Most sets one window tries with a source left out.
pub(super) const MAX_TRIES: u32 = 256;

/// The permanents a cost could tap, by ref, ascending.
#[derive(Clone, Copy)]
pub(super) struct TapSet {
    refs: [u16; MAX_TAPPED],
    n: usize,
}

impl TapSet {
    pub(super) const EMPTY: Self = Self {
        refs: [0; MAX_TAPPED],
        n: 0,
    };

    pub(super) fn push(&mut self, r: u16) {
        if let Err(i) = self.refs[..self.n].binary_search(&r)
            && self.n < MAX_TAPPED
        {
            self.refs.copy_within(i..self.n, i + 1);
            self.refs[i] = r;
            self.n += 1;
        }
    }

    fn has(&self, r: u32) -> bool {
        self.refs[..self.n].iter().any(|&x| u32::from(x) == r)
    }
}

/// What the cost of a source taps, or with `gives` sacrifices.
#[derive(Clone, Copy)]
pub(super) struct Taken {
    pub(super) set: TapSet,
    pub(super) gives: bool,
}

impl Taken {
    pub(super) const EMPTY: Self = Self {
        set: TapSet::EMPTY,
        gives: false,
    };
}

/// A source that taps or sacrifices permanents as its cost.
#[derive(Clone, Copy)]
pub(super) struct Tapper {
    /// Its candidate.
    pub(super) at: usize,
    /// How many each of its alternatives takes.
    pub(super) taps: [u8; MAX_ALTS],
    /// The fewest any of them takes.
    pub(super) least: u8,
    pub(super) taken: Taken,
}

/// How many permanents one activation of `ab` taps or sacrifices as its cost.
pub(super) fn taken_by(ab: &Ability<'_>) -> u8 {
    let takes = |k| matches!(k, leg::TAP_UNTAPPED | leg::SACRIFICE | leg::SACRIFICE_OTHER);
    let legs = ab.costs.iter().filter(|l| takes(l.kind));
    legs.fold(0u8, |n, l| {
        n.saturating_add(u8::try_from(l.n.max(1)).unwrap_or(u8::MAX))
    })
}

/// The search for the best set of one combination of the multi sources.
pub(super) struct TapOnce<'a> {
    pub(super) pay: (&'a [u32; unit::CELLS], &'a [u8; 8], u128),
    pub(super) multi: &'a Multi,
    /// How many permanents each tapper taps in this combination.
    pub(super) need: [u8; MAX_TAPPERS],
    /// The set another combination already pays with: only a better one counts.
    pub(super) bound: Option<Rank>,
    pub(super) found: Option<(Rank, usize, [bool; MAX_CANDS])>,
    pub(super) tries: &'a mut u32,
}

impl TapOnce<'_> {
    /// Finds the best set of `cands`, which are left as they came.
    pub(super) fn run(&mut self, cands: &mut [PlanCand]) {
        let mut set = [false; MAX_CANDS];
        let (pool, pips, admit) = self.pay;
        let Some(k) = plan::best_admit(pool, pips, cands, admit, &mut set[..cands.len()]) else {
            return;
        };
        let rank = Rank::of(cands, &set);
        // A set with a source left out ranks no better.
        let best = self.found.as_ref().map(|f| &f.0).or(self.bound.as_ref());
        if best.is_some_and(|b| !rank.better_than(b)) {
            return;
        }
        let clash = self.clash(cands, &set);
        if clash == 0 {
            self.found = Some((rank, k, set));
            return;
        }
        for i in (0..cands.len()).filter(|i| clash & (1 << i) != 0) {
            if *self.tries == 0 {
                return;
            }
            *self.tries -= 1;
            let kept = core::mem::replace(&mut cands[i], PlanCand::EMPTY);
            self.run(cands);
            cands[i] = kept;
        }
    }

    /// The sources of `set` that cannot all pay, a bit each: the tappers and
    /// the permanents they need that are tapped for their own mana. 0 when every
    /// cost can be paid, each tapper taking the lowest refs left to it.
    fn clash(&self, cands: &[PlanCand], set: &[bool]) -> u32 {
        let mut gone = TapSet::EMPTY;
        let mut own = 0u32;
        for (i, c) in cands.iter().enumerate() {
            if set[i]
                && self.multi.taps_itself(i)
                && let Ok(r) = u16::try_from(c.key)
            {
                gone.push(r);
                own |= 1 << i;
            }
        }
        let mut given = TapSet::EMPTY;
        let mut tappers = 0u32;
        let mut short = false;
        for (t, &need) in self.multi.tappers.iter().flatten().zip(&self.need) {
            if need == 0 || !set[t.at] {
                continue;
            }
            tappers |= 1 << t.at;
            let mut left = need;
            let gone = if t.taken.gives { &mut given } else { &mut gone };
            for &r in &t.taken.set.refs[..t.taken.set.n] {
                if left > 0 && !gone.has(u32::from(r)) {
                    gone.push(r);
                    left -= 1;
                }
            }
            short |= left > 0;
        }
        if !short {
            return 0;
        }
        let wanted = |i: &usize| {
            let key = cands[*i].key;
            let all = self.multi.tappers.iter().flatten();
            all.filter(|t| set[t.at] && !t.taken.gives)
                .any(|t| t.taken.set.has(key))
        };
        (0..cands.len())
            .filter(|i| own & (1 << i) != 0)
            .filter(wanted)
            .fold(tappers, |m, i| m | 1 << i)
    }
}
