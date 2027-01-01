//! `gx-core::control::question::after`: which mana abilities a payment window could list surely lose
//! the payment (CR 601.2g, 601.2h, 602.2b, 118.3; #6939, #6907, #6705).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".
//!
//! An ability that taps, gives up or pays with what the rest still needs is legal, and after it
//! nothing pays. The judge is asked about the payment after each one: with its mana in the pool, its
//! life paid and its objects tapped or gone, whichever of them its cost takes. Only a certain no
//! counts. Nothing is said where nothing pays already, or where the question leaves something out.

use super::helped::Helped;
use super::*;
use crate::control::activate::Listed;
use gx_prog::spell::{GENERIC, SNOW};

/// Answers one window asks the judge about at most.
const ANSWERS: usize = 64;
/// First abilities of one way to pay that are held.
const EARLY: usize = 8;
/// The type of colourless mana.
const COLOURLESS: u8 = mana::TYPES as u8 - 1;
/// The engine points that list what loses in one shape, which the judge would hide again. While one
/// is on it is not asked, so that its scenario still tests that shape.
#[cfg(debug_assertions)]
const WALK: &[&str] = &[
    "cast-life-not-kept",
    "filter-choice-not-judged",
    "filter-choice-not-refused-will-do",
    "outer-source-counted",
    "pay-window-any-type-will-do",
    "pay-window-given-source-unjudged",
    "pay-window-gone-source-only-tapped",
    "pay-window-helper-still-free",
    "pay-window-helper-taps-twice",
    "pay-window-only-tap-sources",
    "pay-window-pooled-tap-cost-untested",
    "pay-window-reserved-source-taps-again",
    "sac-fed-filter-of-a-kept-source",
    "tap-cost-takes-a-tapped-permanent",
    "window-life-not-kept",
];
#[cfg(not(debug_assertions))]
const WALK: &[&str] = &[];
/// Every type, and an ability that is no choice of types.
const WHOLE: u8 = u8::MAX;

/// Which answers of a window are asked about. What is said of one does not depend on the others.
#[derive(Clone, Copy)]
pub(in crate::control) enum Of<'a> {
    /// What is listed, and what helps to pay.
    List(&'a Listed),
    /// One mana ability of the permanent in a slot.
    One(u16, u8),
    /// What helps to pay alone.
    Help,
    /// Every answer there could be.
    All,
}

/// Engine point (wrong): one type that loses says it of every type, listed or not.
fn one_type_for_all() -> bool {
    gx_state::mutant::on("pay-window-one-type-loses-for-all")
}

/// The payment of a window, and the answers that lose it.
pub(crate) struct After {
    a: Asked,
    /// The types with which each ability of the question loses, a bit each; [`WHOLE`] for one that
    /// is no choice of types.
    lost: [u8; USES],
    /// Whether all that convoke, or delve, could take loses.
    convoke: bool,
    delve: bool,
}

/// One answer: an ability, by its place, and its type where it is a choice of them.
#[derive(Clone, Copy, Default)]
struct One {
    at: u8,
    ty: Option<u8>,
}

/// What a way to pay uses: its objects, and the life it takes.
#[derive(Clone, Copy)]
pub(super) struct Needs {
    pub objs: u32,
    /// The abilities that can be the first of it, by the slot of their permanents.
    early: [(u16, u8); EARLY],
    /// Those of them that it taps to help (CR 702.51a).
    pub helps: u32,
    life: u32,
}

impl Needs {
    /// Everything: no answer leaves the way as it is.
    const ALL: Self = Self {
        objs: u32::MAX,
        early: [(0, MANY); EARLY],
        helps: 0,
        life: u32::MAX,
    };
}

/// The answers that surely lose the payment frame `f` stands in; `None` where none does, or that is
/// not known.
#[cold]
#[inline(never)]
pub(in crate::control) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: Of<'_>,
) -> Result<Option<After>, StepError> {
    // Engine point (wrong): the player finds out after the answer.
    if gx_state::mutant::on("pay-window-lists-what-loses") {
        return Ok(None);
    }
    let Some((a, needs)) = sure(cx, f) else {
        return Ok(None);
    };
    let mut out = a.judged(&needs, of);
    if matches!(f.kind, FrameKind::Cast | FrameKind::Activate) && !matches!(of, Of::One(..)) {
        let help = Helped::of(a, needs);
        let convoke = cast::convoke::losing::all_lose(cx, f, seat, &help)?;
        let delve = cast::delve::losing::all_lose(cx, f, seat, &help)?;
        if convoke || delve {
            let out = out.get_or_insert(After {
                a,
                lost: [0; USES],
                convoke,
                delve,
            });
            (out.convoke, out.delve) = (convoke, delve);
        }
    }
    Ok(out)
}

/// The payment of frame `f`, and what one way to make it uses; `None` where it is not certain that
/// there is one, or the question leaves something out, so that no no is certain.
pub(super) fn sure<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(Asked, Needs)> {
    if ask::stands_down() || gx_state::mutant::one_of(WALK) {
        return None;
    }
    let mut a = window(cx, f, Yield::default()).ok()?;
    // Only where something surely pays is another answer worse. Engine point (wrong): also where
    // that is not known, so that the way out of the window can go.
    // Half of what one question may take, and the answers get the other half ([`Asked::judged`]).
    let needs = match a.share(2).way(&Change::default()) {
        Ok(way) => a.needs(way.plan()),
        Err(Answer::Unknown(_)) if gx_state::mutant::on("pay-window-in-doubt-hides") => Needs::ALL,
        Err(_) => return None,
    };
    a.outlast();
    // Life that could come while a cost is in hand is not told either.
    (a.left == 0 && !a.life_comes()).then_some((a, needs))
}

impl After {
    /// Whether the payment is surely lost with whatever is tapped to help.
    pub(in crate::control) const fn convoke(&self) -> bool {
        self.convoke
    }

    /// The same for whatever card delve exiles.
    pub(in crate::control) const fn delve(&self) -> bool {
        self.delve
    }

    /// Whether the payment is surely lost with ability `i` of the permanent in `slot`.
    pub(in crate::control) fn loses(&self, slot: u16, i: u8) -> bool {
        let rows = self.a.uses.iter().zip(&self.a.rows).zip(&self.lost);
        let mut any = false;
        for ((u, by), &lost) in rows.take(self.a.n) {
            if self.a.objs.get(usize::from(u.obj)) != Some(&slot) {
                continue;
            }
            let mut types = by.iter().enumerate().filter(|(_, b)| **b == i);
            let any_type = one_type_for_all();
            let gone = match u.tag {
                MANY if types.clone().next().is_none() => continue,
                MANY if any_type => lost != 0,
                MANY => types.all(|(k, _)| lost >> k & 1 != 0),
                tag if tag != i => continue,
                _ => lost == WHOLE,
            };
            // A cost that is one of two is two rows (CR 701.61a): the other may do.
            if !gone {
                return false;
            }
            any = true;
        }
        any
    }
}

/// `types` with only the first of those in `idle`, which is asked about for all of them.
const fn one_of(types: u8, idle: u8) -> u8 {
    let like = types & idle;
    types & !idle | like.isolate_lowest_one()
}

impl Asked {
    /// Lets each ability that could be activated before its source is given up for the mana it costs
    /// ([`left::FED`]) work on after that: more than the rules let it do, so a no is as certain, and
    /// nothing is left out for it.
    pub(in crate::control) fn outlast(&mut self) {
        if self.left != left::FED {
            return;
        }
        for x in 0..self.k {
            let shaped = |u: &Use| u.fee != 0 && !u.tap && !u.leaves && usize::from(u.obj) == x;
            let mut mine = self
                .uses
                .iter_mut()
                .take(self.n)
                .filter(|u| shaped(u))
                .peekable();
            if mine.peek().is_none() {
                continue;
            }
            // The same permanent once more, which no cost takes.
            let Some(slot) = self.objs.get(x).copied() else {
                return;
            };
            let Some(to) = self.objs.get_mut(self.k) else {
                return;
            };
            *to = slot;
            mine.for_each(|u| u.obj = self.k as u8);
            self.k += 1;
        }
        self.left = 0;
        self.sort();
    }

    /// Every answer that loses, `needs` being what one way to pay uses.
    fn judged(self, needs: &Needs, of: Of<'_>) -> Option<After> {
        let (mut ones, mut n) = ([One::default(); ANSWERS], 0usize);
        let mut like = [u8::MAX; USES];
        let mut asks = 0u32;
        let idle = self.idle_types();
        for at in 0..self.n {
            let u = self.uses.get(at)?;
            if !self.open_to(at, u) || self.beside(u, needs) {
                continue;
            }
            if let Some(twin) = self.twin(at) {
                *like.get_mut(at)? = twin;
                continue;
            }
            let picks = u.tag == MANY;
            let types = if picks { one_of(u.add.mask, idle) } else { 1 };
            let mut each = None;
            for k in (0..mana::TYPES as u8).filter(|k| types >> k & 1 != 0) {
                let one = One {
                    at: at as u8,
                    ty: picks.then_some(k),
                };
                // The same for each type.
                asks += *each.get_or_insert_with(|| {
                    self.adds(one).map_or(1, |add| self.count_asks(at, add))
                });
                *ones.get_mut(n)? = one;
                n += 1;
            }
        }
        let lost = self.owed();
        if n == 0 && lost == [0; USES] {
            return None;
        }
        let mut out = After {
            // One amount of work for them all, the same whichever are asked: half of what one question
            // may take. A no that takes longer to find is not known, and the answer stays listed.
            a: self.share(asks.saturating_mul(2)),
            lost,
            convoke: false,
            delve: false,
        };
        for &one in ones.iter().take(n) {
            let bits = self.stands_for(one, idle)?;
            let asked = like
                .iter()
                .zip(0u8..)
                .any(|(&l, at)| l == one.at && self.wants_any(of, at, one, bits));
            if !asked && !self.wants_any(of, one.at, one, bits) {
                continue;
            }
            if out.a.loses_now(one).unwrap_or_else(|| out.a.never(one)) {
                *out.lost.get_mut(usize::from(one.at))? |= bits;
            }
        }
        for (at, &twin) in like.iter().enumerate() {
            if let Some(&l) = out.lost.get(usize::from(twin)) {
                *out.lost.get_mut(at)? = l;
            }
        }
        (out.lost != [0; USES]).then_some(out)
    }

    /// The types that `one` is asked for, a bit each: its own, or all of the `idle` ones it can be.
    fn stands_for(&self, one: One, idle: u8) -> Option<u8> {
        let mask = self.uses.get(usize::from(one.at))?.add.mask;
        Some(one.ty.map_or(WHOLE, |k| match 1 << k {
            k if k & idle != 0 => mask & idle,
            k => k,
        }))
    }

    /// [`Self::wants`] of `one` at the place `at`, with any of the types `bits`.
    fn wants_any(&self, of: Of<'_>, at: u8, one: One, bits: u8) -> bool {
        let mut types = (0..mana::TYPES as u8).filter(|k| bits >> k & 1 != 0);
        match one.ty {
            None => self.wants(of, at, None),
            Some(_) => types.any(|k| self.wants(of, at, Some(k))),
        }
    }

    /// The types of mana, a bit each, that no symbol of the total or of a mana ability's cost asks
    /// for: a unit of one pays what a unit of another does, a generic pip (CR 107.4b, 202.1a). So
    /// what is said of one is said of all, and one question is enough.
    fn idle_types(&self) -> u8 {
        // Engine point (wrong): each is asked about, and the work for one question runs out.
        if gx_state::mutant::on("pay-window-asks-each-idle-type") {
            return 0;
        }
        let fees = self.fees.iter().take(self.f);
        let costs = fees.map(|f| (f.pips, f.either));
        let mut idle = (1u8 << mana::TYPES) - 1;
        // CR 609.4b: nor does a symbol that any mana pays for ask for one.
        let (total, _) = crate::mana::any::plain(&self.q.total, self.q.admit);
        for (pips, either) in costs.chain([(total.saturating_pips(), 0)]) {
            idle &= !either;
            for (k, &n) in pips.iter().enumerate().take(mana::TYPES) {
                idle &= !(u8::from(n != 0) << k);
            }
        }
        idle
    }

    /// The abilities that take a counter the play's own cost needs (CR 118.3): they lose, unasked.
    fn owed(&self) -> [u8; USES] {
        let mut lost = [0; USES];
        for (to, u) in lost.iter_mut().zip(&self.uses).take(self.n) {
            *to = if self.owes_marks(u) { WHOLE } else { 0 };
        }
        lost
    }

    /// Whether `of` asks about the ability in place `at`, with type `ty` if it is a choice of them.
    fn wants(&self, of: Of<'_>, at: u8, ty: Option<u8>) -> bool {
        let at = usize::from(at);
        let (Some(u), Some(by)) = (self.uses.get(at), self.rows.get(at)) else {
            return false;
        };
        let i = ty.map_or(u.tag, |k| by.get(usize::from(k)).copied().unwrap_or(MANY));
        let slot = self
            .objs
            .get(usize::from(u.obj))
            .copied()
            .unwrap_or(u16::MAX);
        if one_type_for_all() {
            return true;
        }
        match of {
            Of::List(l) => i >= 64 || l.has(slot, 1 << i),
            Of::One(s, j) => s == slot && (i == j || i >= 64),
            Of::Help => false,
            Of::All => true,
        }
    }

    /// Whether ability `at`, `u`, is one to ask about. Not one that costs nothing but its `{T}` and
    /// whose object nothing else uses: its mana can only help.
    fn open_to(&self, at: usize, u: &Use) -> bool {
        let slot = self.objs.get(usize::from(u.obj));
        if u.most == 0 || u.late || slot.is_none_or(|&s| s == u16::MAX) {
            return false;
        }
        let bit = 1u32 << (u.obj & 31);
        let mut uses = self.uses.iter().take(self.n).enumerate();
        let takes = self.uses.iter().take(self.n).flat_map(|u| &u.takes);
        let mut takes = takes.chain(self.own.iter().take(self.m));
        let costs = u.fee != 0
            || u.leaves
            || u.life != 0
            || u.hurts != 0
            || u.takes.iter().any(|t| t.n != 0);
        costs
            || u.tag == MANY
            || uses.any(|(i, v)| i != at && v.obj == u.obj && v.most != 0)
            || takes.any(|t| t.n != 0 && t.from & bit != 0)
    }

    /// What `plan` uses.
    pub(super) fn needs(&self, plan: &Plan) -> Needs {
        let mut p = Needs {
            objs: plan.own.iter().fold(0, |m, o| m | o),
            early: [(0, MANY); EARLY],
            helps: 0,
            life: 0,
        };
        let mut early = p.early.iter_mut();
        // What the steps before use.
        let mut before = 0u32;
        for (k, s) in plan.steps().iter().enumerate() {
            let u = self
                .uses
                .get(usize::from(s.by))
                .copied()
                .unwrap_or_default();
            // What gives it the ability has to be there too.
            let mine = s
                .took
                .iter()
                .fold(u.giver() | 1 << (u.obj & 31), |m, t| m | t);
            // The first step can be taken now; so can one that costs no mana and shares nothing with
            // the steps before it.
            if !u.late
                && u.tag != MANY
                && (k == 0 || u.fee == 0 && before & mine == 0)
                && let (Some(to), Some(&slot)) = (early.next(), self.objs.get(usize::from(u.obj)))
            {
                *to = (slot, u.tag);
            }
            before |= mine;
            p.objs |= mine;
            p.helps |= u32::from(u.late) << (u.obj & 31);
            let each = u32::from(u.life) + u32::from(u.hurts);
            p.life = p.life.saturating_add(each * u32::from(s.times));
        }
        p
    }

    /// Whether `u` can be activated and the way to pay that needs `p` carried out all the same.
    /// Cards delve takes are in no plan, so one that takes cards from the graveyard is not told.
    fn beside(&self, u: &Use, p: &Needs) -> bool {
        let me = 1u32 << (u.obj & 31);
        let life = u32::from(u.life) + u32::from(u.hurts);
        let slot = self
            .objs
            .get(usize::from(u.obj))
            .copied()
            .unwrap_or(u16::MAX);
        if u.tag != MANY && p.early.contains(&(slot, u.tag)) {
            return true;
        }
        if u.fee != 0 || p.objs & me != 0 || life != 0 && p.life.saturating_add(life) > self.q.life
        {
            return false;
        }
        let all: u32 = u.takes.iter().map(|t| u32::from(t.n)).sum();
        let mine = if u.tap || u.leaves { me } else { 0 };
        let free = |t: &Take| {
            let tapped = if t.how == How::Tap { self.q.tapped } else { 0 };
            let free = t.from & !(p.objs | mine | self.q.gone | tapped);
            t.how != How::Yard && free.count_ones() >= all
        };
        u.takes.iter().all(|t| t.n == 0 || free(t))
    }

    /// The same ability of an object before it that can change places with its own, if any.
    fn twin(&self, at: usize) -> Option<u8> {
        let x = self.uses.get(at)?.obj;
        let first = |y: u8| self.uses.iter().take(self.n).position(|u| u.obj == y);
        let nth = at - first(x)?;
        (0..x).find_map(|y| {
            let i = first(y).filter(|_| self.equals(y.into(), x.into()))?;
            u8::try_from(i + nth).ok()
        })
    }

    /// Whether surely nothing pays once `one` is activated now, however its cost is paid; `None` for a
    /// cost of other mana than one or two generic, or where that is not to be asked. Nor is it where
    /// the pool is short of that mana: the cost is then paid in a window of its own, in which other
    /// sources can still be activated (CR 602.2b, 605.3a; `activate::afford::fed`).
    fn loses_now(&self, one: One) -> Option<bool> {
        let used = self.first(one)?;
        let fee = usize::from(self.uses.get(usize::from(one.at))?.fee);
        if fee == 0 {
            return Some(used.lost());
        }
        let fee = self.fees.get(fee - 1).filter(|f| f.either == 0)?;
        let mut pips = fee.pips;
        let n = core::mem::take(&mut pips[GENERIC]);
        if used.feeds() || pips != [0; 8] || !matches!(n, 1 | 2) {
            return None;
        }
        let have = |i: usize| {
            let c = self.q.pool.get(i).copied().unwrap_or(0);
            let may = mana::count(c) != 0 && crate::mana::admits(fee.admit, mana::key_of(c));
            if may { mana::count(c) } else { 0 }
        };
        // Engine point (wrong): an ability the pool does not pay for now can't be paid for.
        let short = gx_state::mutant::on("pay-window-mana-cost-from-the-pool-alone");
        if (0..mana::CELLS).map(have).sum::<u16>() < u16::from(n) && !short {
            return None;
        }
        let lost = |i: usize, j: Option<usize>| {
            let mut take = [0u16; mana::CELLS];
            for k in [Some(i), j].into_iter().flatten() {
                if let Some(t) = take.get_mut(k) {
                    *t += 1;
                }
            }
            let short = take.iter().enumerate().any(|(k, &t)| t > have(k));
            short || used.steps(&take) == Err(Answer::No)
        };
        let cells = || (0..mana::CELLS).filter(|&i| have(i) != 0);
        Some(match n {
            1 => cells().all(|i| lost(i, None)),
            _ => cells().all(|i| cells().filter(|&j| j >= i).all(|j| lost(i, Some(j)))),
        })
    }

    /// The payment once `one` is activated now, for each object its cost could take; `None` where
    /// that is not to be asked ([`Self::used`]).
    fn first(&self, one: One) -> Option<Used> {
        let at = usize::from(one.at);
        let mut a = *self;
        a.comes(&[self.adds(one)?]).ok()?;
        a.used_at(at)
    }

    /// What `one` adds.
    fn adds(&self, one: One) -> Option<Yield> {
        let add = self.uses.get(usize::from(one.at))?.add;
        let Some(k) = one.ty else {
            return Some(add);
        };
        let key = mana::key(mana::class(add.key), k, mana::attr(add.key));
        Some(Yield {
            words: [1 << 16 | u32::from(key), 0],
            ..Yield::default()
        })
    }

    /// Whether surely nothing pays with `one` activated once, now or later. The question asks for
    /// one unit of snow mana more, and `one` adds that besides: no other way of paying is left. Snow
    /// mana from elsewhere can only turn a no into a yes.
    fn never(&self, one: One) -> bool {
        let forced = || {
            let at = usize::from(one.at);
            let u = *self.uses.get(at)?;
            let mut a = self.spent(at, &u)?;
            let mut add = self.adds(one)?;
            let word = add.words.iter_mut().find(|w| mana::count(**w) == 0)?;
            *word = 1 << 16 | u32::from(mana::key(0, COLOURLESS, mana::SNOW));
            a.add_use(Use { most: 1, add, ..u }).ok()?;
            a.sort();
            let total = a.q.total.get_mut(SNOW)?;
            *total = total.checked_add(1)?;
            Some(a.says(&Change::default()) == Answer::No)
        };
        forced().unwrap_or(false)
    }
}
