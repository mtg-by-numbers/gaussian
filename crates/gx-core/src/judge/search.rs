//! `gx-core::judge::search`: the depth-first search over what each object is used for.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::{GENERIC, SNOW};
use gx_state::event::mana;

mod spare;

use super::{Answer, BUDGET, How, OBJS, OWN, Plan, Question, Step, TAKES, USES, Use, Why, Yield};
use super::{endless, fee_of, fees, flow};
use crate::mana::{Supply, admits, pays as supply_pays};

/// What an object is tapped for, or leaves for: ability `u` with its own source (`u * 4 + SELF`)
/// or for part `k` of its cost (`u * 4 + k`), part `k` of the play's own cost (`PLAY + k`), or
/// nothing.
pub(super) type Pick = u8;
pub(super) const NONE: Pick = u8::MAX;
const PLAY: Pick = 224;
const SELF: Pick = 3;

/// The pick of ability `u` for its own source.
pub(super) const fn own(u: usize) -> Pick {
    u as u8 * 4 + SELF
}
/// The pick of part `k` of ability `u`'s cost.
pub(super) const fn part(u: usize, k: usize) -> Pick {
    (u * 4 + k) as u8
}
/// The ability a pick is for, if it is for one.
pub(super) const fn user(p: Pick) -> Option<u8> {
    if p < PLAY { Some(p / 4) } else { None }
}

/// What one search may spend: nodes it visits times the abilities in the question, as a node costs
/// one look at each of them. As much for the numbers of times it tries past the first of each
/// ability with a choice of it. So the work of a question is bounded whatever its size.
pub(crate) const WORK: u32 = 16 * BUDGET as u32;

/// The most sets of objects [`Search::spares`] looks at.
const SETS: usize = 6;

/// The most mana of each type (snow last) and in all that an ability's one activation adds for
/// the total, past what it costs.
#[derive(Clone, Copy, Default)]
struct Gain {
    of: [u32; mana::TYPES + 1],
    all: u32,
    /// Every unit it adds, and those the total does not admit: they may pay a mana cost.
    raw: u32,
    bound: u32,
}
impl Gain {
    fn read(y: &Yield, admit: u128) -> Self {
        let mut g = Self {
            raw: y.units(),
            ..Self::default()
        };
        for w in y.words {
            let k = mana::key_of(w);
            let ty = 1u8.checked_shl(mana::ty(k).into()).unwrap_or(0);
            g.unit(k, ty, u32::from(mana::count(w)), admit);
        }
        g.unit(y.key, y.mask, y.n.into(), admit);
        g.bound = g.raw - g.all;
        g.all += u32::from(y.generic);
        g
    }
    fn unit(&mut self, key: u16, mask: u8, n: u32, admit: u128) {
        if n == 0 || !admits(admit, key) {
            return;
        }
        let snow = mana::attr(key) & mana::SNOW != 0;
        for (t, x) in self.of.iter_mut().enumerate() {
            *x += if t == mana::TYPES {
                u32::from(snow)
            } else {
                u32::from(mask >> t & 1)
            } * n;
        }
        self.all += n;
    }
    fn add(&mut self, g: &Self, times: u32) {
        if times == 0 {
            return;
        }
        self.of
            .iter_mut()
            .zip(g.of)
            .for_each(|(a, b)| *a += b * times);
        self.all += g.all * times;
        self.raw += g.raw * times;
        self.bound += g.bound * times;
    }
    fn most(&mut self, g: &Self) {
        self.of
            .iter_mut()
            .zip(g.of)
            .for_each(|(a, b)| *a = (*a).max(b));
        self.all = self.all.max(g.all);
        self.raw = self.raw.max(g.raw);
        self.bound = self.bound.max(g.bound);
    }
}

/// The search's state: what each object was given so far.
pub(super) struct Search<'q> {
    pub(super) q: &'q Question<'q>,
    /// The graveyard gives a card for every cost ([`How::Yard`] takes nothing).
    loose: bool,
    /// The objects in the order they are given their uses, `n` of them.
    order: [u8; OBJS],
    n: usize,
    /// Bit `k`: object `k` of the order is equal to the one before it.
    like: u32,
    /// The objects not given their uses yet.
    open: u32,
    pub(super) tap: [Pick; OBJS],
    pub(super) leave: [Pick; OBJS],
    /// The graveyard cost each object pays after a mana ability put it there.
    pub(super) yard: [Pick; OBJS],
    /// How often each ability is activated, once settled.
    pub(super) reps: [u8; USES],
    /// How many objects each part of a cost was given.
    got: [[u8; TAKES]; USES],
    play: [u8; OWN],
    gain: [Gain; USES],
    /// How many objects each part of a cost takes, and which ([`Self::take`]).
    cost: [[(u8, u32, How); TAKES]; USES],
    /// The most often each ability can be activated, whatever its cost takes.
    cap: [u32; USES],
    /// The abilities whose own mana cost has a type that nothing in the question makes.
    dead: u64,
    /// What each object could be tapped for, and leave for, whatever the others do.
    can: [[Picks; 2]; OBJS],
    /// Each object's first ability and how many it has.
    block: [(u8, u8); OBJS],
    /// The mana of the pool.
    pool: Gain,
    /// An ability that costs mana is in it.
    fees: bool,
    /// The objects costs tap, or (true) move away ([`Self::kinds`]).
    sets: [(u32, bool); SETS],
    /// Something in it takes cards from the graveyard.
    yards: bool,
    /// The objects with an ability [`fees::turns`] picks.
    pub(super) turners: u32,
    /// An order was given up that a choice not tried could have made work.
    pub(super) doubt: bool,
    leaves: u16,
    nodes: u32,
    /// How many of each it may make.
    most: u32,
    tries: u32,
    /// The search ended before it was done.
    pub(super) stop: Option<Why>,
}

fn at<T: Copy + Default>(a: &[T], i: usize) -> T {
    a.get(i).copied().unwrap_or_default()
}
fn put<T>(a: &mut [T], i: usize, v: T) {
    if let Some(x) = a.get_mut(i) {
        *x = v;
    }
}
fn bump(a: &mut [u8], i: usize, up: bool) {
    if let Some(x) = a.get_mut(i) {
        *x = if up { *x + 1 } else { x.saturating_sub(1) };
    }
}
/// The objects of `set`.
pub(super) fn bits(mut set: u32) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let i = set.trailing_zeros();
        set &= set.wrapping_sub(1);
        (i < 32).then_some(i as usize)
    })
}

/// A set of [`Pick`]s, a bit each.
type Picks = [u128; 2];

/// Those of `set` from `from` on, in order.
fn picks(set: Picks, from: Pick) -> impl Iterator<Item = Pick> {
    let mut from = u16::from(from);
    core::iter::from_fn(move || {
        while from < 256 {
            let w = at(&set, usize::from(from / 128)) >> (from % 128);
            if w != 0 {
                let p = from + w.trailing_zeros() as u16;
                from = p + 1;
                return u8::try_from(p).ok();
            }
            from = (from / 128 + 1) * 128;
        }
        None
    })
}

/// Searches `q`; with `loose`, as if the graveyard had a card for every cost that could get one:
/// the play's own, and with [`Question::fed`] those of the mana abilities.
/// `work`: what it may spend ([`WORK`]).
pub(super) fn run(q: &Question<'_>, loose: bool, work: u32, plan: &mut Plan) -> Answer {
    let yards = |t: &super::Take| t.n > 0 && t.how == How::Yard;
    let mut s = Search {
        q,
        loose,
        order: [0; OBJS],
        n: 0,
        like: 0,
        open: 0,
        tap: [NONE; OBJS],
        leave: [NONE; OBJS],
        yard: [NONE; OBJS],
        reps: [0; USES],
        got: [[0; TAKES]; USES],
        play: [0; OWN],
        gain: [Gain::default(); USES],
        cost: [[(0, 0, How::Tap); TAKES]; USES],
        cap: [0; USES],
        dead: 0,
        can: [[[0; 2]; 2]; OBJS],
        block: [(0, 0); OBJS],
        pool: Gain::default(),
        fees: false,
        sets: [(0, false); SETS],
        yards: q.own.iter().any(yards),
        turners: 0,
        doubt: false,
        leaves: 0,
        nodes: 0,
        most: work / (q.uses.len() as u32).max(1),
        tries: 0,
        stop: None,
    };
    for (i, (g, u)) in s.gain.iter_mut().zip(q.uses).enumerate() {
        *g = Gain::read(&u.add, q.admit);
        s.yards |= u.takes.iter().any(yards);
        if let Some(f) = fee_of(q, u) {
            g.all = g.all.saturating_sub(f.units());
            s.fees |= !q.shut(u);
            s.turners |= u32::from(fees::turns(q, u)) << (u.obj & 31);
        }
        if let Some((first, n)) = s.block.get_mut(usize::from(u.obj)) {
            *first = if *n == 0 { i as u8 } else { *first };
            *n += 1;
        }
    }
    for w in q.pool {
        let words = [w, 0];
        s.pool.add(
            &Gain::read(
                &Yield {
                    words,
                    ..Yield::default()
                },
                q.admit,
            ),
            1,
        );
    }
    s.costs();
    s.open = s.used();
    // Most questions end here: a no that needs nothing of what the search is made ready with.
    s.nodes = 1;
    let mut most = [0; USES];
    let hit = s.enough(&mut most) && {
        s.nodes = 0;
        s.ready();
        s.object(0, plan)
    };
    plan.leaves = plan.leaves.saturating_add(s.leaves);
    plan.nodes = plan.nodes.saturating_add(s.nodes + s.tries);
    match (hit, s.stop) {
        (true, _) => Answer::Yes,
        (_, Some(w)) => Answer::Unknown(w),
        _ if s.doubt => Answer::Unknown(Why::Order),
        _ => Answer::No,
    }
}

/// Whether objects `x` and `y` of `q` can change places in every payment, each with its first
/// ability and how many it has.
pub(super) fn equal(
    q: &Question<'_>,
    (x, (a, n)): (usize, (usize, usize)),
    (y, (b, m)): (usize, (usize, usize)),
) -> bool {
    let both = |s: u32| s >> x & 1 == s >> y & 1;
    let state = both(q.tapped) && both(q.yard) && both(q.delve);
    let swap = |s: u32| if both(s) { s } else { s ^ (1 << x | 1 << y) };
    let theirs = |u: &Use| usize::from(u.obj) == x || usize::from(u.obj) == y;
    let mirrored = |i: usize| {
        let (u, v) = (at(q.uses, a + i), at(q.uses, b + i));
        let from = u.takes.map(|t| super::Take {
            from: swap(t.from),
            ..t
        });
        usize::from(u.obj) == x
            && usize::from(v.obj) == y
            && v == Use {
                obj: v.obj,
                tag: v.tag,
                takes: from,
                ..u
            }
    };
    state
        && n == m
        && (0..n).all(mirrored)
        && q.own.iter().all(|t| both(t.from))
        && (q.uses.iter().filter(|u| !theirs(u))).all(|u| u.takes.iter().all(|t| both(t.from)))
}

impl Search<'_> {
    /// How many objects part `k` of ability `u`'s cost takes, and which it may.
    pub(super) fn take(&self, u: usize, k: usize) -> (u8, u32, How) {
        at(&at(&self.cost, u), k)
    }
    /// [`Self::take`], read from the question.
    fn read(&self, u: usize, k: usize) -> (u8, u32, How) {
        let a = at(self.q.uses, u);
        let t = at(&a.takes, k);
        let me = 1u32 << (a.obj & 31);
        // A source its own `{T}` taps or its own cost moves away pays no other part of it.
        let not = match t.how {
            How::Tap if a.tap => me,
            How::Leave if a.leaves => me,
            _ => 0,
        };
        self.free(t.n, t.from & !not, t.how, self.loose && self.q.fed)
    }
    fn play_take(&self, k: usize) -> (u8, u32, How) {
        let t = at(self.q.own, k);
        self.free(t.n, t.from, t.how, self.loose)
    }
    /// `loose`: the graveyard has a card for this cost.
    fn free(&self, n: u8, from: u32, how: How, loose: bool) -> (u8, u32, How) {
        let from = from & !self.q.gone;
        match how {
            How::Yard if loose => (0, 0, how),
            How::Yard => (n, from, how),
            How::Tap => (n, from & !self.q.yard & !self.q.tapped, how),
            _ => (n, from & !self.q.yard, how),
        }
    }
    /// Whether object `x` is where its abilities work.
    fn works(&self, x: usize) -> bool {
        (self.q.gone | self.q.yard) >> (x & 31) & 1 == 0
    }

    /// Whether ability `u` takes no object and does not move or tap its source: nothing but life
    /// and its limit bounds it.
    fn unbound(&self, u: usize) -> bool {
        let a = at(self.q.uses, u);
        !a.tap && !a.leaves && (0..TAKES).all(|k| self.take(u, k).0 == 0)
    }

    /// The objects that have a use.
    fn used(&self) -> u32 {
        let mut used = 0u32;
        for u in 0..self.q.uses.len() {
            let (a, me) = (at(self.q.uses, u), 1u32 << (at(self.q.uses, u).obj & 31));
            if !self.works(a.obj.into()) {
                continue;
            }
            if a.tap || a.leaves {
                used |= me;
            }
            for k in 0..TAKES {
                let (n, from, _) = self.take(u, k);
                used |= if n > 0 { from } else { 0 };
            }
        }
        for k in 0..self.q.own.len() {
            let (n, from, _) = self.play_take(k);
            used |= if n > 0 { from } else { 0 };
        }
        used
    }

    /// Orders the objects that have a use: those with an ability that takes others first, equal
    /// ones side by side.
    fn arrange(&mut self) {
        let used = self.open;
        let mut takers = 0u32;
        for (u, a) in self.q.uses.iter().enumerate() {
            let takes = (0..TAKES).any(|k| self.take(u, k).0 > 0);
            if takes && self.works(a.obj.into()) {
                takers |= 1 << (a.obj & 31);
            }
        }
        for set in [used & takers, used & !takers] {
            let mut left = set;
            while left != 0 {
                let x = left.trailing_zeros() as usize;
                left &= left - 1;
                self.place(x, false);
                let same = bits(left)
                    .filter(|&y| self.equal(x, y))
                    .fold(0, |s, y| s | 1 << y);
                left &= !same;
                bits(same).for_each(|y| self.place(y, true));
            }
        }
    }
    fn place(&mut self, x: usize, like: bool) {
        self.like |= u32::from(like) << (self.n & 31);
        put(&mut self.order, self.n, x as u8);
        self.n += 1;
    }

    fn block(&self, x: usize) -> (usize, usize) {
        let (first, n) = at(&self.block, x);
        (first.into(), n.into())
    }

    /// Whether `x` and `y` can change places in every payment.
    fn equal(&self, x: usize, y: usize) -> bool {
        equal(self.q, (x, self.block(x)), (y, self.block(y)))
    }

    /// Whether giving object `k` of the order its picks keeps it at or after the equal one before
    /// it: else the two changed places give the same payment, met earlier. Not asked while an
    /// object given its uses before both is used by one of the two, which the change would move.
    fn in_turn(&self, k: usize) -> bool {
        if k == 0 || self.like >> (k & 31) & 1 == 0 {
            return true;
        }
        let (x, y) = (
            usize::from(at(&self.order, k - 1)),
            usize::from(at(&self.order, k)),
        );
        let of = |p: Pick| user(p).map(|u| usize::from(at(self.q.uses, u.into()).obj));
        let names = |p: Pick| of(p).is_some_and(|o| o == x || o == y);
        let named = |o: usize| [self.tap_of(o), self.leave_of(o), self.yard_of(o)].map(names);
        let before = self.order.get(..k - 1).unwrap_or(&[]);
        if before
            .iter()
            .map(|&o| usize::from(o))
            .any(|o| named(o).contains(&true))
        {
            return true;
        }
        let ((a, _), (b, _)) = (self.block(x), self.block(y));
        let swap = |p: Pick| match (user(p), of(p)) {
            (Some(u), Some(o)) if o == x => p - u * 4 + (usize::from(u) - a + b) as u8 * 4,
            (Some(u), Some(o)) if o == y => p - u * 4 + (usize::from(u) - b + a) as u8 * 4,
            _ => p,
        };
        // Nothing sorts first for leaving and last for tapping, as they are tried.
        let of = |o: usize| [self.leave_of(o), self.yard_of(o), self.tap_of(o)];
        let rank =
            |[leave, yard, tap]: [Pick; 3]| (leave.wrapping_add(1), yard.wrapping_add(1), tap);
        rank(of(y).map(swap)) >= rank(of(x))
    }

    pub(super) fn tap_of(&self, x: usize) -> Pick {
        self.tap.get(x).copied().unwrap_or(NONE)
    }
    pub(super) fn leave_of(&self, x: usize) -> Pick {
        self.leave.get(x).copied().unwrap_or(NONE)
    }

    pub(super) fn yard_of(&self, x: usize) -> Pick {
        self.yard.get(x).copied().unwrap_or(NONE)
    }

    /// Whether pick `l` puts its object into the graveyard for a mana ability, so before any cost
    /// of the play itself (CR 601.2g, 601.2h).
    fn buries(&self, l: Pick) -> bool {
        user(l).is_some_and(|u| {
            l == own(u.into()) || self.take(u.into(), usize::from(l % 4)).2 == How::Leave
        })
    }

    /// Every graveyard cost object `x`, put there for a mana ability, can pay, one at a time:
    /// the next after `p`; nothing comes first.
    fn buried(&self, x: usize, p: Pick) -> Option<Pick> {
        let end = (self.q.uses.len() * 4) as u8;
        let from = p.wrapping_add(1);
        (from..end)
            .chain(from.max(PLAY)..PLAY + OWN as u8)
            .find(|&p| self.asks(x, p))
    }
    fn asks(&self, x: usize, p: Pick) -> bool {
        let (n, from, how, got, on) = match user(p) {
            None => {
                let k = usize::from(p - PLAY);
                let (n, from, how) = self.play_take(k);
                (u16::from(n), from, how, at(&self.play, k), true)
            }
            Some(u) => {
                let (u, k) = (usize::from(u), usize::from(p % 4));
                let a = at(self.q.uses, u);
                let (n, from, how) = self.take(u, k);
                let most = if a.tap || a.leaves { 1 } else { a.most };
                let got = at(&at(&self.got, u), k);
                let on = p % 4 != SELF && self.lives(u);
                (u16::from(most) * u16::from(n), from, how, got, on)
            }
        };
        on && how == How::Yard && from >> x & 1 != 0 && u16::from(got) < n
    }

    /// Every pick of `x` for `leave` or for a tap, in the order they are tried, one at a time:
    /// the next after `p` (`None` to begin). Nothing comes first for leaving, last for tapping.
    fn next(&self, x: usize, leaves: bool, p: Option<Pick>) -> Option<Pick> {
        let from = match p {
            None if leaves => return Some(NONE),
            None => 0,
            Some(NONE) if !leaves => return None,
            Some(p) => p.wrapping_add(1),
        };
        let can = at(&at(&self.can, x), usize::from(leaves));
        let hit = picks(can, from).find(|&p| self.may(x, p));
        hit.or((!leaves).then_some(NONE))
    }
    /// Whether the cost that pick `p` is for still takes an object, such as `me`.
    fn may(&self, me: usize, p: Pick) -> bool {
        let Some(u) = user(p) else {
            let k = usize::from(p - PLAY);
            return at(&self.play, k) < self.play_take(k).0;
        };
        let (u, k) = (usize::from(u), usize::from(p % 4));
        if p % 4 == SELF {
            return true;
        }
        let a = at(self.q.uses, u);
        let most = if a.tap || a.leaves {
            1
        } else {
            u16::from(a.most)
        };
        u16::from(at(&at(&self.got, u), k)) < most * u16::from(self.take(u, k).0)
            && self.hopes(me, u)
    }
    /// Whether what is given to ability `u`'s cost can still be of use: its source is neither used
    /// for something else already nor needed by another ability that was given something (CR
    /// 118.3). Else every payment below is one that `u` or the other cannot be activated in. The
    /// uses of `me`, the object asked about, are not settled yet.
    fn hopes(&self, me: usize, u: usize) -> bool {
        let a = at(self.q.uses, u);
        if !(a.tap || a.leaves) {
            return true;
        }
        let x = usize::from(a.obj);
        let free = |p: Pick| x == me || self.open >> (x & 31) & 1 != 0 || p == own(u);
        if a.tap && !free(self.tap_of(x)) || a.leaves && !free(self.leave_of(x)) {
            return false;
        }
        let (first, n) = self.block(x);
        (first..first + n).all(|v| {
            let b = at(self.q.uses, v);
            v == u || !(a.tap && b.tap || a.leaves && b.leaves) || at(&self.got, v) == [0; TAKES]
        })
    }

    /// Whether ability `u` can be activated at all: its object is where it works, and its mana cost
    /// has no type that nothing makes.
    fn lives(&self, u: usize) -> bool {
        self.works(at(self.q.uses, u).obj.into()) && self.dead >> (u & 63) & 1 == 0
    }

    /// Reads the costs.
    fn costs(&mut self) {
        for u in 0..self.q.uses.len() {
            let c = core::array::from_fn(|k| self.read(u, k));
            put(&mut self.cost, u, c);
            let most = self.limit(&at(self.q.uses, u));
            put(&mut self.cap, u, most);
        }
    }

    /// Makes ready what only a search needs: the abilities that are out, the objects' order, the
    /// sets of objects costs take, and what each object could be used for.
    fn ready(&mut self) {
        if self.fees {
            self.kill();
        }
        self.arrange();
        if self.q.uses.iter().flat_map(|u| &u.takes).any(|t| t.n > 0) {
            self.kinds();
        }
        let q = self.q;
        let put = |can: &mut [[Picks; 2]; OBJS], (n, from, how): (u8, u32, How), p: Pick| {
            let from = if how == How::Yard {
                from & q.yard
            } else {
                from
            };
            for x in bits(if n > 0 { from } else { 0 }) {
                let to = can
                    .get_mut(x)
                    .and_then(|c| c.get_mut(usize::from(how != How::Tap)));
                if let Some(w) = to.and_then(|c| c.get_mut(usize::from(p / 128))) {
                    *w |= 1 << (p % 128);
                }
            }
        };
        for (u, a) in q.uses.iter().enumerate() {
            if !self.lives(u) {
                continue;
            }
            for k in 0..TAKES {
                let t = self.take(u, k);
                put(&mut self.can, t, part(u, k));
            }
            let me = 1 << (a.obj & 31);
            if a.tap && q.tapped & me == 0 {
                put(&mut self.can, (1, me, How::Tap), own(u));
            }
            if a.leaves {
                put(&mut self.can, (1, me, How::Leave), own(u));
            }
        }
        for k in 0..q.own.len() {
            let t = self.play_take(k);
            put(&mut self.can, t, PLAY + k as u8);
        }
    }

    /// Whether the two picks of one object go together: an ability that taps and moves its source
    /// does both, and what is tapped as the total is paid does not leave for mana before (CR
    /// 601.2g, 601.2h).
    fn agree(&self, tap: Pick, leave: Pick) -> bool {
        let both = |p: Pick| {
            user(p).filter(|_| p % 4 == SELF).is_some_and(|u| {
                let a = at(self.q.uses, u.into());
                a.tap && a.leaves
            })
        };
        if both(tap) || both(leave) {
            return tap == leave;
        }
        let late = match user(tap) {
            Some(u) => at(self.q.uses, u.into()).late,
            None => tap != NONE,
        };
        !(late && user(leave).is_some())
    }

    fn mark(&mut self, p: Pick, up: bool) {
        match user(p) {
            Some(u) if p % 4 != SELF => {
                if let Some(g) = self.got.get_mut(usize::from(u)) {
                    bump(g, usize::from(p % 4), up);
                }
            }
            None if p != NONE => bump(&mut self.play, usize::from(p - PLAY), up),
            _ => {}
        }
    }

    /// Gives object `k` of the order each pair of uses in turn, and the rest theirs.
    fn object(&mut self, k: usize, plan: &mut Plan) -> bool {
        self.nodes += 1;
        if self.nodes > self.most {
            self.stop = Some(Why::Budget);
        }
        if self.stop.is_some() || !self.bound() {
            return false;
        }
        if k == self.n {
            return self.times(0, self.q.life, plan);
        }
        let x = usize::from(at(&self.order, k));
        self.open &= !(1 << x);
        let mut leave = self.next(x, true, None);
        while let Some(l) = leave {
            put(&mut self.leave, x, l);
            self.mark(l, true);
            let mut tap = self.next(x, false, None);
            while let Some(t) = tap {
                put(&mut self.tap, x, t);
                if self.agree(t, l) {
                    self.mark(t, true);
                    if self.after(k, x, plan) {
                        return true;
                    }
                    self.mark(t, false);
                }
                tap = self.next(x, false, Some(t)).filter(|_| self.stop.is_none());
            }
            self.mark(l, false);
            leave = self.next(x, true, Some(l)).filter(|_| self.stop.is_none());
        }
        put(&mut self.tap, x, NONE);
        put(&mut self.leave, x, NONE);
        self.open |= 1 << x;
        false
    }

    /// Gives object `x`, number `k` of the order, each graveyard cost it can pay once its other
    /// uses put it there, and the rest theirs.
    fn after(&mut self, k: usize, x: usize, plan: &mut Plan) -> bool {
        // Only a card that a mana ability puts there pays a graveyard cost here.
        let there = self.yards && self.buries(self.leave_of(x));
        let mut yard = Some(NONE);
        while let Some(y) = yard {
            put(&mut self.yard, x, y);
            if self.in_turn(k) {
                self.mark(y, true);
                if self.object(k + 1, plan) {
                    return true;
                }
                self.mark(y, false);
            }
            let more = there && self.stop.is_none();
            yard = if more { self.buried(x, y) } else { None };
        }
        put(&mut self.yard, x, NONE);
        false
    }

    /// The most often `a` can be activated, whatever its cost takes: 0 for one whose object is not
    /// where it works.
    fn limit(&self, a: &Use) -> u32 {
        if !self.works(a.obj.into()) {
            return 0;
        }
        let mut n = u32::from(a.most);
        if self.loose && self.q.fed && a.takes.iter().any(|t| t.n > 0 && t.how == How::Yard) {
            // A graveyard cost took something once, and there are no more objects than this.
            n = n.min(OBJS as u32);
        }
        match a.life {
            0 => n,
            c => n.min(self.q.life / u32::from(c)),
        }
    }

    /// The most often ability `u` can still be activated.
    fn most(&self, u: usize) -> u32 {
        let (Some(a), Some(cost), Some(got)) =
            (self.q.uses.get(u), self.cost.get(u), self.got.get(u))
        else {
            return 0;
        };
        let mut n = if self.dead >> (u & 63) & 1 == 0 {
            at(&self.cap, u)
        } else {
            0
        };
        if n == 0 {
            return 0;
        }
        if a.tap || a.leaves {
            let me = usize::from(a.obj);
            let open = self.open >> (me & 31) & 1 != 0;
            let tapped =
                !a.tap || self.tap_of(me) == own(u) || (open && self.q.tapped >> me & 1 == 0);
            let left = !a.leaves || self.leave_of(me) == own(u) || open;
            if !(tapped && left) {
                return 0;
            }
            n = n.min(1);
        }
        for (&(each, from, _), &got) in cost.iter().zip(got) {
            if each > 0 {
                let have = u32::from(got) + (from & self.open).count_ones();
                n = n.min(have / u32::from(each));
            }
        }
        n
    }

    /// Whether the total could still be paid if every object without its uses could be used for
    /// everything at once.
    fn bound(&self) -> bool {
        let mut most = [0; USES];
        self.enough(&mut most) && self.spares(&most)
    }

    /// [`Self::bound`] but for what [`Self::spares`] counts, and into `most` how often each
    /// ability could still be activated.
    fn enough(&self, most: &mut [u32; USES]) -> bool {
        for k in 0..self.q.own.len() {
            let (n, from, _) = self.play_take(k);
            if u32::from(at(&self.play, k)) + (from & self.open).count_ones() < u32::from(n) {
                return false;
            }
        }
        let mut sum = self.pool;
        // The object whose abilities are read, and what the best of its `{T}` abilities makes.
        let (mut tap, mut of) = (None::<Gain>, u8::MAX);
        let uses = self.q.uses.iter().zip(&self.gain).zip(most);
        for (u, ((a, g), m)) in uses.enumerate() {
            let n = self.most(u);
            *m = n;
            if a.obj != of {
                if let Some(tap) = tap.take() {
                    sum.add(&tap, 1);
                }
                of = a.obj;
            }
            if endless(self.q, a) {
                continue;
            }
            if n == 0 && at(&self.got, u) != [0; TAKES] {
                // Something was given to a cost that can no longer be paid.
                return false;
            }
            if !a.tap {
                sum.add(g, n);
            } else if n > 0 {
                match &mut tap {
                    Some(tap) => tap.most(g),
                    None => tap = Some(*g),
                }
            } else if self.tap_of(of.into()) == own(u) {
                // Tapped for a cost that can no longer be paid.
                return false;
            }
        }
        if let Some(tap) = tap {
            sum.add(&tap, 1);
        }
        if self.fees {
            // Mana the total does not admit can pay the mana costs in place of other mana.
            sum.all += sum.bound;
            self.turned(&mut sum);
        }
        sum.all += self.dug();
        let t = &self.q.total;
        let typed = (0..=SNOW).all(|i| at(&sum.of, i) >= u32::from(at(t, i)));
        let need = t.iter().map(|&n| u32::from(n)).sum();
        typed && sum.all >= need
    }

    /// Adds what the abilities only their mana cost limits can turn the units of `sum` into: no
    /// more units, of other types.
    fn turned(&self, sum: &mut Gain) {
        for (u, a) in self.q.uses.iter().enumerate() {
            if endless(self.q, a) && self.works(a.obj.into()) {
                let g = Gain {
                    all: 0,
                    raw: 0,
                    bound: 0,
                    ..at(&self.gain, u)
                };
                let each = fee_of(self.q, a).map_or(1, |f| f.units());
                sum.add(&g, self.most(u).min(sum.raw / each));
            }
        }
    }

    /// The generic pips delve pays (CR 702.66a): the graveyard cards given to no cost, and what a
    /// mana ability's cost put there before.
    pub(super) fn dug(&self) -> u32 {
        let there = |&x: &usize| {
            let l = self.leave_of(x);
            let there = match l {
                NONE => self.q.yard >> x & 1 != 0,
                _ if user(l).is_some() => self.buries(l),
                _ => self.loose,
            };
            self.open >> x & 1 != 0 || (there && self.yard_of(x) == NONE)
        };
        bits(self.q.delve & !self.q.gone).filter(there).count() as u32
    }

    /// Settles how often each ability from `u` on is activated with `life` left to pay for them,
    /// then asks whether that pays.
    fn times(&mut self, u: usize, life: u32, plan: &mut Plan) -> bool {
        if u == self.q.uses.len() {
            return self.leaf(life, plan);
        }
        let (a, n) = (at(self.q.uses, u), self.most(u).min(u8::MAX.into()) as u8);
        if endless(self.q, &a) {
            // `fees` finds how often.
            return self.times(u + 1, life, plan);
        }
        let whole = |k: usize| {
            let (each, ..) = self.take(u, k);
            each == 0 || at(&at(&self.got, u), k) == each.saturating_mul(n)
        };
        if !(0..TAKES).all(whole) {
            return false;
        }
        // What the life left allows, the others before it settled.
        let paid = life.checked_div(a.life.into()).unwrap_or(u32::MAX);
        let most = n.min(paid.min(u8::MAX.into()) as u8);
        // Life or mana that pays for mana the total does not need is what another ability lacks.
        let costs = a.life > 0 || a.fee > 0;
        let low = if costs && self.unbound(u) { 0 } else { n };
        for r in (low..=most).rev() {
            // The first is part of the node that led here.
            self.tries += u32::from(r < most);
            if self.tries > self.most {
                self.stop = Some(Why::Budget);
                break;
            }
            put(&mut self.reps, u, r);
            if self.times(u + 1, life - u32::from(a.life) * u32::from(r), plan) {
                return true;
            }
            if self.stop.is_some() {
                break;
            }
        }
        false
    }

    /// Asks whether the times settled on pay, `life` being left after them.
    fn leaf(&mut self, life: u32, plan: &mut Plan) -> bool {
        // An object goes nowhere for an ability that is not activated; the payment without that
        // use is asked about too.
        let idle = |x: usize| {
            let u = user(self.leave_of(x)).map(usize::from);
            u.is_some_and(|u| at(&self.reps, u) == 0)
        };
        if (0..OBJS).any(idle) {
            return false;
        }
        if self.fees && fees::asked(self) {
            return fees::settle(self, life, plan) && self.write(plan);
        }
        if !self.ask() {
            return false;
        }
        let (mut s, mut generic) = (Supply::of(self.q.pool), self.dug());
        for (u, &r) in self.q.uses.iter().zip(&self.reps) {
            generic += u32::from(u.add.generic) * u32::from(r);
            if !fill(&mut s, &u.add, r) {
                self.stop = Some(Why::Room);
                return false;
            }
        }
        plan.len = 0;
        if !matched(self.q, &s, generic) {
            return false;
        }
        let ok = super::order::steps(self, plan);
        self.doubt |= !ok && fees::paired(self);
        ok && self.write(plan)
    }

    /// Whether one more payment may be asked about; the search stops when not.
    pub(super) fn ask(&mut self) -> bool {
        if u32::from(self.leaves) == self.most.min(BUDGET.into()) {
            self.stop = Some(Why::Budget);
            return false;
        }
        self.leaves += 1;
        true
    }

    /// Writes what the play's own cost takes into `plan`.
    fn write(&self, plan: &mut Plan) -> bool {
        let of = |k: usize| {
            let p = PLAY + k as u8;
            let has = |&x: &usize| [self.tap_of(x), self.leave_of(x), self.yard_of(x)].contains(&p);
            (0..OBJS).filter(has).fold(0, |s, x| s | 1u32 << x)
        };
        plan.own = core::array::from_fn(of);
        true
    }
}

/// Adds `times` activations of `y` to `s`; whether it had room.
fn fill(s: &mut Supply, y: &Yield, times: u8) -> bool {
    for _ in 0..times {
        for w in y.words {
            if mana::count(w) == 0 {
                continue;
            }
            let key = mana::key_of(w);
            let room = |&c: &u32| mana::count(c) == 0 || mana::key_of(c) == key;
            if !s.cells.iter().any(room) {
                return false;
            }
            crate::mana::merge(&mut s.cells, w);
        }
        if !(0..y.n).all(|_| s.flex.push_counted(y.key, y.mask)) {
            return false;
        }
    }
    true
}

/// Whether `s` pays `q`'s total less `generic` generic pips.
fn matched(q: &Question<'_>, s: &Supply, generic: u32) -> bool {
    let mut t = q.total;
    if let Some(g) = t.get_mut(GENERIC) {
        *g = g.saturating_sub(u8::try_from(generic).unwrap_or(u8::MAX));
    }
    supply_pays(s, &t, q.admit)
}

/// Whether the pool and `steps` pay `q`'s total, its own costs taking `own`.
pub(super) fn pays(q: &Question<'_>, steps: &[Step], own: &[u32]) -> bool {
    let (mut s, mut generic) = (Supply::of(q.pool), 0);
    let mut fee = false;
    let mut there = q.yard & !q.gone;
    for t in steps {
        let u = super::use_of(q, t.by);
        generic += u32::from(u.add.generic) * u32::from(t.times);
        fee |= u.fee != 0;
        if !fill(&mut s, &u.add, t.times) {
            return false;
        }
        there |= u32::from(u.leaves) << (u.obj & 31);
        for (part, took) in u.takes.iter().zip(t.took) {
            match part.how {
                How::Leave => there |= took,
                // What an earlier step left out would have put there.
                How::Yard if took & !there != 0 => return false,
                How::Yard => there &= !took,
                _ => {}
            }
        }
    }
    for (part, took) in q.own.iter().zip(own) {
        if part.how == How::Yard && took & !there != 0 {
            return false;
        }
        there &= !took;
    }
    generic += (there & q.delve).count_ones();
    if fee {
        return flow::fits(q, steps, &[], false, generic) == Some(true);
    }
    matched(q, &s, generic)
}
