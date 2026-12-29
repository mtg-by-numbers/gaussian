//! `gx-core::control::cast::costmods::taxed::number`: a word whose number of targets the announced
//! X sets, "X target ..." (CR 107.3a, 601.2c), and the costs its targets add (CR 601.2f, 601.2h).
//!
//! The word needs X targets, so what they add is at least the sum of the X that add the least. An
//! effect about the spell applies once however many targets it reads ("one or more", CR 601.2f):
//! the least is looked for once for each set of these effects, with the targets that bring no
//! other. One of these sums is what the best choice adds, and no choice adds less than each.
//!
//! - [`least`]: those sums, for the listing and for the X to offer (`whole`).
//! - [`refused`]: the picks left out at a target decision of a run word (`cast::run`), since they
//!   and the least that the picks after them add cannot be paid.
//!
//! Not told, so that nothing is hidden: a target that adds a coloured cost, or one that can make
//! the spell cost less.
//!
//! Cost: one program flag when no card has a cost modifier. Past that each object is read once for a
//! decision ([`Crowd`]), and the sums are made from the kinds of objects there are.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use gx_prog::spell::{GENERIC, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::super::candidates::candidates;
use super::super::super::run::Run;
use super::super::super::targets_run;
use super::super::targeting::{Delta, Hits};
use super::super::{Active, MAX_ACTIVE};
use super::{Place, Set, refused_of};
use crate::control::activate::bits;
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// The most effects that apply once whose sets are looked at one by one.
const ONCE: usize = 3;

/// The generic mana one target adds, told apart below this.
const PRICES: usize = 32;

/// What the targets still needed add at the least, once for each set of the effects that apply once.
#[derive(Clone, Copy)]
pub(super) struct Sums([Option<Delta>; 1 << ONCE]);

impl Sums {
    /// Of no target.
    pub(super) const NOTHING: Self = {
        let mut out = [None; 1 << ONCE];
        out[0] = Some(Delta::NONE);
        Self(out)
    };

    /// Leaves out each sum that is no less than another: what cannot be paid for that one cannot be
    /// for it.
    fn lowest(&mut self) {
        let all = self.0;
        for (k, sum) in self.0.iter_mut().enumerate() {
            // Of equal ones the first stays.
            let less = |(i, d): (usize, &Delta)| {
                sum.is_some_and(|s| d.within(&s) && (i < k || i > k && !s.within(d)))
            };
            let mut others = all.iter().enumerate();
            if others.any(|(i, d)| d.as_ref().is_some_and(|d| less((i, d)))) {
                *sum = None;
            }
        }
    }

    pub(super) fn each(&self) -> impl Iterator<Item = &Delta> {
        self.0.iter().flatten()
    }
}

/// Whether a word that needs X targets starts at place `i`, where all of it is asked about. `counts`
/// and `up_to` are the masks of the spell (`Program::target_counts`, `up_to_targets`).
pub(super) fn starts(counts: u16, up_to: u16, i: usize) -> bool {
    sets(counts, i) && !super::super::super::candidates::upto::continues(up_to, i)
}

/// Whether X says how many targets the word of place `i` needs, no fewer.
pub(super) fn sets(counts: u16, i: usize) -> bool {
    i < 8 && counts >> (8 + i) & 1 != 0
}

/// The targets one word can still take.
#[derive(Clone, Copy)]
pub(super) struct Pool<'a> {
    pub objects: &'a Set,
    /// How many players: they add nothing.
    pub free: u32,
    /// An object the word cannot take.
    pub not: Option<u32>,
    /// The targets chosen, which add nothing more (CR 601.2f).
    pub others: &'a [u32],
}

/// The most kinds of targets, told apart by their hits.
const KINDS: usize = 16;

/// The targets of a [`Pool`], counted by the hits each gives: each object is read once, however
/// many sums are asked for.
pub(super) struct Crowd {
    /// How many add nothing whatever the cost has.
    free: usize,
    kinds: [(Hits, usize); KINDS],
    /// Whether there are more kinds than that: then nothing is told.
    more: bool,
}

impl Crowd {
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        active: &Active,
        pool: &Pool<'_>,
    ) -> Result<Self, StepError> {
        let mut out = Self {
            free: pool.free as usize,
            kinds: [([0; MAX_ACTIVE], 0); KINDS],
            more: false,
        };
        for slot in bits(pool.objects) {
            let Some(s) = cx.g.regions().slots.get(usize::from(slot)) else {
                continue;
            };
            let v = ObjRef {
                slot,
                incarnation: s.incarnation,
            };
            if pool.not == Some(v.to_u32()) {
                continue;
            }
            if pool.others.contains(&v.to_u32()) {
                out.free += 1;
                continue;
            }
            let hits = active.own_hits(cx, v)?;
            let mut kinds = out.kinds.iter_mut();
            match kinds.find(|(h, n)| *n == 0 || *h == hits) {
                Some((h, n)) => (*h, *n) = (hits, *n + 1),
                None => out.more = true,
            }
        }
        Ok(out)
    }
}

/// The rows of the set `k` of those in `once`, a bit each.
fn rows_of(once: u32, k: usize) -> u32 {
    (0..u32::BITS)
        .filter(|r| once >> r & 1 != 0)
        .zip(0..)
        .filter(|(_, i)| k >> i & 1 != 0)
        .fold(0, |rows, (r, _)| rows | 1 << r)
}

/// How many targets of `crowd`, without one that has the hits `but`, add each amount of generic mana
/// beside the hits `had`, but for those that bring an effect that applies once and is not among
/// these. `None` for one that adds more than is told apart, or a coloured cost.
fn prices(
    prog: &dyn Program,
    active: &Active,
    (crowd, but): (&Crowd, Option<&Hits>),
    had: &Hits,
) -> Option<[usize; PRICES]> {
    let mut out = [0usize; PRICES];
    out[0] = crowd.free;
    let once = active.adds_once(prog, had);
    for (own, n) in &crowd.kinds {
        let n = n.saturating_sub(usize::from(but == Some(own)));
        if n == 0 {
            continue;
        }
        let (by, hits) = active.beside(prog, own, had);
        if once != active.adds_once(prog, &hits) {
            continue;
        }
        let mut coloured = by.more;
        coloured[GENERIC] = 0;
        let sum = out.get_mut(usize::from(by.more[GENERIC]));
        *sum.filter(|_| coloured == [0; 8])? += n;
    }
    Some(out)
}

/// What the cheapest `need` targets of `prices` add; `None` when there are fewer.
fn cheapest(prices: &[usize; PRICES], mut need: usize) -> Option<u8> {
    let mut owed = 0usize;
    for (price, have) in prices.iter().enumerate() {
        let take = need.min(*have);
        need -= take;
        owed += take * price;
    }
    (need == 0).then(|| u8::try_from(owed).unwrap_or(u8::MAX))
}

/// What `n` targets of `crowd` add at the least beside targets that give the hits `before` (module
/// doc), without one that has the hits `but`. `None` when that is not told.
pub(super) fn least(
    prog: &dyn Program,
    active: &Active,
    (crowd, but): (&Crowd, Option<&Hits>),
    before: &Hits,
    n: usize,
) -> Option<Sums> {
    if n == 0 {
        return Some(Sums::NOTHING);
    }
    let mut out = Sums([None; 1 << ONCE]);
    let once = active.adds_once(prog, before);
    // Engine point (CR 601.2c, wrong): one target of the word is asked about, whatever X is.
    let n = if gx_state::mutant::on("target-tax-one-of-x") {
        1
    } else {
        n
    };
    if crowd.more || active.eases() || once.count_ones() as usize > ONCE {
        return None;
    }
    for (k, sum) in out.0.iter_mut().enumerate().take(1 << once.count_ones()) {
        let rows = rows_of(once, k);
        let mut had = *before;
        for (r, h) in had.iter_mut().enumerate() {
            *h = (*h).max((rows >> r & 1) as u8);
        }
        *sum = cheapest(&prices(prog, active, (crowd, but), &had)?, n).map(|owed| {
            let mut d = active.rows_add(prog, rows);
            d.more[GENERIC] = d.more[GENERIC].saturating_add(owed);
            d
        });
    }
    out.lowest();
    Some(out)
}

/// The objects that pick `i` of `run`, the run word of the spell `o` cast in frame `f`, leaves out:
/// with one of them, and the least the picks after it add, the cost cannot be paid (CR 601.2c,
/// 601.2f, 601.2h). `None` when it leaves out none.
#[inline]
pub(in crate::control::cast) fn refused<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    (run, i): (&Run, usize),
) -> Result<Option<Set>, StepError> {
    // New targets for a copy or a changed target cost nothing (CR 115.7, 707.10c).
    if !cx.env.derive.prog.has_cost_mods() || run.keep {
        return Ok(None);
    }
    let picks = |cx: &mut Ctx<'_, '_, J, L, G, C>, by: u8| {
        let mut place = Place::NONE;
        let spec = spell.targets.get(run.place).ok_or(StepError::OutOfRange)?;
        candidates(cx, spec, o.slot, (by, 0), |c| place.add(c))?;
        let (ts, n) = targets_run(cx.g, o);
        let to = i.min(n);
        for v in ts.get(run.start.min(to)..to).unwrap_or(&[]) {
            if let Some(c) = super::super::super::code_of(cx.g, *v) {
                place.drop(c);
            }
        }
        Ok(place)
    };
    let rest = if run.open {
        0
    } else {
        run.total.saturating_sub(i + 1)
    };
    refused_of(cx, f, (o, spell), picks, (i, rest, false), run.open)
}
