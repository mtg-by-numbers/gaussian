//! `gx-core::control::question`: reads a position into a question for the payment judge
//! ([`crate::judge`]; CR 601.2f to 601.2h, 602.2b, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! [`window`] asks about the payment a frame stands in, at its mana window: the pool, the locked
//! total, what the play's own cost still takes (`cast::question`, `activate::question`), the
//! seat's mana abilities, and what helps to pay for a spell. Its caller is the question for one
//! unit's colour (`activate::unit_pick`).
//!
//! What the judge cannot hold is told apart by what it can do to the answer. Left out of the
//! question ([`left`]), it could only have helped: a yes stands and a no is unknown. A
//! [`Skip`] is a payment that is not asked about at all.
//!
//! A cost or a limit left out is another matter: what pays in the question may not pay in the
//! game. Such a question is a [`Partial`], which gives no yes. Callers never see the [`Question`]
//! itself: they ask with [`Asked::says`] or [`Asked::way`], so every yes went through [`Asked::sure`].

use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, patch, sig, status as is};
use gx_prog::op::spec::chars_field as cf;
use gx_prog::part;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, leg};
use gx_prog::spell_legs;
use gx_prog::static_cond::zone_bit;
use gx_prog::touch::Touch;
use gx_state::event::{EventKind, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::{self, ZoneClass, ZoneKind, status};
use gx_view::ce;
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index;
use gx_view::sba_cand::counter;

mod act;
pub(super) mod after;
pub(super) mod ask;
pub(super) mod choice;
mod gain;
pub(super) mod given;
pub(super) mod hand;
pub(super) mod helped;
mod listed;
pub mod listing;
pub(in crate::control) mod mixed;
pub(super) mod offered;
pub mod packed;
pub(super) mod reach;
pub(super) mod steady;
pub(super) mod twice;
mod used;
pub use listed::play;
pub(super) use listed::{pays_mana, taps_own};
#[cfg(test)]
mod tests;

pub use act::{Act, Way};
use hand::Hand;
pub(super) use used::Used;

use super::activate::{SLOT_WORDS, stage};
use super::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate, cast, combat};
use crate::judge::{Answer, FEES, Fee, How, OBJS, OWN, Plan, Question};
use crate::judge::{MANY, Step, Take, USES, Use, WORK, Why, Yield, judge_in};

/// What a question leaves out that could only help to pay ([`Asked::left`], a bit each).
pub mod left {
    /// A mana ability whose mana cost the judge does not hold (CR 605.3a, 602.2b).
    pub const COSTS_MANA: u8 = 1;
    /// A "tapped for mana" trigger (CR 106.12a).
    pub const TRIGGER: u8 = 2;
    /// A mana ability with another cost the judge does not hold.
    pub const LEG: u8 = 4;
    /// A mana ability whose mana is not read (counted, or a condition's).
    pub const AMOUNT: u8 = 8;
    /// A mana ability that is off now, and could be on once something is tapped, leaves or
    /// changes (CR 602.5, 611.3).
    pub const OFF: u8 = 16;
    /// The order that activates a mana ability first and makes the mana it costs by giving up its
    /// source (CR 605.3a, 601.2g, 113.7a).
    pub const FED: u8 = 32;
    /// Another way to cast the card (CR 118.9).
    pub const WAY: u8 = 64;
    /// A lower total by the targets, which a listed cast has not chosen yet (CR 601.2c, 601.2f).
    pub const TARGET: u8 = 128;
}

/// Why a payment is not asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    /// The play's own cost has a part of this kind.
    Leg(u8),
    /// A cast with a spliced card (CR 702.47a).
    Spliced,
    /// A mana ability in use has a condition the payment could change (CR 602.5b).
    Condition,
    /// A replacement could change the mana (CR 106.12b).
    Replaced,
    /// The payment of a mana ability, or of a cost an instruction makes.
    Frame,
    /// More objects or abilities than a question holds.
    Room,
    /// A view did not fit.
    Stall,
    /// A listed play: a hybrid symbol still to be announced (CR 601.2b).
    Hybrid,
    /// A listed play: cast from elsewhere, or with a record the reader does not hold.
    Special,
    /// No such play.
    NoPlay,
}

impl From<StepError> for Skip {
    fn from(_: StepError) -> Self {
        Self::Stall
    }
}

/// In which of two questions a use is ([`Asked::after`]).
pub(in crate::control) mod turn {
    /// The one without the mana of different colours, which are many uses, and without what follows
    /// from them.
    pub const EARLY: u8 = 1;
    /// The one with them, asked where the first says no yes.
    pub const LATE: u8 = 2;
    pub const BOTH: u8 = EARLY | LATE;
    /// Neither: one that counts the cards of a graveyard, asked with all of these where they say no
    /// yes ([`yard`](super::activate::question::yard)).
    pub const YARD: u8 = 4;
}

/// The permanents that count a graveyard which one question holds.
const YARDS: usize = 4;

/// Whether `said` of a question without the abilities that count a graveyard is the answer
/// ([`Asked::after`]).
pub(super) const fn settles(said: Answer) -> bool {
    matches!(said, Answer::Yes | Answer::Unknown(Why::Budget))
}

/// Which parts of the play's own cost a question leaves out. Whoever pays by its answer sees to it that
/// they can still be paid (`pay::rest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Without {
    /// None: a question with one that it does not hold is not asked.
    Nothing,
    /// Those that it does not hold.
    Unknown,
    /// All that take other objects than the source.
    Others,
}

/// A part of a cost that takes any number of objects with enough power or mana value together (CR 701.59a,
/// 702.194a), or so many that go together (`part::Takes::Group`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Total {
    /// What adds to it.
    pub from: u32,
    /// Its number: the total it asks for, or how many.
    pub need: u16,
    /// Its kind.
    pub kind: u8,
    /// The slot of what it is paid for.
    pub host: u16,
    /// What it takes of the cards that a mana ability puts into the graveyard.
    pub want: Want,
}

/// A question that holds every cost and limit of the payment, with the arrays it borrows and the
/// slots of its objects.
///
/// Its answers ([`Self::says`], [`Self::way`]): yes with a plan, a real way to pay; no; not known. Where a
/// choice is missing ([`Self::left`]: a mana ability, a way to pay) a yes is as good, and there is
/// no certain no: it is not known instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Asked {
    q: Question<'static>,
    uses: [Use; USES],
    n: usize,
    own: [Take; OWN],
    m: usize,
    /// The packed search asks, which holds the two parts below; the judge holds neither.
    pub(super) packed: bool,
    /// The X that a cast which is not begun has (CR 107.3a).
    pub(super) x: u8,
    /// A part of the play's own cost that asks for a total.
    pub(super) sum: Option<Total>,
    /// One that does something to objects which stay where they are: what fits, and how many (CR 701.4a,
    /// 701.68a).
    pub(super) near: Option<(u32, u8)>,
    /// The objects that it could pick as well once they are tapped (CR 701.26b).
    pub(super) untapped: u32,
    /// The objects that help to pay by a waterbend cost alone, and how many generic pips they may pay
    /// together (CR 701.67b).
    pub(super) capped: (u32, u8),
    /// The parts of the play's own cost that take its own source and no other card, a bit each.
    itself: u8,
    /// The part of it that can be paid from two zones, if one is ([`mixed`]).
    mixed: Option<mixed::Mixed>,
    fees: [Fee; FEES],
    f: usize,
    objs: [u16; OBJS],
    k: usize,
    /// The limit of each ability ([`Self::join`]); 0 for none.
    limits: [u32; USES],
    /// The ability that adds each type, of a use that joins several ([`Way::act`]).
    rows: [[u8; mana::TYPES]; USES],
    /// The types each adds only by an ability with a condition ([`Self::conditional`]).
    iffy: [u8; USES],
    /// The questions each is in, and those that the next one is in ([`turn`]).
    turns: [u8; USES],
    pub(super) turn: u8,
    /// Whether delve can wait for the other parts of the cost ([`crate::payment::table::Play::late`]).
    pub(super) late: bool,
    /// The source of the ability that is paid for is gone: the card in its slot is another object (CR 400.7).
    pub(super) gone: bool,
    /// Whether the play itself costs life ([`Self::sure`]), and more than there is.
    owes: bool,
    short: bool,
    /// What the question leaves out ([`left`]).
    pub left: u8,
    /// The spell whose payment tapped permanents to help pay; 0 for none.
    pub(super) spent: u32,
    /// A mana ability in it has a condition, or one is left out for its condition.
    pub(super) conditions: (bool, bool),
    /// What could change a condition for which one is left out.
    pub(super) waits: Touch,
    /// An activation in it could put a counter on something or remove one.
    pub(super) counters: bool,
    /// One that adds nothing now is left out, which could be tapped all the same.
    pub(super) idle: bool,
    /// A mana ability is left out for want of cards in the graveyard.
    pub(super) unfed: bool,
    /// The objects a mana ability's own cost moves elsewhere than into the graveyard.
    pub(super) strays: u32,
    /// The objects that a mana ability without `{T}` puts a counter on as its cost, or removes one
    /// from, and whether a cost takes what has some size ([`measures`]).
    pub(super) marked: u32,
    pub(super) measured: bool,
    /// What the sizes of permanents say of what they can take ([`steady::off::by_size`]).
    pub(super) size: u8,
    /// A cost takes what has some ability ([`keyed`]).
    pub(super) keyed: bool,
    /// The objects on which the effect of a mana ability of theirs with `{T}` puts a counter.
    pub(super) puts: u32,
    /// What the play's own cost removes counters from, how many and of which kind (0 for several).
    pub(super) unmarked: (u32, u16, u8),
    /// The source the play's own cost needs until it is paid, and leaves where it is (CR 118.3).
    pub(super) stays: u32,
    /// A graveyard cost takes only some cards ([`Self::picks`]).
    pub(super) picky: bool,
    /// The cards that each part of the play's own cost wants of a graveyard, and what was read for the next one.
    wants: [Want; OWN],
    pub(super) want: Want,
    /// The life of the seat, under 0 too, and what the play itself costs of it ([`gain`]).
    held: i64,
    owed: u32,
    /// The energy that the play's own cost takes (CR 107.14), which the payment search alone keeps from mana
    /// abilities.
    pub(in crate::control) energy: u16,
    /// Life in `owed` that the board was read with, ahead of the cost that takes it.
    ahead: u32,
    /// The life that an ability activated already is still to give ([`Self::used`]).
    due: u16,
    /// A mana ability is left out for want of life; then whether such ones are read, each off
    /// ([`Use::most`] 0) until there is more life.
    pub(super) dry: bool,
    /// The cost in hand moves something ([`Hand::moves`]).
    pub(super) moves: bool,
    /// Damage or a loss of life by a mana ability could give life, but it is not known to now.
    pub(super) vague: bool,
    /// What is begun already still changes, which nothing else here says: the mana abilities under way, from
    /// their first cost part paid to the end of their effect, a cost in hand, and the way of the card to
    /// the stack where that is not from the hand ([`Self::in_hand`]).
    pub(super) begun: Touch,
    /// Whether the play's own cost could tap its source, which it gives up after that, and the question
    /// taps another for it ([`beside`]); set before the cost is read, it is that other question.
    pub(super) beside: bool,
    /// Where a target can make the play cost more: its price at a target that does not is read.
    pub(super) spares: bool,
    /// What is played may still be a card in the hand, which it leaves before anything is paid (CR
    /// 601.2a).
    pub(super) in_hand: bool,
    /// The zone the card of the play was in, where it is on the stack already (CR 601.2a).
    pub(super) from: Option<u8>,
    /// Which parts of the play's own cost are left out.
    pub(super) without: Without,
    /// Whether an ability in it is of [`turn::YARD`].
    pub(super) more: bool,
    /// The permanents with abilities that are left out because they count the cards of a graveyard,
    /// and whether the amount of any other is not known.
    yards: [u16; YARDS],
    yards_n: u8,
    pub(super) blind: bool,
    /// Whether the amount of one of all these counts the cards of a graveyard.
    pub(super) counts_yard: bool,
    /// Some permanent has a condition, and each stays as it is while nothing leaves its zone.
    still: bool,
    pub(super) rich: bool,
    /// An amount in it counts the board, which holds only while nothing is given up.
    pub(super) counts: bool,
    /// An amount in it is that of now ([`activate::question`]'s `exact`): it holds only while no
    /// counter moves either.
    pub(super) sized: bool,
    /// A count in it is another one once something that a cost could take is gone.
    pub(super) varies: bool,
    /// The source an ability's own cost gives up, if no mana ability may tap it
    /// ([`Self::as_asked`]).
    pub(super) kept: u32,
    /// What the judge may spend on it ([`Self::share`]).
    work: u32,
    /// It is asked for a listing ([`listing::Purse`]).
    lists: bool,
    /// How the symbols of a play not begun yet are paid, if the caller says ([`twice`]).
    symbols: Option<u16>,
}

/// What is different from the position a question was read in: what a caller asks about besides.
#[derive(Clone, Copy, Debug, Default)]
pub struct Change<'a> {
    /// The total, where it is another one.
    pub total: Option<Pips>,
    /// Mana words in the pool besides.
    pub add: &'a [u32],
    /// Units no longer in each cell of the pool.
    pub take: Option<&'a [u16; mana::CELLS]>,
    /// Life paid besides, which is no longer there for mana; more than there is cannot be paid.
    pub life: u32,
    /// Objects tapped and gone by then, as bits of [`Asked::bits`].
    pub tapped: u32,
    pub gone: u32,
    /// Permanents become tapped that the question may not name: what is off now could be on then
    /// (CR 602.5b, 611.3a).
    pub turns: bool,
    /// The parts of the play's own cost, where one of the ways to pay it is asked about ([`mixed`]).
    pub own: Option<&'a [Take]>,
}

/// A question that does not hold some cost or limit of the payment: what pays in it may not pay
/// in the game.
///
/// Its answers ([`Self::says`]): no, as certain as that of [`Asked`]; not known. Never a yes, and
/// no plan.
#[derive(Clone, Copy, Debug)]
pub struct Partial(Asked);

impl Partial {
    /// [`Asked::says`], without a yes.
    pub fn says(&self, c: &Change<'_>) -> Answer {
        match self.0.says(c) {
            Answer::Yes | Answer::Unknown(Why::Gain) => Answer::Unknown(Why::Partial),
            a => a,
        }
    }

    /// What the question says for itself: a yes here is no yes for the game, which may ask for more,
    /// but there is one for any lower cost too.
    pub(super) fn raw(&self, c: &Change<'_>) -> Answer {
        self.0.says(c)
    }
}

/// What a question holds, for tools that count and describe questions.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    pub pool: &'a [u32],
    pub total: Pips,
    pub uses: &'a [Use],
    pub own: &'a [Take],
    pub delve: u32,
}

/// The question of a play that takes nothing and has no mana.
const NOTHING: Question<'static> = Question {
    pool: [0; gx_state::event::mana::CELLS],
    life: 0,
    total: [0; 8],
    admit: 0,
    uses: &[],
    fees: &[],
    own: &[],
    tapped: 0,
    gone: 0,
    yard: 0,
    delve: 0,
    delves: false,
    given: false,
    fed: false,
    more: false,
};

impl Asked {
    /// Nothing asked yet.
    pub(super) fn new() -> Self {
        Self {
            q: NOTHING,
            late: false,
            gone: false,
            uses: [Use::default(); USES],
            n: 0,
            own: [Take::default(); OWN],
            m: 0,
            packed: false,
            x: 0,
            sum: None,
            near: None,
            untapped: 0,
            capped: (0, u8::MAX),
            itself: 0,
            mixed: None,
            fees: [Fee::default(); FEES],
            f: 0,
            objs: [0; OBJS],
            k: 0,
            limits: [0; USES],
            rows: [[MANY; mana::TYPES]; USES],
            iffy: [0; USES],
            turns: [turn::BOTH; USES],
            turn: turn::BOTH,
            owes: false,
            short: false,
            left: 0,
            spent: 0,
            conditions: (false, false),
            waits: Touch::NONE,
            counters: false,
            idle: false,
            unfed: false,
            strays: 0,
            marked: 0,
            puts: 0,
            measured: false,
            size: 0,
            keyed: false,
            unmarked: (0, 0, 0),
            stays: 0,
            picky: false,
            wants: [Want::Any; OWN],
            want: Want::Any,
            held: 0,
            owed: 0,
            energy: 0,
            ahead: 0,
            due: 0,
            dry: false,
            moves: false,
            vague: false,
            begun: Touch::NONE,
            beside: false,
            spares: false,
            in_hand: true,
            from: None,
            without: Without::Nothing,
            more: false,
            yards: [0; YARDS],
            yards_n: 0,
            blind: false,
            counts_yard: false,
            still: false,
            rich: false,
            counts: false,
            sized: false,
            varies: false,
            kept: 0,
            work: WORK,
            lists: false,
            symbols: None,
        }
    }

    /// The generic mana of the total.
    pub(super) fn generic(&self) -> u16 {
        self.q.total[GENERIC].into()
    }

    /// This question where the caller knows of a cost or a limit that it does not hold.
    pub(super) fn partial(self) -> Partial {
        Partial(self)
    }

    /// What it holds.
    pub fn facts(&self) -> Facts<'_> {
        let q = self.question();
        Facts {
            pool: &self.q.pool,
            total: q.total,
            uses: q.uses,
            own: q.own,
            delve: q.delve,
        }
    }

    /// The restricted mana the total admits, and the life there is to pay.
    pub(super) const fn has(&self) -> (u128, u32) {
        (self.q.admit, self.q.life)
    }

    /// The question.
    fn question(&self) -> Question<'_> {
        Question {
            uses: self.uses.get(..self.n).unwrap_or(&[]),
            own: self.own.get(..self.m).unwrap_or(&[]),
            fees: self.fees.get(..self.f).unwrap_or(&[]),
            more: self.left != 0,
            ..self.q
        }
    }

    /// The slots of the question's objects, by their number in it.
    pub fn slots(&self) -> &[u16] {
        self.objs.get(..self.k).unwrap_or(&[])
    }

    /// The objects in slots `at` picks, a bit each: those the question names.
    pub(super) fn bits(&self, mut at: impl FnMut(u16) -> bool) -> u32 {
        let objs = (0u32..).zip(self.slots()).filter(|&(_, &s)| at(s));
        objs.fold(0, |m, (i, _)| m | 1 << (i & 31))
    }

    /// The number of the object in `slot`, given now if it has none.
    pub(super) fn obj(&mut self, slot: u16) -> Result<u8, Skip> {
        if let Some(i) = self.slots().iter().position(|&s| s == slot) {
            return Ok(i as u8);
        }
        *self.objs.get_mut(self.k).ok_or(Skip::Room)? = slot;
        self.k += 1;
        Ok((self.k - 1) as u8)
    }

    pub(super) fn add_use(&mut self, u: Use) -> Result<(), Skip> {
        *self.uses.get_mut(self.n).ok_or(Skip::Room)? = u;
        if let Some(t) = self.turns.get_mut(self.n) {
            *t = self.turn;
        }
        self.n += 1;
        Ok(())
    }

    /// Leaves out of the later question alone the abilities that have a condition; `None` with no room.
    fn unconditional_late(&mut self) -> Option<()> {
        let mut late = self.pick(turn::LATE, None).0;
        late.unconditional();
        let mut both = self.pick(turn::EARLY, None).0;
        both.turns = [turn::EARLY; USES];
        both.turn = turn::LATE;
        for i in 0..late.n {
            let to = both.n;
            both.add_use(*late.uses.get(i)?).ok()?;
            *both.rows.get_mut(to)? = *late.rows.get(i)?;
            *both.limits.get_mut(to)? = *late.limits.get(i)?;
            *both.iffy.get_mut(to)? = 0;
        }
        both.turn = turn::BOTH;
        both.sort();
        *self = both;
        Some(())
    }

    /// Whether the two questions are not the same ([`turn`]).
    pub(super) fn apart(&self) -> bool {
        self.turns.iter().take(self.n).any(|&t| t == turn::LATE)
    }

    /// The first of the two questions, as the only one.
    pub(super) fn early(&self) -> Self {
        let mut a = self.pick(turn::EARLY, None).0;
        a.left |= left::AMOUNT;
        a.blind = true;
        a
    }

    /// Notes that the amount of an ability of the object in `slot` is left out; `yard`: it counts the
    /// cards of a graveyard alone.
    pub(super) fn unread(&mut self, slot: u16, yard: bool) {
        if yard && self.yards().contains(&slot) {
            return;
        }
        match self.yards.get_mut(usize::from(self.yards_n)) {
            Some(to) if yard => {
                *to = slot;
                self.yards_n += 1;
            }
            _ => self.blind = true,
        }
    }

    /// The permanents with an ability left out because it counts the cards of a graveyard.
    pub(super) fn yards(&self) -> &[u16] {
        self.yards.get(..usize::from(self.yards_n)).unwrap_or(&[])
    }

    /// The question without the abilities that count a graveyard, if it has some, and the place
    /// here of each of its uses: what is asked first, and a yes of it is one for the whole payment.
    pub(super) fn less(&self) -> Option<(Self, [u8; USES])> {
        // Engine point (wrong): the larger question alone is asked, and what it leaves open is hidden.
        if !self.more || gx_state::mutant::on("pay-window-count-hides-an-answer") {
            return None;
        }
        let (mut a, by) = self.pick(turn::BOTH, None);
        a.left |= left::AMOUNT;
        Some((a, by))
    }

    /// The question with all of them in it alike, not asked without them first.
    pub(super) fn all(mut self) -> Self {
        let yards = self.turns.iter_mut().filter(|t| **t == turn::YARD);
        yards.for_each(|t| *t = turn::BOTH);
        self.more = false;
        self
    }

    /// The question `t` of the two, and the place here of each of its uses. Where the
    /// total `paid` is known, a tap to help that can pay none of it is in neither, and a use whose mana
    /// may pay for nothing here, and that does nothing else, is in no later one (CR 106.6).
    fn pick(&self, t: u8, paid: Option<Pips>) -> (Self, [u8; USES]) {
        let (mut to, mut by) = (*self, [0; USES]);
        (to.n, to.more) = (0, false);
        let fees = self.fees.iter().take(self.f);
        let admit = fees.fold(self.q.admit, |m, f| m | f.admit);
        for i in 0..self.n {
            let (Some(u), Some(&at)) = (self.uses.get(i), self.turns.get(i)) else {
                break;
            };
            let bare = u.tap && !u.leaves && u.takes.iter().all(|t| t.n == 0);
            let idle = paid.is_some()
                && at == turn::LATE
                && bare
                && !crate::mana::admits(admit, u.add.key);
            // What only pays generic mana of the play has none to pay (CR 702.51a, 702.126a).
            let help = u.late && (u.add.words, u.add.n) == ([0; 2], 0);
            // Engine point (wrong): it is weighed all the same, and the judge runs out of steps.
            let help = help && !gx_state::mutant::on("judge-idle-help-weighed");
            let spare = help && paid.is_some_and(|p| p[GENERIC] == 0);
            if at & t == 0 || idle || spare {
                continue;
            }
            let n = to.n;
            to.uses.swap(n, i);
            to.rows.swap(n, i);
            to.limits.swap(n, i);
            to.iffy.swap(n, i);
            to.turns.swap(n, i);
            if let Some(b) = by.get_mut(n) {
                *b = i as u8;
            }
            to.n += 1;
        }
        (to, by)
    }

    /// Leaves out the abilities that have a condition; a type another ability of the same use adds
    /// too stays.
    fn unconditional(&mut self) {
        let mut n = 0;
        for i in 0..self.n {
            let Some((u, iffy)) = self.uses.get_mut(i).zip(self.iffy.get_mut(i)) else {
                break;
            };
            u.add.mask &= !*iffy;
            let stays = *iffy == 0 || (*iffy != u8::MAX && u.add.mask != 0);
            if stays {
                *iffy = 0;
                self.uses.swap(n, i);
                self.rows.swap(n, i);
                self.limits.swap(n, i);
                self.iffy.swap(n, i);
                self.turns.swap(n, i);
                n += 1;
            }
        }
        self.n = n;
        self.conditions.0 = false;
    }

    /// The question with `to_come` besides, as [`window`] reads it; `None` with no room for it.
    pub(super) fn with(mut self, to_come: &[Yield]) -> Option<Self> {
        self.comes(to_come).ok().map(|()| self)
    }

    /// Adds mana the seat gets besides, one of the ways `to_come`, from an object nothing else names.
    /// It has a `{T}`, so that no more than one of them comes.
    fn comes(&mut self, to_come: &[Yield]) -> Result<(), Skip> {
        self.comes_of(u16::MAX, to_come.iter().copied())
    }

    /// The same from the object that `name` stands for, which nothing else names.
    pub(in crate::control) fn comes_of(
        &mut self,
        name: u16,
        to_come: impl ExactSizeIterator<Item = Yield>,
    ) -> Result<(), Skip> {
        let tap = to_come.len() > 1;
        for add in to_come.filter(|y| y.units() != 0) {
            let obj = self.obj(name)?;
            self.add_use(Use {
                obj,
                tap,
                most: 1,
                add,
                ..Use::default()
            })?;
        }
        Ok(())
    }

    /// Adds `u`, limited by `limit` (0 for no limit, else the name of the one its rows may
    /// share), or lets one before it add the unit of `u` in its place when they differ in that
    /// alone: that one is [`MANY`] then, and [`Way::act`] tells them apart. `false` when `u`
    /// shares its limit with one before and could not be joined: it is left out.
    /// `iffy`: `u` has a condition.
    pub(super) fn join(&mut self, u: Use, limit: u32, iffy: bool) -> Result<bool, Skip> {
        let (rows, turn) = (self.uses.iter_mut().zip(&self.limits), self.turn);
        let rows = rows.zip(self.rows.iter_mut().zip(&mut self.iffy));
        let rows = rows.zip(&self.turns).filter(|(_, t)| **t & turn != 0);
        let rows = rows.map(|(r, t)| (r, *t == turn));
        let mine =
            |(((v, l), _), _): &(((&mut Use, &u32), _), bool)| (v.obj, **l) == (u.obj, limit);
        let mut shared = false;
        for (((v, _), (by, held)), alike) in rows.filter(mine) {
            shared |= limit != 0 && !(u.tap || u.leaves);
            let same = Use {
                add: v.add,
                tag: v.tag,
                needs: v.needs,
                ..u
            } == *v;
            if let (true, Some((k, m)), Some((l, n))) = (same && alike, unit(&u.add), unit(&v.add))
                && k == l
                && u.needs == v.needs
            {
                v.add = Yield {
                    key: k,
                    mask: m | n,
                    n: 1,
                    ..Yield::default()
                };
                shares(by, (n, v.tag), (m, u.tag), (held, iffy));
                v.tag = MANY;
                return Ok(true);
            }
        }
        if shared {
            return Ok(false);
        }
        if let Some(l) = self.limits.get_mut(self.n) {
            *l = limit;
        }
        if let Some(i) = self.iffy.get_mut(self.n) {
            *i = if iffy { u8::MAX } else { 0 };
        }
        self.add_use(u).map(|()| true)
    }

    /// The place of `fee` among the mana costs, counted from 1; `None` when they are too many.
    pub(super) fn add_fee(&mut self, fee: Fee) -> Option<u8> {
        let held = self.fees.get(..self.f)?.iter().position(|f| *f == fee);
        let at = held.unwrap_or(self.f);
        *self.fees.get_mut(at)? = fee;
        self.f = self.f.max(at + 1);
        Some(at as u8 + 1)
    }

    pub(super) fn add_own(&mut self, t: Take) -> Result<(), Skip> {
        if t.n != 0 {
            *self.own.get_mut(self.m).ok_or(Skip::Room)? = t;
            if let Some(w) = self.wants.get_mut(self.m).filter(|_| t.how == How::Yard) {
                *w = core::mem::take(&mut self.want);
            }
            self.m += 1;
        }
        Ok(())
    }

    /// Notes what the part `l` of the play's own cost asks of what it takes.
    pub(super) fn reads(&mut self, l: &Leg) {
        self.measured |= measures(l);
        self.size = self.size.max(steady::off::by_part(l));
        self.keyed |= keyed(l);
    }

    /// The part `l` of the play's own cost, which leaves what it picks where it is ([`stays_put`]): it can pick from
    /// `now`, and from `then` too once they are tapped.
    pub(super) fn add_near(&mut self, l: &Leg, (now, then): (u32, u32)) -> Result<(), Skip> {
        // One such part has room, and none of counters that the search spends by itself.
        if self.near.is_some() || l.part().does == part::Does::Take && !read_again(l) {
            return Err(Skip::Leg(l.kind));
        }
        self.reads(l);
        self.near = Some((now, u8::try_from(l.picks()).map_err(|_| Skip::Room)?));
        self.untapped = then;
        Ok(())
    }

    /// [`Self::add_own`] of a part that takes the source of the ability itself: no other card pays it
    /// (CR 602.2b, 601.2h).
    pub(super) fn add_itself(&mut self, t: Take) -> Result<(), Skip> {
        self.itself |= 1 << (self.m & 7);
        self.add_own(t)
    }

    /// Adds the part `l` of the cost of `seat` for what is in `host` that asks for a total: `fits` can pay it.
    pub(super) fn add_sum<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, host, l): (u8, u16, &Leg),
        fits: &[u32; SLOT_WORDS],
    ) -> Result<(), Skip> {
        // The judge has no word for a total, the search for one.
        let p = l.part();
        if !self.packed || self.sum.is_some() {
            return Err(Skip::Leg(l.kind));
        }
        let mut fits = *fits;
        if p.has(part::flag::ANYONE) {
            match activate::costs::own_yard(cx, l, seat, &fits) {
                Some(own) => fits = own,
                // CR 118.3: no mana ability of its player changes what is there.
                None => return Ok(()),
            }
        }
        let mut want = Want::Any;
        if p.draws(part::from::YARD) {
            self.picks(&l.filter, false);
            want = core::mem::take(&mut self.want);
        }
        let mut from = 0;
        for si in activate::costs::power::adding(cx, &fits, (host, (l.kind, l.n))) {
            from |= 1 << self.obj(si as u16)?;
        }
        // Counters change a power and no mana value (CR 122.1a, 202.3).
        self.reads(l);
        self.measured |= !l.part().gives();
        self.sum = Some(Total {
            from,
            need: l.n,
            kind: l.kind,
            host,
            want,
        });
        Ok(())
    }

    /// Takes `n` life off what is there for mana; more than there is leaves none, and is noted:
    /// that is not paid (CR 119.4).
    pub(super) fn owes_life(&mut self, n: u16) {
        let n = u32::from(n);
        let new = n.saturating_sub(self.ahead);
        self.ahead = self.ahead.saturating_sub(n);
        self.short |= new > self.q.life;
        self.owed = self.owed.saturating_add(new);
        self.q.life = self.q.life.saturating_sub(new);
        self.owes |= n != 0;
    }
}

/// Who adds each type once an ability `u` that adds the types `m` joins one, `v`, that adds `n`:
/// one without a condition goes first, then the first that adds it. `held`: the types only an
/// ability with a condition adds ([`Asked::iffy`]); `iffy`: `u` has one.
fn shares(
    by: &mut [u8; mana::TYPES],
    (n, v): (u8, u8),
    (m, u): (u8, u8),
    (held, iffy): (&mut u8, bool),
) {
    let was = if *held == u8::MAX { n } else { *held };
    let new = if iffy { m & !n } else { m & (!n | was) };
    for (k, row) in by.iter_mut().enumerate() {
        if new >> k & 1 != 0 {
            *row = u;
        } else if n >> k & 1 != 0 && v != MANY {
            *row = v;
        }
    }
    *held = if iffy { was | new } else { was & !new };
}

/// The key without its type and the types of the one unit `y` adds; `None` for any other mana.
pub(in crate::control) fn unit(y: &Yield) -> Option<(u16, u8)> {
    let [w, second] = y.words;
    if y.generic != 0 || y.units() != 1 {
        return None;
    }
    if y.n == 1 {
        return Some((y.key, y.mask));
    }
    let k = mana::key_of(if mana::count(w) == 0 { second } else { w });
    let mask = crate::mana::type_mask(k);
    (mask != 0).then(|| (mana::key(mana::class(k), 0, mana::attr(k)), mask))
}

/// Whether a cost that takes cards `f` from the graveyard takes any card there: "a card", which no
/// token is (CR 108.2), and for a spell `cast` "another card" too, since the card cast is on the
/// stack while its cost is paid (CR 601.2a, 702.138a). A card given up for mana then serves as well.
pub(super) fn any_card(f: &Filter, cast: bool) -> bool {
    // Engine point (wrong): "a card" is a kind of card, which one given up could fail to be.
    if gx_state::mutant::on("judge-any-card-is-a-kind") {
        return *f == Filter::ANY;
    }
    let card = 1u128 << (sig::STATUS + is::CARD);
    // The card bit is wanted where it is read: "not a card" is a kind of its own.
    let any = |c: &Clause| (c.mask & !card, c.want, c.patch) == (0, c.mask, patch::NONE);
    let other = |a: &Atom| cast && (a.kind, a.cmp, a.value) == (atom::SOURCE, cmp::NE, 1);
    let clauses = f.clauses.get(..usize::from(f.n)).unwrap_or(&f.clauses);
    let atoms = f.atoms.get(..usize::from(f.atoms_n)).unwrap_or(&f.atoms);
    clauses.iter().all(any) && atoms.iter().all(other)
}

impl Asked {
    /// Notes that a cost takes cards `f` from the graveyard ([`any_card`]), and what the part of it that is added next
    /// wants there.
    pub(super) fn picks(&mut self, f: &Filter, cast: bool) {
        let any = any_card(f, cast);
        self.picky |= !any;
        self.want = match types_of(f) {
            _ if any => Want::Any,
            Some((mask, want)) => Want::Types(mask, want),
            None => Want::Told,
        };
    }
}

/// Which cards a part of a cost takes from a graveyard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Want {
    #[default]
    Any,
    /// Those whose types under the first mask are the second ([`types_of`]).
    Types(u16, u16),
    /// Those that its filter says, which is asked of a card once it is there.
    Told,
}

/// The card types that `f` looks at and those of them it wants, where it asks nothing else of a card.
fn types_of(f: &Filter) -> Option<(u16, u16)> {
    let card = 1u128 << (sig::STATUS + is::CARD);
    let types = u128::from(u16::MAX) << sig::TYPES;
    let [c] = f.clauses.get(..usize::from(f.n))? else {
        return None;
    };
    let plain = f.atoms_n == 0 && c.patch == patch::NONE;
    (plain && c.mask & !(types | card) == 0 && c.want & card == c.mask & card)
        .then_some(((c.mask >> sig::TYPES) as u16, (c.want >> sig::TYPES) as u16))
}

/// Whether what cost part `l` can take could change with a counter: it asks for more than what kind of
/// object it is, and whether it is another.
pub(super) fn measures(l: &Leg) -> bool {
    let atoms = l.filter.atoms.iter().take(usize::from(l.filter.atoms_n));
    let more = |a: &Atom| a.kind != atom::SOURCE;
    let kind = matches!(
        l.kind,
        leg::SACRIFICE_OTHER_POWER
            | spell_legs::SACRIFICE_POWER
            | spell_legs::SACRIFICE_TOUGHNESS
            | spell_legs::SACRIFICE_OTHER_TOUGHNESS
    );
    kind || atoms.into_iter().any(more)
}

/// Whether what cost part `l` can take could change with the keywords of an object.
pub(super) const fn keyed(l: &Leg) -> bool {
    l.filter.chars_reads & cf::CHARS_ABILITIES != 0
}

/// What a part of kind `k` does to the objects its payer picks, by what `gx_prog::part` says of it; `None`
/// for a kind that takes none, or takes them in a way the judge does not hold: from the battlefield or the
/// graveyard as the payer likes ([`mixed`]), from another player's, or to a library.
pub(in crate::control) fn how(k: u8) -> Option<How> {
    use part::{Does, To, from};
    let p = part::of(k);
    if p.takes != part::Takes::Pick || p.has(part::flag::ANYONE) {
        return None;
    }
    match (p.does, p.to) {
        (Does::Tap, _) => Some(How::Tap),
        (Does::Give, To::Sacrificed | To::Discarded) => Some(How::Leave),
        (Does::Give, To::Hand | To::Exile) if p.from == from::YARD => Some(How::Yard),
        (Does::Give, To::Hand | To::Exile) if !p.draws(from::YARD) => Some(How::Exile),
        _ => None,
    }
}

/// Whether what the payer picks for a part of kind `k` stays where it is, tapped or not while the mana is paid: it is shown, gets
/// or loses counters, untaps or comes off its creature (CR 701.3d, 701.4a, 701.68a, 701.26b, 122.8).
pub(in crate::control) fn stays_put(k: u8) -> bool {
    use part::Does;
    let p = part::of(k);
    // Engine point (wrong): nobody asks whether an Equipment that is unattached is still there then.
    let off = p.does == Does::Unattach && !gx_state::mutant::on("unattach-cost-not-kept");
    p.picked() && (off || matches!(p.does, Does::Show | Does::Put | Does::Take | Does::Untap))
}

/// Whether the counters that the part `l` removes from one permanent are +1/+1 or -1/-1 counters: each step that takes
/// one is read again from the board (`rows::parts`), so no counter pays for both (CR 118.3).
fn read_again(l: &Leg) -> bool {
    // Engine point (CR 601.2g, 601.2h, wrong): the part is asked about apart from the mana.
    [counter::PLUS_ONE, counter::MINUS_ONE].contains(&activate::costs::amount_kind(l.n).1)
        && !gx_state::mutant::on("counter-cost-asked-apart")
}

/// Whether a leg of kind `k` is no payment: a limit or a change of the total the caller has read.
pub(in crate::control) const fn passive(l: &Leg) -> bool {
    matches!(
        l.kind,
        leg::ONCE_PER_TURN
            | leg::INSTANT_ONLY
            | leg::MANA_CHANGE
            | leg::LESS_BY_OWN_COST
            | leg::LOYALTY_ADD
            | leg::LOYALTY_REMOVE
            | leg::ADD_COUNTERS_SELF
            | leg::REMOVE_COUNTERS_SELF
            | spell_legs::ONCE_EVER
            | spell_legs::MAX_PER_TURN
            | spell_legs::RECORD_PAID
            // CR 701.43b: a source can be exerted again, tapped or not: nothing is used up.
            | spell_legs::EXERT_SELF
            // CR 107.3b: X of the mana part, 0 in a listing and in the locked total later.
            | leg::X_MANA
            // CR 701.67a: what helps to pay mana, which the caller has read.
            | spell_legs::HELPED
    ) || condition(l.kind)
}

/// Whether a leg of kind `k` is a condition on the activation, never paid (CR 602.5b).
pub(in crate::control) const fn condition(k: u8) -> bool {
    matches!(
        k,
        leg::REQUIRES_CONTROL
            | leg::REQUIRES_SAME_NAME
            | spell_legs::COULD_PRODUCE
            | spell_legs::REQUIRES_POWER_SUM
            | spell_legs::REQUIRES_POWERS
            | spell_legs::REQUIRES_YARD
            | spell_legs::REQUIRES_OPPONENT
    )
}

/// The payment frame `f` stands in, at its mana window, as a question. `to_come` is mana the seat
/// gets besides (the units an ability still asks for).
pub fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    to_come: Yield,
) -> Result<Asked, Skip> {
    window_with(cx, f, &[to_come], None)
}

/// [`window`] for its no alone, which what counts a graveyard does not leave open
/// ([`most`](activate::question::most)).
pub(super) fn window_no<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Partial, Skip> {
    let mut a = window(cx, f, Yield::default())?;
    let seat = super::pay::payer(cx, f);
    activate::question::most::read(cx, seat, &mut a)?;
    Ok(a.partial())
}

/// [`window`] while the cost `hand` is still being paid, with one of the ways `to_come` to come.
pub(super) fn window_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    to_come: &[Yield],
    hand: Option<&Hand>,
) -> Result<Asked, Skip> {
    window_as(cx, f, to_come, hand, false)
}

/// [`window_with`]; `mine`: the play's own cost taps its source where it could ([`beside`]).
fn window_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    to_come: &[Yield],
    hand: Option<&Hand>,
    mine: bool,
) -> Result<Asked, Skip> {
    let mut a = Asked::new();
    a.beside = mine;
    a.moves = hand.is_some_and(Hand::moves);
    a.begun = hand.map_or(Touch::NONE, |h| h.does).and(under_way(cx, f));
    a.in_hand = false;
    let seat = super::pay::payer(cx, f);
    #[cfg(debug_assertions)]
    super::real::probe::here(cx, seat)?;
    begin(cx, seat, &mut a)?;
    a.q.total = cx.read_plan(usize::from(f.at)).saturating_pips();
    a.q.admit = super::admit::admit(cx, f)?;
    a.spent = cast::convoke::spent::owner(cx, f);
    match f.kind {
        FrameKind::Cast => cast::question::window(cx, seat, f, &mut a)?,
        FrameKind::Activate => activate::question::window(cx, f, &mut a)?,
        _ => return Err(Skip::Frame),
    }
    let mana = activate::question::paid_mana(cx, f);
    a.comes(to_come)?;
    let mana = mana.as_ref().map(|(slot, ab)| (*slot, ab));
    finish_of(cx, seat, (hand, mana), &mut a)?;
    activate::question::yard::behind(cx, seat, mana, &mut a)?;
    if a.beside && !mine && beside(&a) {
        return window_as(cx, f, to_come, hand, true);
    }
    Ok(a)
}

/// Whether the source of an ability has to be tapped for "tap an untapped creature" in its cost before
/// that cost gives it up, though there is another creature: `a`, which taps another, surely cannot be
/// paid (CR 601.2h, 602.2b). Where it can be, or that is not known, another is tapped. No other cost
/// taps that source ([`Asked::kept`]), so a payment that needs it to is none.
#[cold]
#[inline(never)]
fn beside(a: &Asked) -> bool {
    // Engine point (CR 601.2h): wrong, the source is tapped for it only where it is alone.
    if gx_state::mutant::on("own-source-tapped-only-alone") {
        return false;
    }
    let mut kept = (*a).as_asked();
    kept.left = a.left;
    kept.says(&Change::default()) == Answer::No
}

/// What the mana abilities under way above frame `f` change (CR 602.2b, 605.3b): their whole cost until it
/// is paid, a source given up or a permanent tapped already too, and their effect. A question to the player
/// changes nothing, and what else stands there could change anything.
fn under_way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Touch {
    let (mut at, mut does) = (cx.top(), Touch::NONE);
    while let Some(top) = at.filter(|t| t.at != f.at) {
        let ab = match top.kind {
            FrameKind::Choose => Some(Touch::NONE),
            FrameKind::Activate => {
                let paid = matches!(top.pc, stage::COMMIT | stage::FOR_MANA);
                let ab = activate::frame_ability(cx, top);
                ab.map(|ab| if paid { ab.does() } else { ab.changes() })
            }
            _ => None,
        };
        does = does.and(ab.unwrap_or(Touch::ALL));
        at = cx.frame(top.below);
    }
    at.map_or(Touch::ALL, |_| does)
}

/// What the way of the card in `slot` to the stack changes beside a hand: cast from a graveyard, it is
/// no longer counted there (CR 601.2a).
fn from_yard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Touch {
    let n = cx.layout_seats();
    let s = cx.g.regions().slots.get(usize::from(slot));
    if s.is_none_or(|s| zone::kind(s.zone, n) == ZoneKind::Graveyard) {
        steady::casts(zone_bit::GRAVEYARD)
    } else {
        Touch::NONE
    }
}

/// The payment of a spell in `slot` that `seat` has not begun to cast, as a question with no
/// total: the caller puts it in ([`Change::total`]). `tap` is what helps to pay for it, `admit`
/// the restricted mana it admits. What the cast's own cost takes besides mana is not in it, so it
/// is [`Partial`]. A no stands, but for a spell with delve whose own cost could put a card into
/// the graveyard, where delve finds it (CR 601.2h, 702.66a): that is noted. `in_hand`: a condition
/// on the hand is in doubt, for nobody asks again once the card has left it (CR 601.2a).
pub(super) fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, tap): (u16, cast::convoke::TapPay),
    admit: u128,
    in_hand: bool,
) -> Result<Partial, Skip> {
    let mut a = Asked::new();
    begin(cx, seat, &mut a)?;
    (a.q.admit, a.in_hand) = (admit, in_hand);
    a.begun = from_yard(cx, slot);
    let (card, face) = tap.face();
    let recs = cx.env.derive.prog.casting(card, face);
    let costs = recs
        .iter()
        .any(|c| c.choice() || how(c.alt.kind) == Some(How::Leave));
    cast::question::help(cx, seat, (slot, tap), &mut a)?;
    finish(cx, seat, None, &mut a)?;
    if a.q.delves && costs {
        a.left |= left::LEG;
    }
    // CR 601.2a: the card is on the stack while its cost is paid.
    a.cast(slot);
    activate::question::most::read(cx, seat, &mut a)?;
    Ok(a.partial())
}

/// The payment of a cost of mana alone that `seat` pays outside a cast or an activation (an attack
/// cost, CR 508.1h to 508.1j), as a question of `total`: with none the caller puts it in
/// ([`Change::total`]). `admit` is the restricted mana it admits, `to_come` as for [`window`].
/// Nothing helps to pay it.
pub(super) fn mana_alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (total, admit): (Pips, u128),
    to_come: Yield,
    under: Option<FrameRef>,
) -> Result<Asked, Skip> {
    let mut a = Asked::new();
    begin(cx, seat, &mut a)?;
    a.begun = under.map_or(Touch::NONE, |f| under_way(cx, f));
    (a.q.total, a.q.admit) = (total, admit);
    a.comes(&[to_come])?;
    finish(cx, seat, None, &mut a)?;
    Ok(a)
}

/// The pool and the life of `seat`.
pub(super) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) -> Result<(), Skip> {
    #[cfg(debug_assertions)]
    activate::rows::held::asked(cx, seat)?;
    cx.pull(ViewId::Chars)?;
    a.q.pool = crate::mana::pool(cx.g, seat);
    let life = cx.g.regions().seats.get(usize::from(seat));
    let life = life.map_or(0, |s| s.life);
    a.held = life.into();
    // CR 119.4, 119.8: a seat that cannot lose life pays none, however much it gains.
    if super::pay::can_pay_life(cx, seat, life.min(1)) {
        a.q.life = life.max(0) as u32;
    } else {
        a.held = i64::from(i32::MIN);
    }
    Ok(())
}

/// The mana abilities, and then the sets over all objects, while the cost `hand` is being paid.
pub(super) fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    hand: Option<&Hand>,
    a: &mut Asked,
) -> Result<(), Skip> {
    finish_of(cx, seat, (hand, None), a)
}

/// Engine point (wrong): what helps to pay stays behind the mana abilities of all objects.
fn help_left_apart() -> bool {
    gx_state::mutant::on("listing-judge-help-left-apart")
}

/// [`finish`] of the payment of a mana ability ([`closed`]).
fn finish_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (hand, mana): (Option<&Hand>, Option<(u16, &Ability<'_>)>),
    a: &mut Asked,
) -> Result<(), Skip> {
    activate::question::sources(cx, seat, a)?;
    a.sort();
    closed(cx, seat, (hand, mana), a)
}

/// The rest of [`finish`], once the mana abilities are read. With `mana` the payment is that of this
/// mana ability of the permanent in that slot, and what its window does not list is left out first
/// ([`activate::question::apart`]).
fn closed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (hand, mana): (Option<&Hand>, Option<(u16, &Ability<'_>)>),
    a: &mut Asked,
) -> Result<(), Skip> {
    if let Some((slot, ab)) = mana {
        activate::question::apart(a, slot, ab);
    }
    let r = cx.g.regions();
    let yard = zone::graveyard(usize::from(seat));
    let (mut cards, mut spent) = (0u32, a.stays);
    let objs = a.objs;
    for (i, &slot) in objs.iter().enumerate().take(a.k) {
        let Some(s) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        let bit = 1u32 << i;
        if s.zone == yard {
            a.q.yard |= bit;
        }
        if s.status & status::TAPPED != 0 {
            a.q.tapped |= bit;
        }
        if a.spent != 0 && cast::convoke::spent::has(&r, a.spent, usize::from(slot)) {
            spent |= bit;
        }
        // CR 731.2c, 713.8: a merged permanent with a token on top has cards too.
        if s.status & (status::TOKEN | status::COPY) == 0 || s.pile != 0 {
            cards |= bit;
        }
    }
    for i in (0..OBJS as u8).filter(|i| spent >> i & 1 != 0) {
        a.kept(i);
    }
    // What a cost could put into the graveyard.
    let dies = |t: &[Take]| {
        let t = t.iter().filter(|t| t.how == How::Leave && t.n != 0);
        t.fold(0, |m, t| m | t.from)
    };
    let own = dies(&a.own);
    let made = a.uses.iter().fold(0, |m, u| {
        m | dies(&u.takes) | u32::from(u.leaves) << (u.obj & 31)
    });
    // CR 601.2h: what the play's own cost puts there comes after every mana ability. Engine point
    // (wrong): a mana ability's cost could take it.
    a.q.fed = own & cards != 0 && gx_state::mutant::on("judge-own-cost-feeds-mana");
    // Engine point (wrong): with nothing in the graveyard yet a spell has no delve.
    a.q.delves &= a.q.delve != 0 || !gx_state::mutant::on("judge-delve-needs-a-card-now");
    digs(cx, seat, made & cards, a)?;
    // Delve could exile what the play's own cost gives up first (CR 601.2h, 702.66a): not named.
    if a.q.delves && own & cards != 0 {
        a.left |= left::LEG;
    }
    // CR 601.2g, 601.2h: only another mana ability puts a card there in time for a mana ability.
    if a.unfed && made & cards != 0 {
        a.left |= left::LEG;
    }
    if a.outlives() {
        a.left |= left::FED;
    }
    // What the cost in hand puts there, delve and every graveyard cost can still take.
    if hand.is_some_and(|h| h.helps || (h.buries && a.digs())) {
        a.left |= left::LEG;
    }
    life_beside(hand, a);
    holds(cx, seat, hand, a)
}

/// CR 119.4: life that comes, or could once an effect on it leaves, lets a cost be paid that the
/// question leaves out, or holds as off.
fn life_beside(hand: Option<&Hand>, a: &mut Asked) {
    // Engine point (wrong): the life there is now is all.
    let life = a.life_comes();
    if hand.is_some() && life && !gx_state::mutant::on("judge-life-beside-a-cost-unread") {
        a.left |= left::OFF;
    }
}

/// CR 122.1a, 613.4c: a counter changes a size that a cost, a condition or an effect could read. An
/// ability that puts one is not used then.
#[inline]
fn unmarked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) {
    if a.puts | a.marked == 0 {
        return;
    }
    let reads = a.measured || a.conditions.0;
    // What the effect of one puts on its own source was told apart when it was read.
    let puts = if reads { a.puts } else { 0 };
    let marked = a.marked != 0 && (reads || steady::reads_counters(cx, seat, a));
    let marked = if marked { a.marked } else { 0 };
    if puts | marked == 0 {
        return;
    }
    for u in a.uses.iter_mut().take(a.n).filter(|u| !u.leaves || u.tap) {
        let of = if u.tap { puts } else { marked };
        if of >> (u.obj & 31) & 1 != 0 {
            u.most = 0;
        }
    }
    a.left |= left::LEG;
}

/// Notes what the costs could change for a condition or for another ability.
fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    hand: Option<&Hand>,
    a: &mut Asked,
) -> Result<(), Skip> {
    unmarked(cx, seat, a);
    // CR 602.5b: a condition holds on for as long as nothing leaves its zone. Once something it
    // counts can ([`steady::on`]), a yes must not need an ability that has one, and without them
    // there is no certain no.
    let away = |t: &Take| t.n != 0 && t.how != How::Tap;
    let mut goes = a.own.iter().any(away);
    let given = |t: u8| {
        let mut uses = a.uses.iter().zip(&a.turns).filter(|(_, at)| **at & t != 0);
        uses.any(|(u, _)| u.leaves || u.takes.iter().any(away))
    };
    let early = goes || given(turn::EARLY);
    goes |= given(turn::BOTH);
    if goes && a.conditions.0 && !steady::on::lasts(cx, seat, hand, a)? {
        // Engine point (wrong): nothing is known of such a payment.
        if gx_state::mutant::on("judge-condition-refuses-the-question") {
            return Err(Skip::Condition);
        }
        // What only the later question gives up ends no condition in the first.
        if early || a.unconditional_late().is_none() {
            a.unconditional();
        }
        a.left |= left::OFF;
        return Ok(());
    }
    let moves = goes || hand.is_some_and(Hand::moves);
    let mut still = false;
    let off = frees(cx, seat, hand, a, &mut still)?;
    a.still = still;
    let off = off || goes && a.conditions.1 && !still && !steady::taken_to_stay();
    if off || (moves && stays(cx)?) {
        a.left |= left::OFF;
    }
    Ok(())
}

/// Whether an effect replaces a move that a cost could make, and leaves the object where a cost can
/// take it: the cost is paid all the same, and the object may be there for the next (CR 118.11,
/// 614.6). Not a "can't", with which no cost takes it (CR 614.17b).
pub(super) fn stays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, Skip> {
    // Engine point (wrong): what a cost takes is gone.
    if gx_state::mutant::on("judge-replaced-move-is-gone") {
        return Ok(false);
    }
    cx.pull(ViewId::ReplIndex)?;
    let idx = repl_index::read(&*cx.d).map_err(|_| Skip::Stall)?;
    if idx.zq() & LEAVES == 0 {
        return Ok(false);
    }
    let live = idx.live();
    let mut held = (0..idx.capacity()).filter(|&i| repl_index::has(&live, i));
    Ok(held.any(|i| {
        let e = idx.entry(i);
        e.kind == EventKind::ZoneMove.entry_byte()
            && e.class() != repl_index::class::CANT
            && e.flags() & repl_index::flags::ETB == 0
            && !takes_away(e.routine)
    }))
}

/// Whether the replacement `id` of a move puts the object where no cost finds it (exile, a library,
/// the command zone), or replaces destruction only, which no cost does (CR 701.8a, 701.21a).
const fn takes_away(id: u16) -> bool {
    use crate::exec::zone_code::{COMMAND, EXILE, LIBRARY};
    use repl_index::routine as r;
    match r::form(id) {
        r::REDIRECT => matches!(r::arg(id) as u8, COMMAND | EXILE | LIBRARY),
        r::EXILE_RIDER | r::MADNESS | r::ZONE_REPL => true,
        r::REGENERATE | r::UMBRA_ARMOR | r::COUNTER_INSTEAD => true,
        _ => false,
    }
}

/// The moves a cost makes, as a mask of [`ZoneClass`].
const LEAVES: u16 = ZoneClass::Die.bit()
    | ZoneClass::LeaveExile.bit()
    | ZoneClass::LeaveHand.bit()
    | ZoneClass::ToGraveyard.bit()
    | ZoneClass::ToExile.bit();

/// Lets delve and every graveyard cost take those of `cards` that go to the graveyard of `seat`
/// when they are given up for mana (CR 404.2, 601.2g, 601.2h, 702.66a), and notes that others could
/// go there (CR 614.1a).
fn digs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cards: u32,
    a: &mut Asked,
) -> Result<(), Skip> {
    let q = a.question();
    let mut takes = q.uses.iter().flat_map(|u| &u.takes).chain(q.own);
    let asks = takes.any(|t| t.n != 0 && t.how == How::Yard);
    if (!a.q.delves && !asks) || cards == 0 {
        return Ok(());
    }
    let (falls, could) = fallen(cx, seat, cards, a)?;
    a.q.fed |= could || (a.picky && falls != 0);
    if a.q.delves {
        a.q.delve |= falls;
        a.left |= if could { left::LEG } else { 0 };
    }
    // Engine point (wrong): what a mana ability puts there pays no other cost. A cost that takes
    // only some cards could refuse one: then none is named, and `fed` says so.
    if a.picky || gx_state::mutant::on("judge-fallen-card-unused") {
        return Ok(());
    }
    // Engine point (wrong): a card that falls stands in for the one that a cost names.
    let itself = if gx_state::mutant::on("judge-fallen-card-stands-in") {
        0
    } else {
        a.itself
    };
    let own = a.own.iter_mut().enumerate();
    let own = own.filter(|(i, _)| itself >> (i & 7) & 1 == 0);
    let takes = a.uses.iter_mut().flat_map(|u| &mut u.takes);
    for t in takes.chain(own.map(|(_, t)| t)) {
        if t.n != 0 && t.how == How::Yard {
            t.from |= falls;
        }
    }
    Ok(())
}

/// Of `cards`, the objects of `a` that go to the graveyard of `seat` when they are given up, and
/// whether others could (CR 404.2, 614.1a).
fn fallen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cards: u32,
    a: &Asked,
) -> Result<(u32, bool), Skip> {
    let moves = activate::zone_moves_replaced(cx)?;
    let (mut falls, mut could) = (0, false);
    for (i, &slot) in a.slots().iter().enumerate() {
        let bit = cards & 1u32 << i;
        let Some(&s) = cx.g.regions().slots.get(usize::from(slot)) else {
            continue;
        };
        if bit == 0 || s.owner() != seat {
            continue;
        }
        // Engine point (wrong): a card that is exiled instead may still come.
        let sure = moves && !gx_state::mutant::on("judge-delve-awaits-what-is-exiled");
        // The effect ends when its source goes, which only an object of the question can.
        if sure && activate::never_falls(cx, (seat, slot), |by| !a.slots().contains(&by)) {
            continue;
        }
        let token = s.status & status::TOKEN != 0;
        if a.strays & bit == 0 && !token && activate::falls(cx, (seat, slot), moves) {
            falls |= bit;
        } else {
            could = true;
        }
        // CR 713.8, 731.3: a melded or merged permanent puts each of its cards there, and has one
        // bit. Engine point (wrong): it is one card.
        could |= s.pile != 0 && !gx_state::mutant::on("judge-pile-is-one-card");
    }
    Ok((falls, could))
}

/// Whether a mana ability the question does not have, or has with other mana, could come once
/// others are activated or the cost `hand` is paid: a condition starts to hold (CR 602.5b, 611.3a),
/// or what forbids, removes or changes abilities or keeps a cost from being paid leaves (CR 611.3b,
/// 613.1f, 614.17). Broad: it asks what could change, not whether that helps. `still` is set where
/// there are conditions and all stay as they are ([`steady`]).
fn frees<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    hand: Option<&Hand>,
    a: &Asked,
    still: &mut bool,
) -> Result<bool, Skip> {
    let slot = |i: u8| a.slots().get(usize::from(i)).copied().unwrap_or(u16::MAX);
    let uses = || a.uses.iter().filter(|u| u.most != 0);
    let hand = hand.filter(|h| h.read());
    // Engine point (wrong): what is off now stays off.
    let steps = hand.is_some() || a.q.delves || a.idle || uses().any(|u| slot(u.obj) != u16::MAX);
    if !steps || gx_state::mutant::on("judge-off-stays-off") {
        return Ok(false);
    }
    cx.pull(ViewId::ReplIndex)?;
    if a.conditions.1 || steady::conditional(cx, seat) {
        *still = steady::stays(cx, seat, a);
        if !*still {
            return Ok(true);
        }
    }
    // What can leave its zone for mana, and the effects that end or change with it.
    let mut gone = a.q.delve;
    for u in uses() {
        let takes = u.takes.iter().filter(|t| t.n != 0 && t.how != How::Tap);
        gone |= takes.fold(u32::from(u.leaves) << (u.obj & 31), |m, t| m | t.from);
    }
    let mut goes = hand.map_or([0; SLOT_WORDS], |h| h.leaves);
    for i in (0..OBJS as u8).filter(|i| gone >> i & 1 != 0) {
        hand::mark(&mut goes, slot(i));
    }
    if goes == [0; SLOT_WORDS] {
        return Ok(false);
    }
    let holding = holding(cx, seat, a.tells())?;
    Ok(goes.iter().zip(&holding).any(|(g, h)| g & h != 0))
}

/// The objects with which an effect or a prohibition that `seat` could feel ends or changes when they leave (CR 611.3b,
/// 614.17): its source, what its condition looks at ([`steady::anew`]), or any object for one that is
/// worked out from others. Not the source of one about that source alone: nothing that is left feels it
/// end. With `told` not for an effect that does no more than give what [`Use::needs`] tells the judge ([`given::told`]):
/// said where one gives an ability at all ([`Asked::is_given`]).
#[inline(never)]
pub(super) fn holding<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    told: given::Told,
) -> Result<[u32; SLOT_WORDS], Skip> {
    if told.gifts {
        return holding_untold(cx, seat, told);
    }
    holding_of(cx, seat, |_, _| false)
}

#[cold]
#[inline(never)]
fn holding_untold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    told: given::Told,
) -> Result<[u32; SLOT_WORDS], Skip> {
    holding_of(cx, seat, |cx, e| given::told(cx, e, told))
}

/// [`holding`] but for the effects `told`.
#[inline(always)]
fn holding_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    told: impl Fn(&Ctx<'_, '_, J, L, G, C>, &CeEntry) -> bool,
) -> Result<[u32; SLOT_WORDS], Skip> {
    cx.pull(ViewId::ReplIndex)?;
    let (mut set, prog) = ([0; SLOT_WORDS], cx.env.derive.prog);
    let mut read = Touch::NONE;
    for e in ce::entries(&cx.d.view()) {
        if e.flags & ce::flag::FULL_WALK != 0 {
            let Some(t) = steady::anew((&*cx.g, prog, seat), &e) else {
                return Ok([u32::MAX; SLOT_WORDS]);
            };
            read = read.and(t);
        }
        // Engine point (wrong): what an effect does to its own source alone is felt once that has left.
        let own = !gx_state::mutant::on("judge-own-effect-felt-by-others")
            && ce::part_of(prog, e.routine, e.part).is_some_and(|p| combat::own(&e, &p));
        if own || told(cx, &e) {
            continue;
        }
        hand::mark(&mut set, e.src as u16);
    }
    if read != Touch::NONE {
        steady::holders(cx.g, read, &mut set);
    }
    let idx = repl_index::read(&*cx.d).map_err(|_| Skip::Stall)?;
    let live = idx.live();
    for i in (0..idx.capacity()).filter(|&i| repl_index::has(&live, i)) {
        let e = idx.entry(i);
        if e.class() == repl_index::class::CANT {
            hand::mark(&mut set, e.source as u16);
        }
    }
    Ok(set)
}

/// Engine point (wrong): what a source gives the others is there without it.
fn effects_outlast() -> bool {
    gx_state::mutant::on("pay-window-effect-outlives-its-source")
}

/// Whether an effect could end or change when the permanent in `slot` leaves while `seat` pays `a`
/// ([`holding`], `told` as there; [`steady::turns`]).
pub(super) fn holds_effects<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    a: &Asked,
    told: given::Told,
) -> bool {
    if effects_outlast() {
        return false;
    }
    let mut me = [0; SLOT_WORDS];
    hand::mark(&mut me, slot);
    steady::turns(cx, seat, a)
        || holding(cx, seat, told).map_or(true, |h| h.iter().zip(&me).any(|(h, m)| h & m != 0))
}

impl Asked {
    /// Notes that cards in the graveyard help to pay (CR 702.66a), also when none is there yet: by its `own` delve,
    /// or by one that a permanent gives it, which another part of its cost can take.
    pub(super) fn has_delve(&mut self, own: bool) {
        self.q.delves = true;
        self.late = own;
    }

    /// Whether an effect gives an object an ability.
    pub(in crate::control) fn is_given(&self) -> bool {
        self.q.given
    }

    /// What of the effects it is about is told ([`given::told`]).
    pub(in crate::control) fn tells(&self) -> given::Told {
        given::Told {
            gifts: self.q.given,
            words: !self.keyed,
            sizes: !(self.measured || self.sized || self.counts || self.varies),
        }
    }

    /// Notes that an effect does.
    pub(super) fn note_given(&mut self, given: bool) {
        self.q.given = given;
    }

    /// Lets the graveyard card in `slot` pay one generic pip (CR 702.66a).
    pub(super) fn delves(&mut self, slot: u16) -> Result<(), Skip> {
        let i = self.obj(slot)?;
        self.q.delve |= 1 << i;
        Ok(())
    }

    /// Lets no mana ability give up object `obj`: a payment that tapped it to help pay does not
    /// give it up for mana after (CR 601.2g, 601.2h); its own abilities still work.
    fn kept(&mut self, obj: u8) {
        let me = 1u32 << (obj & 31);
        for u in self.uses.iter_mut().filter(|u| u.obj == obj && u.leaves) {
            u.most = 0;
        }
        let takes = self.uses.iter_mut().flat_map(|u| &mut u.takes);
        for t in takes.filter(|t| matches!(t.how, How::Leave | How::Exile)) {
            t.from &= !me;
        }
    }

    /// Leaves out the mana abilities that `out` names.
    pub(super) fn without(&mut self, out: impl Fn(&Use) -> bool) {
        let mut to = 0;
        for i in 0..self.n {
            if self.uses.get(i).is_none_or(&out) {
                continue;
            }
            self.uses.swap(to, i);
            self.rows.swap(to, i);
            self.limits.swap(to, i);
            self.iffy.swap(to, i);
            self.turns.swap(to, i);
            to += 1;
        }
        // The sets over all abilities read the free places too.
        let left_out = self.uses.iter_mut().take(self.n).skip(to);
        left_out.for_each(|u| *u = Use::default());
        self.n = to;
    }

    /// Lets no mana ability take the object in `slot` for a part of its cost that `keeps` names.
    pub(super) fn keeps(&mut self, slot: u16, keeps: impl Fn(How) -> bool) {
        let me = self.bits(|s| s == slot);
        let takes = self.uses.iter_mut().flat_map(|u| &mut u.takes);
        for t in takes.filter(|t| keeps(t.how)) {
            t.from &= !me;
        }
    }

    /// Whether a mana ability that costs mana could be activated and then lose its source to
    /// another that makes that mana (CR 605.3a, 113.7a): one with no `{T}` whose source another
    /// ability can move away. The judge pays a cost only from mana made before the activation.
    fn outlives(&self) -> bool {
        // Engine point (wrong): that order is not thought of.
        if gx_state::mutant::on("judge-fed-source-forgotten") {
            return false;
        }
        let uses = || self.question().uses.iter();
        let moves = |by: &Use, x: u8| {
            let takes = by.takes.iter().filter(|t| t.n != 0 && t.how != How::Tap);
            let from = takes.fold(0, |m, t| m | t.from);
            by.most != 0 && (from >> (x & 31) & 1 != 0 || (by.leaves && by.obj == x))
        };
        let shaped = |u: &&Use| u.fee != 0 && u.most != 0 && !u.tap && !u.leaves;
        uses()
            .filter(shaped)
            .any(|u| uses().any(|by| moves(by, u.obj)))
    }

    /// Puts the abilities of one object together.
    pub(super) fn sort(&mut self) {
        let uses = self.uses.get_mut(..self.n).unwrap_or(&mut []);
        for i in 1..uses.len() {
            let mut j = i;
            while j > 0 && uses.get(j - 1).map(|u| u.obj) > uses.get(j).map(|u| u.obj) {
                uses.swap(j - 1, j);
                self.rows.swap(j - 1, j);
                self.limits.swap(j - 1, j);
                self.iffy.swap(j - 1, j);
                self.turns.swap(j - 1, j);
                j -= 1;
            }
        }
    }

    /// Whether the payment can be finished as it stands, for tools and tests that read the plan.
    pub fn ask(&self, plan: &mut Plan) -> Answer {
        self.after(&Change::default(), plan)
    }

    /// Whether the payment can be finished after `c`.
    pub fn says(&self, c: &Change<'_>) -> Answer {
        let mut plan = Plan::NONE;
        self.after(c, &mut plan)
    }

    /// How the payment can be finished after `c`, with no step it does not need; else the answer
    /// that is no yes.
    pub fn way<'a>(&'a self, c: &Change<'a>) -> Result<Way<'a>, Answer> {
        let mut plan = Plan::NONE;
        match self.after(c, &mut plan) {
            Answer::Yes => Way::new(self, c, plan).ok_or(Answer::Unknown(Why::Room)),
            a => Err(a),
        }
    }

    /// [`Self::says`], and how many payments the judge weighed, for a count over many boards.
    pub(super) fn counted(&self, c: &Change<'_>) -> (Answer, u16) {
        let mut plan = Plan::NONE;
        (self.after(c, &mut plan), plan.leaves)
    }

    /// The answer after `c`. What counts a graveyard only adds ways to pay, and more to try on the same
    /// allowance: so it is asked without that first, and a yes stands (CR 601.2g, 605.3a). The larger
    /// question has what that left of the allowance, and is not asked where it is used up.
    fn after(&self, c: &Change<'_>, plan: &mut Plan) -> Answer {
        match self.mixed {
            Some(m) if c.own.is_none() => self.any_split(m, c, plan),
            _ => self.whole(c, plan),
        }
    }

    /// [`Self::after`] of a play whose own cost can be paid in one way.
    fn whole(&self, c: &Change<'_>, plan: &mut Plan) -> Answer {
        if !self.more {
            return self.both(c, plan);
        }
        let (mut all, n) = (self.all(), (self.n as u32).max(1));
        let mut spent = 0;
        if let Some((less, by)) = self.less() {
            let said = less.both(c, plan);
            spent = plan.nodes.saturating_mul(less.n as u32);
            all.work = all.work.saturating_sub(spent);
            if settles(said) || all.work == 0 {
                plan.nodes = spent / n;
                plan.rename(&by);
                return said;
            }
            *plan = Plan::NONE;
        }
        let said = all.both(c, plan);
        plan.nodes = plan.nodes.saturating_add(spent / n);
        said
    }

    /// The same with no regard to that. Mana of different colours are many uses, and the work of a
    /// question is bounded by their number: so it is asked without them first, and a yes stands. Else
    /// it is asked with them: with as much in a payment under way, which has to find what a listing
    /// found, and in a listing with what is left to spend, at least half.
    fn both(&self, c: &Change<'_>, plan: &mut Plan) -> Answer {
        if !self.apart() {
            return self.answer(c, plan);
        }
        let total = Some(c.total.unwrap_or(self.q.total));
        let ((mut first, by), (mut then, to)) =
            (self.pick(turn::EARLY, total), self.pick(turn::LATE, total));
        first.left |= left::AMOUNT;
        let mut said = first.answer(c, plan);
        let (work, mut by) = (plan.nodes.saturating_mul(first.n as u32), by);
        let mut spent = work;
        if said != Answer::Yes {
            if self.lists {
                then.work = self.work.saturating_sub(work).max(self.work / 2);
            }
            *plan = Plan::NONE;
            said = then.answer(c, plan);
            // Of a later question that ran out, only what the first one took is told: `Purse::says`.
            if said != Answer::Unknown(Why::Budget) {
                spent = spent.saturating_add(plan.nodes.saturating_mul(then.n as u32));
            }
            by = to;
        }
        plan.nodes = spent / (self.n as u32).max(1);
        plan.rename(&by);
        said
    }

    /// The answer to this one question after `c`.
    fn answer(&self, c: &Change<'_>, plan: &mut Plan) -> Answer {
        let Some(q) = self.changed(c) else {
            return Answer::Unknown(Why::Room);
        };
        let said = if !self.short && c.life <= self.q.life {
            self.sure(&q, plan, c.life != 0)
        } else if q.more {
            // More life than there is cannot be paid (CR 119.4), if nothing left out gains some.
            Answer::Unknown(Why::More)
        } else {
            Answer::No
        };
        debug_assert!(
            said != Answer::Unknown(Why::Apart) || help_left_apart(),
            "a use was added after the sort"
        );
        if said == Answer::Yes || self.due == 0 && q.uses.iter().all(|u| u.gives == 0) {
            return said;
        }
        self.gained(&q, c.life, said)
    }

    /// The question after `c`; `None` when the pool has no cell for the mana (`mana::merge`).
    fn changed<'q>(&'q self, c: &Change<'q>) -> Option<Question<'q>> {
        let mut q = self.question();
        q.own = c.own.unwrap_or(q.own);
        q.total = c.total.unwrap_or(q.total);
        for (c, &t) in q.pool.iter_mut().zip(c.take.into_iter().flatten()) {
            let left = u32::from(mana::count(*c).saturating_sub(t));
            *c = if left == 0 {
                0
            } else {
                u32::from(mana::key_of(*c)) | left << 16
            };
        }
        for &w in c.add.iter().filter(|&&w| mana::count(w) != 0) {
            let was = q.pool;
            crate::mana::merge(&mut q.pool, w);
            if q.pool == was {
                return None;
            }
        }
        q.life = q.life.saturating_sub(c.life);
        q.tapped |= c.tapped;
        q.gone |= c.gone;
        // Something leaves after all: a condition taken to stay as it is may not.
        q.more |= c.gone != 0 && self.still;
        // `frees` notes nothing for a seat with no ability to activate.
        q.more |= c.turns && (self.conditions.1 || q.uses.iter().all(|u| u.most == 0));
        Some(q)
    }

    /// The question as one of `n` that one window asks, which share what the judge may spend on one:
    /// the same for each, so no answer depends on which is asked first.
    pub(super) fn share(mut self, n: u32) -> Self {
        self.work /= n.max(1);
        self
    }

    /// The question for a yes the player can follow: where an ability's own cost gives its source up
    /// and also taps what it chooses, the engine lets no mana ability tap that source
    /// (`activate::costs::outer`), though the rules do (CR 601.2g, 601.2h). A no is then not known.
    pub(super) fn as_asked(mut self) -> Self {
        let taps = self.uses.iter_mut().flat_map(|u| &mut u.takes);
        for t in taps.filter(|t| t.how == How::Tap && t.from & self.kept != 0) {
            t.from &= !self.kept;
            self.left |= left::LEG;
        }
        self
    }

    /// The judge's answer to `q`. It counts the life costs take, not what an ability loses or
    /// deals besides ([`Use::hurts`]): where life is paid too, a yes is not known if the plan loses
    /// more than it leaves (CR 119.4, 120.3a).
    /// `owes`: life is paid outside the question.
    fn sure(&self, q: &Question<'_>, plan: &mut Plan, owes: bool) -> Answer {
        let a = judge_in(q, self.work, plan);
        // Engine point (wrong): life an ability takes besides its cost is there to pay with.
        let forgets = gx_state::mutant::on("judge-life-lost-is-there-to-pay");
        if a != Answer::Yes || forgets || q.uses.iter().all(|u| u.hurts == 0) {
            return a;
        }
        let doubt = |p: &Plan| {
            let sum = |of: fn(&Use) -> u16| {
                let by = |s: &Step| Some((q.uses.get(usize::from(s.by))?, s.times));
                let used = p.steps().iter().filter_map(by);
                used.fold(0u32, |n, (u, t)| {
                    n.saturating_add(u32::from(of(u)) * u32::from(t))
                })
            };
            let (paid, lost) = (sum(|u| u.life), sum(|u| u.hurts));
            // Engine point (wrong): a creature tapped to help loses what its mana ability would.
            let wide = gx_state::mutant::on("judge-a-tap-to-help-loses-life")
                && p.steps().iter().any(|s| {
                    let obj = q.uses.get(usize::from(s.by)).map(|u| u.obj);
                    q.uses.iter().any(|u| Some(u.obj) == obj && u.hurts != 0)
                });
            let over = lost != 0 && paid.saturating_add(lost) > q.life;
            (owes || self.owes || paid != 0) && (over || wide)
        };
        if doubt(plan) {
            plan.thin(q);
        }
        if doubt(plan) {
            Answer::Unknown(Why::Hurt)
        } else {
            a
        }
    }
}
