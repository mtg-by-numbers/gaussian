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
//! Cost: one program flag when no card has a cost modifier.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use gx_prog::spell::{GENERIC, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::candidates::candidates;
use super::super::super::run::Run;
use super::super::super::targets_run;
use super::super::Active;
use super::super::targeting::{Delta, Hits};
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
    /// The objects of the word chosen already, which it cannot take again (CR 115.3).
    pub word: &'a [u32],
    /// The other targets chosen, which add nothing more (CR 601.2f).
    pub others: &'a [u32],
}

/// The rows of the set `k` of those in `once`, a bit each.
fn rows_of(once: u32, k: usize) -> u32 {
    (0..u32::BITS)
        .filter(|r| once >> r & 1 != 0)
        .zip(0..)
        .filter(|(_, i)| k >> i & 1 != 0)
        .fold(0, |rows, (r, _)| rows | 1 << r)
}

/// How many targets of `pool` add each amount of generic mana beside the hits `had`, but for those
/// that bring an effect that applies once and is not among these. `None` for one that adds more
/// than is told apart, or a coloured cost.
fn prices<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    pool: &Pool<'_>,
    had: &Hits,
) -> Result<Option<[usize; PRICES]>, StepError> {
    let prog = cx.env.derive.prog;
    let mut out = [0usize; PRICES];
    out[0] = pool.free as usize;
    for slot in bits(pool.objects) {
        let Some(s) = cx.g.regions().slots.get(usize::from(slot)) else {
            continue;
        };
        let v = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        if pool.word.contains(&v.to_u32()) {
            continue;
        }
        if pool.others.contains(&v.to_u32()) {
            out[0] += 1;
            continue;
        }
        let (by, hits) = active.added_by(cx, v, had)?;
        if active.adds_once(prog, had) != active.adds_once(prog, &hits) {
            continue;
        }
        let mut coloured = by.more;
        coloured[GENERIC] = 0;
        let n = out.get_mut(usize::from(by.more[GENERIC]));
        let Some(n) = n.filter(|_| coloured == [0; 8]) else {
            return Ok(None);
        };
        *n += 1;
    }
    Ok(Some(out))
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

/// What `n` targets of `pool` add at the least beside targets that give the hits `before` (module
/// doc). `None` when that is not told.
pub(super) fn least<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    pool: &Pool<'_>,
    before: &Hits,
    n: usize,
) -> Result<Option<Sums>, StepError> {
    let mut out = Sums([None; 1 << ONCE]);
    if n == 0 {
        out.0[0] = Some(Delta::NONE);
        return Ok(Some(out));
    }
    let prog = cx.env.derive.prog;
    let once = active.adds_once(prog, before);
    // Engine point (CR 601.2c, wrong): one target of the word is asked about, whatever X is.
    let n = if gx_state::mutant::on("target-tax-one-of-x") {
        1
    } else {
        n
    };
    if active.eases() || once.count_ones() as usize > ONCE {
        return Ok(None);
    }
    for (k, sum) in out.0.iter_mut().enumerate().take(1 << once.count_ones()) {
        let rows = rows_of(once, k);
        let mut had = *before;
        for (r, h) in had.iter_mut().enumerate() {
            *h = (*h).max((rows >> r & 1) as u8);
        }
        let Some(prices) = prices(cx, active, pool, &had)? else {
            return Ok(None);
        };
        *sum = cheapest(&prices, n).map(|owed| {
            let mut d = active.rows_add(prog, rows);
            d.more[GENERIC] = d.more[GENERIC].saturating_add(owed);
            d
        });
    }
    Ok(Some(out))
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
            place.drop(*v);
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
