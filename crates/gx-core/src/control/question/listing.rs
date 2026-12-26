//! `gx-core::control::question::listing`: what one listing of a seat's plays may spend on the
//! payment judge, whoever asks (CR 601.2g, 602.2b, 605.3a; #6704, #6782).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! A listing asks about one play after another, and a question the judge can't answer costs the
//! most. So the questions of a listing share four times what one question has ([`WORK`]), and each
//! play has the same part of it: the board says how many could be asked ([`askers`]), not how many
//! were, so no answer depends on which play is asked about first. Past its part a question ends as
//! one the judge does not know, and the caller lists what it would list without the judge. How far
//! a search gets with its part can depend on the order of the permanents, as it can without a
//! listing.
//!
//! The pool and the mana abilities are the same for every play, so they are read once ([`over`]).

use gx_prog::filter::Filter;
use gx_prog::spell::{Ability, Pips};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::activate::question::fall::Fall;
use super::super::activate::question::freed::Freed;
use super::super::{Ctx, GameStore, StepError, activate, cast};
use super::{
    Answer, Asked, Change, Plan, Skip, Use, WORK, Way, Why, begin, closed, finish_of,
    help_left_apart,
};
use crate::judge::{How, Take};

/// The steps all questions of one listing may take together. One question takes [`WORK`] at most.
const LISTING: u32 = 4 * WORK;

/// What the questions about paid mana abilities may take in one listing: 1 each, and [`ANEW`] more
/// for one that reads the whole board anew.
const MANA: u32 = 16;

/// See [`MANA`].
const ANEW: u32 = 3;

/// What the questions of one listing share (`Env::judge`). Most listings ask nothing: beginning one
/// writes two small fields, and [`Kept`] is first written by the first question.
pub struct Listing {
    /// Inside a listing: the board does not change between two questions.
    on: bool,
    /// Whether `kept` is of this listing.
    live: bool,
    kept: Option<Kept>,
}

/// For whom and by which filter cards of graveyards were counted, and how many there are.
type Count = (u8, Filter, u32);

/// The counts kept: a choice of a colour is an ability for each, all with the same one.
const COUNTS: usize = 2;

/// What a listing keeps once it has asked something. `counts` and what a payment window asked are of no
/// listing: they last until they are written over, and are here so that a step that asks nothing never
/// writes them.
struct Kept {
    /// The pool and the mana abilities of a seat, with no cost to pay yet; and the same with some
    /// life owed already, for the last amount asked about. Outside a listing they hold the last two
    /// questions of payment windows: both are large, and every step makes room for them on its stack.
    read: [Held; 2],
    /// The last answers, the next one at place `n`.
    said: [Option<(Asker, bool)>; SAID],
    n: usize,
    /// The part of each question, once one was asked.
    part: Option<(u8, u32)>,
    /// The discard for mana that is tried, once one was looked for ([`fall`](activate::question::fall)).
    fall: Option<Option<Fall>>,
    /// The permanents given up for mana that are tried ([`freed`](activate::question::freed)).
    freed: Option<Freed>,
    /// What the questions about paid mana abilities took so far ([`Listing::asks_mana`]).
    mana: u32,
    /// The cards of graveyards counted while one question is read ([`Listing::count`]); `None` outside.
    counts: Option<[Option<Count>; COUNTS]>,
}

impl Kept {
    const fn new() -> Self {
        Self {
            read: [Held::Nothing; 2],
            said: [None; SAID],
            n: 0,
            part: None,
            fall: None,
            freed: None,
            mana: 0,
            counts: None,
        }
    }
}

/// What one of the two large places holds. Its tag is one byte: as wide as the alignment, which the
/// compiler may make it, it would also be where `Listing::kept` marks "nothing", and every step
/// writes that mark.
#[derive(Clone, Copy)]
#[repr(u8)]
enum Held {
    Nothing,
    /// A board as it was read: for which seat, and with how much life owed.
    Board((u8, u16), Result<Asked, Skip>),
    /// A question of a payment window without a yes, what was said, and what that left of what one
    /// question may cost ([`Listing::way`]).
    Open(Asked, Answer, u32),
}

/// The answers a listing keeps.
const SAID: usize = 16;

/// A question that has one answer in one listing: the slot, the face, which board it reads, and the
/// total it was given; of a cast paid its printed way (mode 0), the only ones whose answers are
/// kept. The slot and not the card: of two equal cards in a hand one can have another price, as a
/// commander, by its power, or by a modifier for that object alone (CR 601.2f, 903.3).
pub type Asker = (u16, u8, bool, Option<Pips>);

impl Listing {
    /// No listing.
    #[inline(always)]
    pub(in crate::control) const fn new() -> Self {
        Self {
            on: false,
            live: false,
            kept: None,
        }
    }

    /// Begins to read one question (`true`), in which the board does not change, or ends that.
    pub(in crate::control) fn count(&mut self, on: bool) {
        if on || self.counts() {
            self.held().counts = on.then_some([None; COUNTS]);
        }
    }

    /// Whether a question is being read that counts the cards of a graveyard.
    #[inline(always)]
    pub(in crate::control) const fn counts(&self) -> bool {
        matches!(
            &self.kept,
            Some(Kept {
                counts: Some(_),
                ..
            })
        )
    }

    /// How many cards of graveyards `f` counts for `seat`, if this question counted them.
    pub(in crate::control) fn counted(&self, seat: u8, f: &Filter) -> Option<u32> {
        let counts = self.kept.as_ref()?.counts.as_ref()?;
        let mut counts = counts.iter().flatten();
        counts.find(|c| (c.0, &c.1) == (seat, f)).map(|c| c.2)
    }

    /// Keeps that `f` counts `n` for `seat`; `f` reads nothing but cards of graveyards.
    pub(in crate::control) fn keep_count(&mut self, seat: u8, f: Filter, n: u32) {
        let counts = self.kept.as_mut().and_then(|k| k.counts.as_mut());
        let to = counts.and_then(|c| c.iter_mut().find(|c| c.is_none()));
        if let Some(to) = to {
            *to = Some((seat, f, n));
        }
    }

    /// [`Asked::way`] of `a` as it is. One window asks the same for its way out and for its list, each
    /// time with and without what counts a graveyard, and a question without a yes can take all it may
    /// cost. The answer depends on the question alone, so it holds for as long as this is kept.
    pub(in crate::control) fn way<'a>(&mut self, a: &'a Asked) -> Result<Way<'a>, (Answer, Purse)> {
        let held = self.kept.as_ref().map_or(&[][..], |k| &k.read);
        let known = held.iter().find_map(|h| match h {
            Held::Open(b, said, left) if b == a => Some((*said, *left)),
            _ => None,
        });
        if let Some((said, left)) = known {
            return Err((said, Purse::of(left)));
        }
        let (c, mut plan) = (Change::default(), Plan::NONE);
        let said = match a.after(&c, &mut plan) {
            Answer::Yes => match Way::new(a, &c, plan) {
                Some(way) => return Ok(way),
                None => Answer::Unknown(Why::Room),
            },
            said => said,
        };
        let left = WORK.saturating_sub(plan.nodes.saturating_mul(a.n as u32));
        let held = &mut self.held().read;
        *held = [Held::Open(*a, said, left), held[0]];
        Err((said, Purse::of(left)))
    }

    /// Begins a listing (`true`) or ends one: nothing read before is used again.
    #[inline(always)]
    pub(in crate::control) fn begin(&mut self, on: bool) {
        if !self.on && !on {
            return;
        }
        (self.on, self.live) = (on, false);
    }

    /// What this listing kept so far.
    fn kept(&self) -> Option<&Kept> {
        self.kept.as_ref().filter(|_| self.live)
    }

    /// Where all of it is kept, inside a listing or not.
    fn held(&mut self) -> &mut Kept {
        self.kept.get_or_insert_with(Kept::new)
    }

    /// Where this listing keeps what it reads and hears; `None` outside one.
    fn keeps(&mut self) -> Option<&mut Kept> {
        if !self.on {
            return None;
        }
        let live = self.live;
        self.live = true;
        let kept = self.held();
        if !live {
            (kept.said, kept.n, kept.part) = ([None; SAID], 0, None);
            (kept.fall, kept.freed, kept.mana) = (None, None, 0);
            kept.read.iter_mut().for_each(|r| *r = Held::Nothing);
        }
        Some(kept)
    }

    /// The answer to `q` in this listing, if it was asked: a list can be made twice (CR 601.2a).
    pub fn said(&self, q: &Asker) -> Option<bool> {
        let mut said = self.kept()?.said.iter().flatten();
        said.find(|(k, _)| k == q).map(|&(_, yes)| yes)
    }

    /// The discard for mana this listing looked for already; `Some(None)`: there is none.
    pub(in crate::control) fn fall(&self) -> Option<Option<Fall>> {
        self.kept()?.fall
    }

    /// Keeps what was found while the listing lasts.
    pub(in crate::control) fn keep_fall(&mut self, found: Option<Fall>) {
        if let Some(kept) = self.keeps() {
            kept.fall = Some(found);
        }
    }

    /// The permanents to give up that this listing looked for already.
    pub(in crate::control) fn freed(&self) -> Option<Freed> {
        self.kept()?.freed
    }

    /// Whether it looked and there are none.
    pub(in crate::control) fn nothing_freed(&self) -> bool {
        let freed = self.kept().and_then(|k| k.freed.as_ref());
        freed.is_some_and(|f| f[0].is_none())
    }

    /// Keeps them while the listing lasts.
    pub(in crate::control) fn keep_freed(&mut self, found: Freed) {
        if let Some(kept) = self.keeps() {
            kept.freed = Some(found);
        }
    }

    /// Lets the next questions read another board, as outside a listing; [`Self::back`] ends that.
    pub(in crate::control) const fn aside(&mut self) -> (bool, bool) {
        let was = (self.on, self.live);
        (self.on, self.live) = (false, false);
        was
    }

    /// The listing goes on with what it kept.
    pub(in crate::control) const fn back(&mut self, was: (bool, bool)) {
        (self.on, self.live) = was;
    }

    /// Whether the judge said yes to the cast of face `face` of the card in `slot`, at any price.
    pub fn found(&self, slot: u16, face: u8) -> bool {
        let said = self.kept().map_or(&[][..], |k| &k.said);
        said.iter()
            .flatten()
            .any(|(q, yes)| *yes && (q.0, q.1) == (slot, face))
    }

    /// Whether this listing still has `n` for a question about a mana ability begun with priority,
    /// which it then takes: getting one ready costs much on a crowded board, however little the judge
    /// may search. Outside a listing there is one question.
    pub(super) fn asks_mana(&mut self, n: u32) -> bool {
        let Some(kept) = self.keeps() else {
            return true;
        };
        let has = kept.mana + n <= MANA;
        kept.mana += if has { n } else { 0 };
        has
    }

    /// The list is made again from its start (CR 601.2a): what the first one asked takes nothing from it,
    /// so both have the same mana abilities, however far either was read.
    pub(in crate::control) fn again(&mut self) {
        if let Some(kept) = self.keeps() {
            kept.mana = 0;
        }
    }

    /// Keeps the answer to `q` while the listing lasts.
    pub fn keep(&mut self, q: Asker, yes: bool) {
        let Some(kept) = self.keeps() else { return };
        if let Some(to) = kept.said.get_mut(kept.n % SAID) {
            *to = Some((q, yes));
            kept.n += 1;
        }
    }
}

/// The payment of a play of `seat` that is not begun, as a question about the whole board that has
/// its part of what the listing may spend: `cost` writes the play's total and its own cost into it.
/// Outside a listing the board is read for it alone. With `mana` the play is this mana ability of the
/// permanent in that slot ([`closed`]).
///
/// A cost that takes life changes what the mana abilities are read as (CR 119.4): they are read
/// with that much life owed. One that gives up what an amount counts, or removes counters that a mana
/// ability could, is written first, and they are read after it (CR 106.4, 118.3).
pub fn over<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: Option<(u16, &Ability<'_>)>,
    mut cost: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, &mut Asked) -> Result<(), Skip>,
) -> Result<Asked, Skip> {
    #[cfg(debug_assertions)]
    crate::control::real::probe::here(cx, seat)?;
    let work = part(cx, seat)?;
    let (mut a, mut anew) = match with(cx, seat, 0, &mut cost) {
        Err(Skip::Room) => (Asked::new(), true),
        read => (read?, false),
    };
    if !anew
        && let Ok(life @ 1..) = u16::try_from(a.owed)
        && !a.as_often()
    {
        a = with(cx, seat, life, &mut cost)?;
    }
    anew |= a.owed > u16::MAX.into() && !a.as_often()
        || a.counts && activate::question::own_gives_up(&a) && !a.own_uncounted()
        || a.marked & a.unmarked.0 != 0;
    if anew {
        if mana.is_some() && !cx.env.judge.asks_mana(ANEW) {
            return Err(Skip::Room);
        }
        a = Asked::new();
        begin(cx, seat, &mut a)?;
        cost(cx, &mut a)?;
        finish_of(cx, seat, (None, mana), &mut a)?;
    } else {
        // What helps to pay the cost stands behind the mana abilities of the board.
        if !help_left_apart() {
            a.sort();
        }
        closed(cx, seat, (None, mana), &mut a)?;
    }
    a.work = work;
    Ok(a)
}

impl Asked {
    /// Whether all that the play's own cost could take away is what the cost of a mana ability could
    /// take away too: then it is in no count that was read, and a board read anew is the same.
    fn own_uncounted(&self) -> bool {
        let away = |t: &[Take]| {
            let t = t.iter().filter(|t| t.n != 0 && t.how != How::Tap);
            t.fold(0, |m, t| m | t.from)
        };
        let q = self.facts();
        let uses = q.uses.iter();
        let uses = uses.fold(0, |m, u| {
            m | away(&u.takes) | u32::from(u.leaves) << (u.obj & 31)
        });
        away(q.own) & !uses == 0
    }

    /// Whether each ability read before the life `owed` was can be activated as often now that it
    /// is: life is part of that only for one that can be repeated (`activate::question::times`).
    fn as_often(&self) -> bool {
        let (now, before) = (self.q.life, self.q.life.saturating_add(self.owed));
        let times = |have: u32, u: &Use| (have / u32::from(u.life)).clamp(1, 255);
        let mut uses = self.uses.iter().take(self.n);
        !self.short
            && uses.all(|u| u.life == 0 || u.tap || u.leaves || times(now, u) == times(before, u))
    }
}

/// [`board`] with `cost` written into it; without the mana of different colours where both have no
/// room together, as a board read anew leaves it out (`activate::question::sources`).
fn with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    life: u16,
    cost: &mut impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, &mut Asked) -> Result<(), Skip>,
) -> Result<Asked, Skip> {
    let mut a = board(cx, seat, life)?;
    match cost(cx, &mut a) {
        Err(Skip::Room) if a.apart() => {
            a = board(cx, seat, life)?.early();
            cost(cx, &mut a)?;
        }
        done => done?,
    }
    Ok(a)
}

/// The pool and the mana abilities of `seat` with `life` owed for a cost that is still to be
/// written, read once a listing.
fn board<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    life: u16,
) -> Result<Asked, Skip> {
    let (key, at) = ((seat, life), usize::from(life != 0));
    let kept = cx.env.judge.kept();
    if let Some(Held::Board(of, read)) = kept.and_then(|k| k.read.get(at))
        && *of == key
    {
        return *read;
    }
    let mut a = Asked::new();
    let read = begin(cx, seat, &mut a).and_then(|()| {
        a.owes_life(life);
        activate::question::sources(cx, seat, &mut a)
    });
    a.sort();
    a.ahead = life.into();
    let read = read.map(|()| a);
    if let Some(to) = cx.env.judge.keeps().and_then(|k| k.read.get_mut(at)) {
        *to = Held::Board(key, read);
    }
    read
}

/// What one play may spend on all its questions together: its ways to pay, its symbols, its prices.
/// It is used up in their order, which the play itself fixes, so no other play changes an answer.
#[derive(Clone, Copy)]
pub struct Purse {
    left: u32,
    /// What would be left if the last question had none of the mana that is asked about later
    /// (`turn::LATE`).
    early: u32,
}

/// The least a question counts for: reading it is work too.
const TOLL: u32 = 32;

impl Purse {
    /// The [`part`] of a play of `seat`.
    pub fn new<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<Self, StepError> {
        Ok(Self::of(part(cx, seat)?))
    }

    /// What one question has, for a play that is begun: no other shares it.
    pub const fn whole() -> Self {
        Self::of(WORK)
    }

    const fn of(left: u32) -> Self {
        Self { left, early: left }
    }

    /// Half of it, for a caller that asks beside another one.
    pub const fn half(self) -> Self {
        Self::of(self.left / 2)
    }

    /// Before another way to pay: a last question that ran out over the mana asked about later
    /// takes only what it would have without that mana, so that this way has as much.
    pub fn another_way(&mut self) {
        // Engine point (wrong): the first way takes it all.
        if !gx_state::mutant::on("listing-judge-first-way-takes-all") {
            self.left = self.left.max(self.early);
        }
    }

    /// What is left of it, and no more than a quarter of what one question has.
    pub const fn at_most_quarter(&self) -> Self {
        let left = if self.left < WORK / 4 {
            self.left
        } else {
            WORK / 4
        };
        Self::of(left)
    }

    /// What both have.
    pub(super) fn least(&self, other: &Self) -> Self {
        Self::of(self.left.min(other.left))
    }

    /// Takes from it what was spent of `had`, of which `left` is left.
    pub(super) fn pay(&mut self, had: &Self, left: &Self) {
        self.left = self.left.saturating_sub(had.left.saturating_sub(left.left));
    }

    /// How many steps the search could take with what is left in a question of `n` abilities.
    pub const fn steps(&self, n: u32) -> u32 {
        self.left / if n == 0 { 1 } else { n }
    }

    /// Whether nothing is left: the next question would not be answered, so it need not be read.
    pub const fn empty(&self) -> bool {
        self.left == 0
    }

    /// What the judge says of `a` with what is left, and takes from that what it spent.
    pub fn says(&mut self, a: Asked) -> Answer {
        let (said, all) = self.first(a);
        all.map_or(said, |all| self.one(all))
    }

    /// The same without what counts a graveyard, and the question that has it too where the answer is
    /// still open. A play with more to ask asks all of these first: so no question that has no
    /// such count gets less for it.
    pub(super) fn first(&mut self, a: Asked) -> (Answer, Option<Asked>) {
        let Some((less, _)) = a.less() else {
            return (self.one(a), None);
        };
        let said = self.one(less);
        (said, (!super::settles(said)).then(|| a.all()))
    }

    /// The answer to one question.
    fn one(&mut self, mut a: Asked) -> Answer {
        if self.empty() {
            return Answer::Unknown(Why::Budget);
        }
        let mut plan = Plan::NONE;
        (a.work, a.lists) = (self.left, true);
        let said = a.ask(&mut plan);
        let told = plan.nodes.saturating_mul(a.n as u32).max(TOLL);
        let ran_out = said == Answer::Unknown(Why::Budget);
        self.early = if ran_out && !a.apart() {
            0
        } else {
            self.left.saturating_sub(told)
        };
        self.left = if ran_out { 0 } else { self.early };
        said
    }
}

/// What each question of a listing of `seat` may spend where the play asks one ([`Purse`]:
/// several).
pub fn part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<u32, StepError> {
    // Engine point (wrong): the first question spends it all.
    if cx.env.judge.kept().is_some_and(|k| k.n != 0)
        && gx_state::mutant::on("listing-judge-first-takes-all")
    {
        return Ok(0);
    }
    if let Some((_, part)) = cx
        .env
        .judge
        .kept()
        .and_then(|k| k.part)
        .filter(|p| p.0 == seat)
    {
        return Ok(part);
    }
    let part = WORK.min(LISTING / askers(cx, seat)?.max(1));
    if let Some(kept) = cx.env.judge.keeps() {
        kept.part = Some((seat, part));
    }
    Ok(part)
}

/// How many plays of `seat` a listing could ask about: the spells it walks (equal cards too, each
/// asks for itself, and each face), the cards elsewhere with a permission, and the abilities that
/// cost mana. It is read from the board, not from what was asked. Abilities of cards in a hand or a
/// graveyard are not counted (CR 702.29a, 702.84a), so with those a listing can take more than
/// [`LISTING`].
fn askers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<u32, StepError> {
    let (prog, mut walk, mut n) = (cx.env.derive.prog, cast::SlotWalk::empty(), 0);
    cast::walk_of(cx, seat, prog.features().faces, &mut walk);
    cast::origin::slots(cx, seat, &mut walk);
    let r = cx.g.regions();
    while let Some(s) = walk.pop() {
        let card = r.slots.get(usize::from(s)).map_or(0, |s| s.card);
        let faces = (0..2).filter(|&face| prog.spell(card, face).is_some());
        n += faces.count() as u32;
    }
    Ok(n + activate::cost_mana(cx, seat)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listing that was never ended leaves nothing to the next one, nor to a question outside
    /// one.
    #[test]
    fn a_new_listing_uses_nothing_of_the_last() {
        let q: Asker = (7, 0, false, None);
        let mut l = Listing::new();
        l.keep(q, true);
        assert_eq!(l.said(&q), None, "outside a listing nothing is kept");
        for on in [true, false] {
            l.begin(true);
            l.keep(q, true);
            l.keeps().unwrap().part = Some((0, 9));
            l.keeps().unwrap().read = [Held::Board((0, 0), Err(Skip::Room)); 2];
            assert_eq!(l.said(&q), Some(true));
            l.begin(on);
            assert_eq!(l.said(&q), None);
            assert!(l.kept().is_none() && l.on == on);
            // The next question finds nothing of the last listing either.
            let read = l.keeps().map(|k| {
                k.read.iter().all(|h| matches!(h, Held::Nothing)) && k.n == 0 && k.part.is_none()
            });
            assert_eq!(read, on.then_some(true));
        }
    }

    /// More answers than there is room for: the oldest goes, none is taken for another.
    #[test]
    fn an_answer_is_kept_for_its_own_question() {
        let mut l = Listing::new();
        l.begin(true);
        for s in 0..40 {
            l.keep((s, 0, false, None), s % 2 == 0);
        }
        for s in 0..40 {
            let said = l.said(&(s, 0, false, None));
            assert_eq!(said, (s >= 24).then_some(s % 2 == 0), "{s}");
            assert_eq!(l.said(&(s, 1, false, None)), None);
        }
    }
}
