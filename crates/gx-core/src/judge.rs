//! `gx-core::judge`: whether a total can still be paid when an object has two uses (CR 601.2g,
//! 601.2h, 602.2b, 605.3a, 118.3), and a way to pay it.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! One pure function over a [`Question`]: it reads no store and writes nothing but the caller's
//! [`Plan`]. Its three callers differ only in what they put in the question: the listing gives a
//! position; the mana window the position after one more answer (that object in
//! [`Question::tapped`] or [`Question::gone`], its mana in [`Question::pool`]); automatic payment
//! takes the first step of the plan.
//!
//! Each object is tapped at most once and leaves at most once: for its own ability, for another
//! source's cost, or for the play's own cost. The search gives each object its two uses, cuts a
//! branch when a bound from above no longer pays, tries equal objects in one order, checks that
//! the uses can be put in an order (an object leaves after everything else it is used for), and
//! asks [`crate::mana::pays`] at the end. An ability that costs mana ([`Fee`]) is paid with mana
//! made before it, so where one is used the order is searched with the mana (`judge::fees`). What
//! the question leaves out ([`Question::more`]) and a search past [`BUDGET`] turn a no into
//! [`Answer::Unknown`], never the other way. A search that gave up is counted once more: where
//! what is left to tap is too little whatever it is used for, the answer is a no (`judge::count`).

use gx_prog::spell::Pips;
use gx_state::event::mana;

mod count;
mod fees;
mod flow;
mod order;
mod search;

/// Objects a question may name.
pub const OBJS: usize = 32;
/// Mana abilities a question may name.
pub const USES: usize = 48;
/// A [`Use::tag`] that names no one ability: the use stands for a row of each colour, or for a way
/// to help pay that is no ability.
pub const MANY: u8 = u8::MAX;
/// The most parts of one mana ability's cost that take other objects.
pub const TAKES: usize = 2;
/// The most parts of the play's own cost that take objects.
pub const OWN: usize = 4;
/// Different mana costs of mana abilities a question may name.
pub const FEES: usize = 16;
/// [`Use::most`] of an ability nothing but its mana cost limits.
pub const NO_LIMIT: u8 = u8::MAX;
/// Payments one search asks the matcher about before it gives up.
pub const BUDGET: u16 = 256;
/// Steps a plan may hold.
pub const STEPS: usize = USES + 2 * OBJS;

pub(crate) use search::WORK;

/// What a cost does to an object it takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    /// Taps it (CR 701.26a).
    #[default]
    Tap,
    /// Moves it into the graveyard: a sacrifice, a discard (CR 701.21a, 701.9a).
    Leave,
    /// Moves it away, but not there: an exile from the hand (CR 406.2).
    Exile,
    /// Moves a graveyard card away (CR 406.2), one there or one a mana ability of the same
    /// payment put there before (CR 601.2g).
    Yard,
}

/// `n` of the objects `from` (a bit each), taken by one part of a cost: for [`How::Yard`] of
/// those in the graveyard and those that go there when they are given up, else of those that are
/// not there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Take {
    pub from: u32,
    pub n: u8,
    pub how: How,
}

/// The mana one activation adds: up to two mana words, and `n` units of `key` that can each be
/// any type in `mask` (CR 106.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Yield {
    pub words: [u32; 2],
    pub key: u16,
    pub mask: u8,
    pub n: u8,
    /// Units that pay a generic pip and nothing else, and are no mana (CR 702.126a).
    pub generic: u8,
}

impl Yield {
    /// This with one picked unit of type `k`; `None` when `words` has no room for it.
    fn settle(mut self, k: u8) -> Option<Self> {
        let key = mana::key(mana::class(self.key), k, mana::attr(self.key));
        let of = |w: &&mut u32| mana::count(**w) == 0 || mana::key_of(**w) == key;
        let same = self
            .words
            .iter()
            .position(|&w| mana::count(w) != 0 && mana::key_of(w) == key);
        let w = match same {
            Some(i) => self.words.get_mut(i)?,
            None => self.words.iter_mut().find(of)?,
        };
        *w = u32::from(key) | (u32::from(mana::count(*w)) + 1) << 16;
        self.n = self.n.checked_sub(1)?;
        Some(self)
    }

    /// The units of mana it adds.
    pub(crate) fn units(&self) -> u32 {
        let words = self.words.iter().map(|&w| u32::from(mana::count(w)));
        words.sum::<u32>() + u32::from(self.n)
    }
}

/// The mana one activation of a mana ability costs (CR 602.1a, 602.2b).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fee {
    pub pips: Pips,
    /// The types of one more pip that any of them pays (a hybrid symbol, CR 107.4e); 0 for none.
    pub either: u8,
    /// The restricted mana it admits (CR 106.6).
    pub admit: u128,
}

impl Fee {
    /// The units it takes.
    fn units(&self) -> u32 {
        let pips = self.pips.iter().map(|&n| u32::from(n));
        pips.sum::<u32>() + u32::from(self.either != 0)
    }
}

/// A mana ability of an object, or a way to help pay with it. Those of one object stand together
/// in [`Question::uses`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Use {
    /// The object whose ability it is.
    pub obj: u8,
    /// The caller's name for it: an ability index, or [`MANY`]; the judge does not read it.
    pub tag: u8,
    /// The object whose effect alone gives it, counted from 1; 0 for an ability of its own. It is there
    /// for as long as that object is (CR 611.3b).
    pub needs: u8,
    /// The object whose effect alone gives its own object haste, counted from 1, where its `{T}` needs
    /// that (CR 302.6); 0 for none. It is there for as long as that object is, too.
    pub quick: u8,
    /// Its cost has `{T}`.
    pub tap: bool,
    /// Its cost moves its own source away.
    pub leaves: bool,
    /// It is made while the total is paid, after every mana ability: a tap for convoke or
    /// improvise (CR 702.51a, 702.126a, 601.2h). Its object cannot leave for mana before.
    pub late: bool,
    /// The life it costs.
    pub life: u16,
    /// The life its effect takes besides, at most ([`u16::MAX`]: any amount). The judge does not
    /// count it: it has not to be there, as a cost has (CR 119.4).
    pub hurts: u16,
    /// The life its effect leaves its player more than before at most, its cost left out. The judge
    /// does not count it either: the caller asks again with more life (`control::question::gain`).
    pub gives: u16,
    /// The mana it costs: a place in [`Question::fees`], counted from 1; 0 for none.
    pub fee: u8,
    /// How often it can be activated: 1 for an ability limited to once, more for counters to
    /// remove, [`NO_LIMIT`] when only the mana it costs limits it. Two abilities that share one limit are no question for the judge.
    pub most: u8,
    /// What its cost takes besides its source (`n` 0: nothing).
    pub takes: [Take; TAKES],
    pub add: Yield,
}

impl Use {
    /// The other objects that have to stay for it ([`Self::needs`], [`Self::quick`]), as a bitmask.
    pub(crate) fn giver(&self) -> u32 {
        let bit = |x: u8| x.checked_sub(1).map_or(0, |x| 1 << (x & 31));
        bit(self.needs) | bit(self.quick)
    }

    /// Whether each activation takes something besides mana that it cannot take again: its `{T}`, an
    /// object, or one of so many times.
    pub(crate) fn uses_up(&self) -> bool {
        self.tap || self.leaves || self.most != NO_LIMIT || self.takes.iter().any(|t| t.n > 0)
    }
}

/// What is asked: a position and a play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question<'a> {
    /// The mana in the pool.
    pub pool: [u32; mana::CELLS],
    /// The life the seat can pay, less what the play itself costs (0 when it can pay none).
    pub life: u32,
    /// The locked total (CR 601.2f), and the restricted mana it admits (CR 106.6).
    pub total: Pips,
    pub admit: u128,
    /// The mana abilities the seat can activate, those of one object together.
    pub uses: &'a [Use],
    /// The mana costs of those abilities ([`Use::fee`]).
    pub fees: &'a [Fee],
    /// What the play's own cost takes, a source its `{T}` taps or its cost sacrifices included.
    pub own: &'a [Take],
    /// The objects that cannot be tapped (any more), and those that are gone.
    pub tapped: u32,
    pub gone: u32,
    /// The objects that are cards in the graveyard (what a mana ability put there before among
    /// them; none of their abilities work), and those that pay one generic pip each if
    /// they are there when the total is paid (delve, CR 702.66a): the cards there, and what a
    /// cost can put there.
    pub yard: u32,
    pub delve: u32,
    /// Whether the total can be paid with delve at all: `delve` is empty too while no card is there.
    pub delves: bool,
    /// Whether an effect gives an object an ability: only then has a use a giver ([`Use::needs`]).
    pub given: bool,
    /// Whether a mana ability can put a card into the graveyard that a [`How::Yard`] take could
    /// take and does not name. What the play's own cost puts there comes after every mana ability
    /// (CR 601.2g, 601.2h): only that cost and delve can take it.
    pub fed: bool,
    /// Whether the question leaves out something that could only help to pay (a
    /// "tapped for mana" trigger). What could also hurt is no question
    /// for the judge: the caller does not ask.
    pub more: bool,
}

/// Why a question has no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// [`Question::more`], and nothing in the question pays.
    More,
    /// Only cards the payment itself puts into the graveyard could pay ([`Question::fed`], and
    /// for delve those the play's own cost puts there).
    Fed,
    /// The search spent [`BUDGET`].
    Budget,
    /// Which of two objects a cost takes first was not tried both ways.
    Order,
    /// Too many objects, abilities or kinds of mana for the fixed arrays.
    Room,
    /// The caller's (`control::question`): the plan pays life and takes mana from an ability that
    /// also loses life or deals damage.
    Hurt,
    /// The caller's (`control::question::gain`): the payment can be finished, with life that its
    /// mana abilities give.
    Gain,
    /// The caller's (`control::question::Partial`): something pays, but the question does not hold
    /// every cost and limit of the payment.
    Partial,
    /// The abilities of one object do not stand together ([`Question::uses`]): whoever wrote the
    /// question is wrong, and the search would count one object's uses for another's.
    Apart,
}

/// The judge's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The total can be paid, by the [`Plan`].
    Yes,
    /// No order of the abilities in the question pays the total.
    No,
    Unknown(Why),
}

/// `times` activations of ability `by` ([`Question::uses`]), in a row, and the objects each part
/// of its cost takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub by: u8,
    pub times: u8,
    pub took: [u32; TAKES],
}

/// A way to pay, in an order the rules allow: the steps, then the play's own costs.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    steps: [Step; STEPS],
    len: u8,
    /// The objects each part of the play's own cost takes.
    pub own: [u32; OWN],
    /// Payments the matcher was asked about.
    pub leaves: u16,
    /// The steps the searches made, each with work of a bounded size.
    pub nodes: u32,
}

impl Plan {
    /// Nothing planned.
    pub const NONE: Self = Self {
        steps: [Step {
            by: 0,
            times: 0,
            took: [0; TAKES],
        }; STEPS],
        len: 0,
        own: [0; OWN],
        leaves: 0,
        nodes: 0,
    };

    /// The steps, first to last.
    pub fn steps(&self) -> &[Step] {
        self.steps.get(..usize::from(self.len)).unwrap_or(&[])
    }

    fn push(&mut self, s: Step) -> bool {
        let slot = self.steps.get_mut(usize::from(self.len));
        self.len += u8::from(slot.is_some());
        slot.map(|t| *t = s).is_some()
    }

    /// The mana that step `i`, made once, is to add: that of its ability, each unit whose type is
    /// picked settled to one with which the plan still pays. `None` when no types were found, or
    /// they are more kinds than a [`Yield`] holds.
    pub fn settled(&self, q: &Question<'_>, i: usize) -> Option<Yield> {
        let (step, mut t) = (*self.steps().get(i)?, *self);
        let u = use_of(q, step.by);
        if u.add.n == 0 {
            return Some(u.add);
        }
        // The activation as an ability of its own beside the others, before the rest of the step.
        let mut uses = [Use::default(); USES + 1];
        let n = q.uses.len();
        uses.get_mut(..n)?.copy_from_slice(q.uses);
        if step.times > 1 {
            let len = usize::from(t.len);
            if len >= STEPS {
                return None;
            }
            t.steps.copy_within(i..len, i + 1);
            t.len += 1;
            t.steps.get_mut(i + 1)?.times -= 1;
            t.steps.get_mut(i)?.took = [0; TAKES];
        }
        let first = t.steps.get_mut(i)?;
        (first.by, first.times) = (u8::try_from(n).ok()?, 1);
        let mut add = u.add;
        while add.n > 0 {
            let mut fits = |k: u8| {
                let next = add.settle(k).filter(|_| add.mask >> k & 1 != 0)?;
                *uses.get_mut(n)? = Use { add: next, ..u };
                let uses = uses.get(..=n)?;
                search::pays(&Question { uses, ..*q }, t.steps(), &t.own).then_some(next)
            };
            add = (0..mana::TYPES as u8).find_map(&mut fits)?;
        }
        Some(add)
    }

    /// Names each ability by its place in another question, `to` of its place in this one.
    pub(crate) fn rename(&mut self, to: &[u8; USES]) {
        let len = usize::from(self.len);
        for s in self.steps.iter_mut().take(len) {
            s.by = to.get(usize::from(s.by)).copied().unwrap_or(s.by);
        }
    }

    /// Leaves out every step the payment does not need, first those that cost an object or life:
    /// what is left still pays `q`, in the same order. For a caller that carries the plan out.
    pub fn thin(&mut self, q: &Question<'_>) {
        // A step can be needed only for one that is left out after it, so it is tried again.
        while self.thinner(q) {}
    }

    /// One pass of [`Self::thin`]: whether it left out an activation.
    fn thinner(&mut self, q: &Question<'_>) -> bool {
        let mut any = false;
        for costly in [true, false] {
            for i in (0..usize::from(self.len)).rev() {
                let Some(&s) = self.steps.get(i) else {
                    continue;
                };
                let (u, took) = (use_of(q, s.by), s.took != [0; TAKES]);
                if costly != (u.leaves || u.life != 0 || took) {
                    continue;
                }
                let mut t = *self;
                t.steps.copy_within(i + 1.., i);
                t.len -= 1;
                let mut fits = search::pays(q, t.steps(), &t.own);
                if !fits && s.times > 1 && !took {
                    t = *self;
                    if let Some(x) = t.steps.get_mut(i) {
                        x.times -= 1;
                    }
                    fits = search::pays(q, t.steps(), &t.own);
                }
                if fits {
                    (*self, any) = (t, true);
                }
            }
        }
        any
    }
}

/// Ability `i` of `q`; one that does nothing past the end.
fn use_of(q: &Question<'_>, i: u8) -> Use {
    q.uses.get(usize::from(i)).copied().unwrap_or_default()
}

impl Question<'_> {
    /// Whether the object of `u` is not where its abilities work.
    fn shut(&self, u: &Use) -> bool {
        (self.gone | self.yard) >> (u.obj & 31) & 1 != 0
    }
}

/// The mana ability `u` of `q` costs, if it costs any.
fn fee_of(q: &Question<'_>, u: &Use) -> Option<Fee> {
    let i = usize::from(u.fee).checked_sub(1)?;
    q.fees.get(i).copied().filter(|f| f.units() > 0)
}

/// Whether nothing but its mana cost limits `u`: no object and no use of its own.
fn endless(q: &Question<'_>, u: &Use) -> bool {
    !u.uses_up() && fee_of(q, u).is_some()
}

/// Whether objects `x` and `y` of `q` can change places in every payment: what is said of a payment
/// without the one holds without the other.
pub(crate) fn alike(q: &Question<'_>, x: usize, y: usize) -> bool {
    let block = |x: usize| {
        let mine = |u: &&Use| usize::from(u.obj) == x;
        let first = q.uses.iter().position(|u| mine(&u)).unwrap_or(0);
        (x, (first, q.uses.iter().filter(mine).count()))
    };
    let both = |s: u32| s >> x & 1 == s >> y & 1;
    x < OBJS && y < OBJS && both(q.gone) && search::equal(q, block(x), block(y))
}

/// Whether `q` can be paid, and into `plan` how (CR 601.2g, 601.2h, 605.3a). `plan` is only
/// meaningful after a yes, but for [`Plan::leaves`] and [`Plan::nodes`].
pub fn judge(q: &Question<'_>, plan: &mut Plan) -> Answer {
    judge_in(q, WORK, plan)
}

/// [`judge`] with a search that spends at most `work` ([`WORK`]), for a caller that asks several
/// questions at once.
pub(crate) fn judge_in(q: &Question<'_>, work: u32, plan: &mut Plan) -> Answer {
    if !together(q.uses) {
        return Answer::Unknown(Why::Apart);
    }
    match once(q, work, plan) {
        Answer::Unknown(Why::Budget | Why::Order) if count::short(q) => Answer::No,
        Answer::Unknown(w @ (Why::Budget | Why::Order)) => by_colour(q, work, plan, w),
        a => a,
    }
}

/// Whether the abilities of each object stand together in `uses`.
fn together(uses: &[Use]) -> bool {
    let (mut seen, mut last) = (0u32, None);
    uses.iter().all(|u| {
        let new = last != Some(u.obj);
        let again = new && seen >> (u.obj & 31) & 1 != 0;
        (seen, last) = (seen | 1 << (u.obj & 31), Some(u.obj));
        !again
    })
}

/// Asks `q` again when it ended with `why`, a source that picks the type of its one unit as an
/// ability for each type: that has more to try, but a type fixed early rules more out.
#[cold]
#[inline(never)]
fn by_colour(q: &Question<'_>, work: u32, plan: &mut Plan, why: Why) -> Answer {
    let (mut uses, mut of, mut n) = ([Use::default(); USES], [0u8; USES], 0);
    for (i, u) in q.uses.iter().enumerate() {
        let once = u.tap || u.leaves;
        let picks = u.add.n == 1 && u.add.units() == 1 && u.fee == 0 && (once || eats(u));
        let types = if picks { u.add.mask } else { 1 };
        for k in (0..mana::TYPES as u8).filter(|k| types >> k & 1 != 0) {
            let one = if picks { u.add.settle(k) } else { Some(u.add) };
            let (Some(add), Some(to), Some(by)) = (one, uses.get_mut(n), of.get_mut(n)) else {
                return Answer::Unknown(why);
            };
            (*to, *by, n) = (Use { add, ..*u }, i as u8, n + 1);
        }
    }
    let (leaves, nodes) = (plan.leaves, plan.nodes);
    if n == q.uses.len() {
        return Answer::Unknown(why);
    }
    let uses = uses.get(..n).unwrap_or(&[]);
    let a = once(&Question { uses, ..*q }, work / 2, plan);
    plan.leaves = plan.leaves.saturating_add(leaves);
    plan.nodes = plan.nodes.saturating_add(nodes);
    let len = usize::from(plan.len);
    for s in plan.steps.iter_mut().take(len) {
        s.by = of.get(usize::from(s.by)).copied().unwrap_or(s.by);
    }
    match a {
        Answer::Unknown(_) => Answer::Unknown(why),
        a => a,
    }
}

/// Whether the objects `u` takes are all that limits it, so that an ability for each type shares
/// that limit with the others: a limit of its own, such as once a turn, each would have whole.
fn eats(u: &Use) -> bool {
    let most = |t: &Take| t.from.count_ones().checked_div(t.n.into());
    let here = |t: &&Take| t.how != How::Yard;
    let most = u.takes.iter().filter(here).filter_map(most).min();
    most.is_some_and(|n| n <= u.most.into())
}

/// [`judge`] for the abilities as they stand.
fn once(q: &Question<'_>, work: u32, plan: &mut Plan) -> Answer {
    (plan.len, plan.own) = (0, [0; OWN]);
    (plan.leaves, plan.nodes) = (0, 0);
    let fits = |u: &Use| usize::from(u.obj) < OBJS && usize::from(u.fee) <= q.fees.len();
    let long = q.uses.len() > USES || q.own.len() > OWN || q.fees.len() > FEES;
    if long || !q.uses.iter().all(fits) {
        return Answer::Unknown(Why::Room);
    }
    let a = search::run(q, false, work, plan);
    if a != Answer::No {
        return a;
    }
    // The search has no limit for one that adds two or more units, and leaves it out.
    let grows = |u: &Use| endless(q, u) && u.add.units() > 1;
    if q.more || q.uses.iter().any(grows) {
        return Answer::Unknown(Why::More);
    }
    // A no stands when even a graveyard with a card for every cost that could get one does not pay.
    let any = |t: &[Take], how: How| t.iter().any(|t| t.n > 0 && t.how == how);
    let sources = q.fed && q.uses.iter().any(|u| any(&u.takes, How::Yard));
    let own = any(q.own, How::Yard) && (q.fed || any(q.own, How::Leave));
    if !sources && !own && (!q.delves || q.own.is_empty()) {
        return a;
    }
    match search::run(q, true, work, plan) {
        Answer::Yes => Answer::Unknown(Why::Fed),
        a => a,
    }
}
