//! `gx-core::control::question::packed::steps`: the rules code behind the packed search ([`Real`];
//! CR 601.2g, 605.3a).
//!
//! [`Steps`] keeps the way from the start of the question by what its steps are in the game
//! ([`super::log`]) and makes it anew each time, on the game itself, inside one savepoint
//! ([`real::within`]): so a type that a later step needs is chosen when its unit is made. After it the
//! board is read again, rows and all.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows" and
//! "Real steps inside a listing".

use gx_state::event::{Guard, guard, undo_guard};

use super::log::{Log, Rec};
use super::loss::{Loss, Terms};
use super::window::{Begun, Under, begun, rows_under};
use super::*;
use crate::control::cast::{convoke, delve};
use crate::control::real::{self, Went};
use crate::control::{Ask as Asks, Flow, activate::unit_pick, loops, spend, stall};
use crate::legal::{self, Sink, arg_of, class, class_of, code};
use crate::payment::search::{
    Answer, Ask, LEVELS, Move, Next, Plan, Told, Use as Spends, Why, search_next, search_real,
};
use crate::payment::table::{Made, Real, Step};

/// Entries of a list that are read.
const LIST: usize = 64;
/// The code of slot 0 in a list of objects.
const FIRST: u32 = 16;
/// Handler runs of a pick list.
const PICKS: usize = 256;

/// What came of a question.
#[derive(Clone, Copy, Debug)]
pub struct Said {
    /// The answer.
    pub told: Told,
    /// Real steps that were made for it.
    pub made: u32,
    /// What the abilities take that were left out ([`Terms::may`]).
    pub left: Loss,
}

/// The payment `of` of `seat` answered by the packed search, with the rules code for the steps that the
/// records do not hold; on a yes with the way. Leaves the game as it is.
pub fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    of: Of,
) -> Result<(Said, Option<Way>), Left> {
    ask_as(cx, seat, of, Terms::ANY)
}

/// [`ask`] of the cost `ab` that an instruction makes of `seat` with the source in `slot`, for the restricted mana
/// that `admit` has, its hybrid and Phyrexian symbols paid as `symbols` says (CR 118.12, 601.2g, 601.2h).
pub(in crate::control) fn ask_made<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (ab, admit, symbols): (&Ability<'_>, u128, u16),
) -> Result<(Said, Option<Way>), Left> {
    let said = Announced {
        ability: Some(*ab),
        ..Announced::default()
    };
    ask_said(
        cx,
        seat,
        (
            Of::Made {
                slot,
                admit,
                symbols,
            },
            said,
        ),
        Terms::ANY,
    )
}

/// [`ask`] for a plan that keeps to `terms`, at their price if they have one.
pub fn ask_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    of: Of,
    terms: Terms,
) -> Result<(Said, Option<Way>), Left> {
    ask_said(cx, seat, (of, Announced::default()), terms)
}

/// [`ask_as`], `said` what is known of the play already.
fn ask_said<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (of, said): (Of, Announced<'_>),
    terms: Terms,
) -> Result<(Said, Option<Way>), Left> {
    let mut b = Board::NONE;
    fill_under(
        cx,
        seat,
        (of, said),
        (terms.price, Known::default()),
        &mut b,
    )?;
    let (left, out) = terms.apply(cx, &mut b);
    let said = real::within(cx, |cx| {
        let mut steps = Steps::new(cx, (seat, of, terms), (&b, out));
        steps.said.ability = said.ability;
        let (play, mut plan) = (b.play(), Plan::EMPTY);
        let ask = Ask {
            seat: &b.seat,
            state: &b.state,
            play: &play,
            taps_only: false,
        };
        let told = search_real(&ask, &mut plan, &mut steps);
        let yes = told.answer == crate::payment::search::Answer::Yes;
        let way = if yes { steps.finish(&plan)? } else { None };
        let made = steps.made;
        Ok((Said { told, made, left }, way))
    });
    Ok(said?)
}

/// Whether the payment `of` of `seat`, which stands as `b` says, can be finished by a way that holds
/// `next`. The rules code makes steps only where the records alone do not settle it; `under` are then the
/// abilities under way, those of `next`.
pub fn ask_next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, of): (u8, Of),
    b: &Board,
    (next, under): (&Next, &[Under]),
) -> Result<Answer, StepError> {
    let play = b.play();
    let ask = Ask {
        seat: &b.seat,
        state: &b.state,
        play: &play,
        taps_only: false,
    };
    let told = search_next(&ask, next, None).answer;
    if told != Answer::Limit(Why::Open) {
        return Ok(told);
    }
    real::within(cx, |cx| {
        let mut steps = Steps::new(cx, (seat, of, Terms::ANY), (b, [0; SLOT_WORDS]));
        steps.under = under;
        Ok(search_next(&ask, next, Some(&mut steps)).answer)
    })
}

/// The same once `rec` is made: the rules code makes it, and `under` is under way.
pub(super) fn ask_after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, of): (u8, Of),
    b: &Board,
    rec: Rec,
    under: &[Under],
) -> Result<Answer, StepError> {
    const OPEN: Answer = Answer::Limit(Why::Open);
    real::within(cx, |cx| {
        let mut steps = Steps::new(cx, (seat, of, Terms::ANY), (b, [0; SLOT_WORDS]));
        let mut to = Board::NONE;
        if !steps.start(rec, &mut to)? {
            return Ok(OPEN);
        }
        steps.under = under;
        let Ok(begun) = begun(steps.cx, under, &mut to) else {
            return Ok(OPEN);
        };
        steps.last = to;
        let play = to.play();
        let ask = Ask {
            seat: &to.seat,
            state: &to.state,
            play: &play,
            taps_only: false,
        };
        Ok(search_next(&ask, &begun.next(None), Some(&mut steps)).answer)
    })
}

/// Makes the mana abilities of `way` in the game that it was found in, or a copy of it.
pub fn make<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    way: &Way,
) -> Result<Went, StepError> {
    run(cx, seat, &way.log).map(|r| r.0)
}

/// Uses the source of plain mana `at`, a slot and an ability, which asks nothing.
pub fn tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Result<Went, StepError> {
    real::one(cx, seat, at, &mut |_, _, _| Ok(None), None)
}

/// What a plan has for the play itself once its mana abilities are used, by slots.
#[derive(Clone, Copy)]
pub struct Way {
    /// The permanents that help to pay.
    pub help: [u32; SLOT_WORDS],
    /// The cards that pay generic pips.
    pub delve: [u32; SLOT_WORDS],
    /// What its own parts take.
    pub own: [u32; SLOT_WORDS],
    log: Log,
}

impl core::fmt::Debug for Way {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (name, set) in [
            ("help", self.help),
            ("delve", self.delve),
            ("own", self.own),
        ] {
            for slot in (0..32 * SLOT_WORDS as u16).filter(|&s| hand::has(&set, s)) {
                write!(f, "{name} {slot} ")?;
            }
        }
        self.log.fmt(f)
    }
}

impl Way {
    /// The mana that pays for the play.
    pub fn pays(&self) -> impl Iterator<Item = u32> + Clone + '_ {
        self.log.pays(Log::PLAY)
    }

    /// How many mana abilities it uses.
    pub fn steps(&self) -> usize {
        self.log.recs().len()
    }

    /// The mana abilities it uses, by slot and number, but for the sources of plain mana.
    pub fn uses(&self) -> impl Iterator<Item = (u16, u8)> + '_ {
        let recs = self.log.recs().iter().filter(|r| !r.plain);
        recs.map(|r| (r.slot, r.ability))
    }
}

/// Has the objects help to pay in the window of frame `f` that `way` names for it (CR 702.51a, 702.126a),
/// and exiles the cards that it names for delve (CR 702.66a). False where the rules code refuses it.
pub fn help<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    way: &Way,
) -> Result<bool, StepError> {
    let some = |s: &[u32; SLOT_WORDS]| s.iter().any(|&w| w != 0);
    if some(&way.help) {
        let opened = convoke::answer(cx, f, seat, code(class::CHOOSE, convoke::OPEN));
        if !picks(cx, f, opened, way.help)? {
            return Ok(false);
        }
    }
    if some(&way.delve) {
        let opened = delve::answer(cx, f, seat, code(class::CHOOSE, delve::OPEN));
        return picks(cx, f, opened, way.delve);
    }
    Ok(true)
}

/// Whether the payment around the mana ability in frame `f`, whose mana is in the pool of `seat`, can be
/// finished after it (CR 601.2g, 605.3a): the rules code makes the rest of the ability, with the first pick
/// that each list has, and the search is asked about what stands then. False where that is not known.
#[cold]
#[inline(never)]
pub fn finishes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    let Some(around) = cx.frame(f.below) else {
        return Ok(false);
    };
    real::within(cx, |cx| {
        let went = real::ended(cx, f, &mut |cx, top, ask| {
            let Some(ask) = ask else { return Ok(None) };
            let mut buf = [0u32; LIST];
            let mut sink = Sink::head(&mut buf);
            legal::try_enumerate(cx, top, ask.kind, &mut sink)?;
            let n = (sink.count() as usize).min(LIST);
            let list = buf.get(..n).unwrap_or(&[]);
            Ok(ended(list).or_else(|| list.first().copied()))
        })?;
        if went != Went::Done {
            return Ok(false);
        }
        let mut said = [
            Of::Window(around),
            Of::Rest(around, Without::Unknown),
            Of::Rest(around, Without::Others),
        ]
        .into_iter()
        .filter_map(|of| ask(cx, seat, of).ok());
        Ok(said.next().is_some_and(|(_, way)| way.is_some()))
    })
}

/// Answers the pick list that `opened` above frame `f` with the objects `set`, as far as it has them.
fn picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    opened: Result<(), StepError>,
    mut set: [u32; SLOT_WORDS],
) -> Result<bool, StepError> {
    match opened {
        Err(StepError::OutOfRange) => return Ok(false),
        r => r?,
    }
    for _ in 0..PICKS {
        let top = cx.top().ok_or(StepError::NoGame)?;
        if top.at == f.at {
            return Ok(true);
        }
        match crate::control::dispatch(cx, top)? {
            Flow::Continue => {}
            Flow::Over | Flow::Halt(_) => return Ok(false),
            Flow::Decide(ask) => {
                let mut buf = [0u32; LIST];
                let mut sink = Sink::head(&mut buf);
                legal::try_enumerate(cx, top, ask.kind, &mut sink)?;
                let n = (sink.count() as usize).min(LIST);
                let list = buf.get(..n).unwrap_or(&[]);
                let Some(c) = named(&mut set, list).or_else(|| ended(list)) else {
                    return Ok(false);
                };
                if !real::answer(cx, top, ask, c)? {
                    return Ok(false);
                }
            }
        }
    }
    Ok(false)
}

/// The first entry of `list` that names an object of `set`, which is taken off; the end of the list
/// once none is left there.
pub(super) fn named(set: &mut [u32; SLOT_WORDS], list: &[u32]) -> Option<u32> {
    if set.iter().all(|&w| w == 0) {
        return ended(list);
    }
    let slot = |c: u32| u16::try_from(arg_of(c).checked_sub(FIRST)?).ok();
    let mine =
        |c: &&u32| class_of(**c) == class::CHOOSE && slot(**c).is_some_and(|s| hand::has(set, s));
    let c = *list.iter().find(mine)?;
    let s = slot(c)?;
    *set.get_mut(usize::from(s) / 32)? &= !(1 << (s % 32));
    Some(c)
}

/// The entry of `list` that ends it.
fn ended(list: &[u32]) -> Option<u32> {
    list.iter().find(|&&c| class_of(c) == class::DONE).copied()
}

/// The real steps of a question.
struct Steps<'c, 'a, 'e, 'u, J, L: ?Sized, G: GameStore, C> {
    cx: &'c mut Ctx<'a, 'e, J, L, G, C>,
    seat: u8,
    of: Of,
    /// What the plan leaves alone, and the price it pays.
    terms: Terms,
    /// The total as it was locked.
    total: Pips,
    /// The card of the play, which goes on the stack before the first step (CR 601.2a, 601.2g): a step made
    /// where it is would count it, as one of the hand or of a graveyard. And the zone it is in till then.
    card: Option<((u16, u8), u8)>,
    /// The way to the board before each open step, and to the one that stands.
    way: [Log; 1 + LEVELS as usize],
    at: usize,
    /// How many ways each open step has, as far as they are known: that of the way `at` at `at`.
    ways: [u32; 1 + LEVELS as usize],
    /// Whether each open step is [`Step::fixed`].
    fixed: [bool; 1 + LEVELS as usize],
    /// What was seen of the open step that was made last.
    open: Open,
    stands: Option<Guard>,
    /// Whether the game is at the end of the way `at`, and not where a later try left it.
    there: bool,
    made: u32,
    /// The board that stands, as the search has it.
    last: Board,
    /// The mana abilities under way, whose rows each board names alike ([`rows_under`]).
    under: &'u [Under],
    /// The permanents that no step may give up ([`Board::keep`]). The board that is read after a step does
    /// not have one that is gone, so it can't say that one of them left.
    keep: [u32; SLOT_WORDS],
    /// What stays of the play once it is announced: its ability is read before the first step.
    said: Announced<'u>,
}

impl<'c, 'a, 'e: 'u, 'u, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>
    Steps<'c, 'a, 'e, 'u, J, L, G, C>
{
    /// No step made yet of the payment `of` of `seat`, which stands as `b` says.
    fn new(
        cx: &'c mut Ctx<'a, 'e, J, L, G, C>,
        (seat, of, terms): (u8, Of, Terms),
        (b, out): (&Board, [u32; SLOT_WORDS]),
    ) -> Self {
        let slots = cx.g.regions().slots;
        let zone = |slot: u16| slots.get(usize::from(slot)).map(|s| s.zone);
        let card = b.card.and_then(|id| Some((id, zone(id.0)?)));
        let mut keep = [0; SLOT_WORDS];
        for (i, &slot) in b.seat.slots.iter().enumerate() {
            if b.keep >> i & 1 != 0 {
                hand::mark(&mut keep, slot);
            }
        }
        Self {
            cx,
            seat,
            of,
            terms,
            total: b.total,
            card,
            way: [Log::start(b, out); 1 + LEVELS as usize],
            at: 0,
            ways: [0; 1 + LEVELS as usize],
            fixed: [false; 1 + LEVELS as usize],
            open: Open::default(),
            stands: None,
            there: card.is_none(),
            made: 0,
            last: *b,
            under: &[],
            keep,
            said: Announced {
                from: card.map(|c| c.1),
                ability: None,
                source: None,
            },
        }
    }

    /// Whether every permanent that has to stay is still there. One that was tapped to help to pay is given
    /// up by no mana ability after that (CR 601.2g, 601.2h, 702.51a).
    fn kept(&mut self) -> bool {
        let r = self.cx.g.regions();
        let field = zone::battlefield(r.n);
        let mut slots = (0u16..).zip(r.slots);
        self.keep == [0; SLOT_WORDS]
            || slots.all(|(i, s)| s.zone == field || !hand::has(&self.keep, i))
    }

    /// Makes `rec` before anything else and reads the board there is then; `false` where that fails. A
    /// unit whose type is a choice has any of them until a later step or the total names one.
    fn start(&mut self, rec: Rec, to: &mut Board) -> Result<bool, StepError> {
        let mut log = Log::NONE;
        let y = activate::question::adds(self.cx, (self.seat, rec.slot), rec.ability, true)?;
        let y = y.unwrap_or_default();
        let units = (y.key, y.mask & !how::BITS, y.n);
        let noted = y.n == 0 || log.rests(units, false).is_some();
        if !noted || log.push(rec).is_none() || self.run(&log)? != Went::Done {
            return Ok(false);
        }
        let (of, at) = ((self.of, self.said), (self.terms.price, Known::default()));
        if fill_under(self.cx, self.seat, of, at, to).is_err() || log.seal(to).is_none() {
            return Ok(false);
        }
        to.total = self.total;
        self.way = [log; 1 + LEVELS as usize];
        Ok(true)
    }

    /// Takes back what stands.
    fn undo(&mut self) -> Result<(), StepError> {
        match self.stands.take() {
            Some(m) => Ok(undo_guard::<J, L, G>(self.cx.g, self.cx.d, self.cx.log, m)?),
            None => Ok(()),
        }
    }

    /// Makes the way `log` from the start of the question.
    fn run(&mut self, log: &Log) -> Result<Went, StepError> {
        self.undo()?;
        // CR 602.2b: the ability is announced before any mana is made.
        if self.said.ability.is_none()
            && let Of::Play { code, .. } = self.of
            && let Action::Activate { slot, ability } | Action::Mana { slot, ability } =
                decode(code)
        {
            self.cx.pull(ViewId::Chars)?;
            let prog = self.cx.env.derive.prog;
            self.said.ability = activate::ability_of(self.cx.g, &*self.cx.d, prog, slot, ability);
            let s = self.cx.g.regions().slots.get(usize::from(slot));
            self.said.source = s.map(|s| ObjRef {
                slot,
                incarnation: s.incarnation,
            });
        }
        self.stands = Some(guard::<J, L, G>(self.cx.g, self.cx.log).map_err(stall)?);
        if let Some(((slot, face), _)) = self.card
            && !cast::on_stack::stay(self.cx, (slot, self.seat, face))?
        {
            return Ok(Went::Fails);
        }
        self.made += log.recs().len() as u32;
        let (went, open) = run(self.cx, self.seat, log)?;
        self.open = open;
        Ok(match went {
            Went::Done if !self.kept() => Went::Fails,
            went => went,
        })
    }

    /// The whole way, with the steps of `plan`, which goes on from the board that stands; `None` if a
    /// source of plain mana is not found.
    fn finish(&mut self, plan: &Plan) -> Result<Option<Way>, StepError> {
        let b = self.last;
        let slots = |set: Set| {
            let mut out = [0u32; SLOT_WORDS];
            for (i, &slot) in b.seat.slots.iter().enumerate() {
                if set >> i & 1 != 0 {
                    hand::mark(&mut out, slot);
                }
            }
            out
        };
        let row = |i: usize| b.seat.row.get(i).map_or(0, |r| bit(r.obj));
        let help = (0..64usize).filter(|&i| plan.help >> i & 1 != 0);
        let mut way = Way {
            help: slots(help.fold(0, |m, i| m | row(i))),
            delve: slots(plan.delve),
            own: slots(plan.own.iter().fold(plan.sum, |m, s| m | s)),
            log: self.way.get(self.at).copied().unwrap_or(Log::NONE),
        };
        let play = b.play();
        let from = Ask {
            seat: &b.seat,
            state: &b.state,
            play: &play,
            taps_only: false,
        };
        let path = (plan.steps(), plan.uses());
        let found = way.log.add(self.cx, &from, path, None)?;
        Ok(found.map(|()| way))
    }

    /// [`Real::make`], which has no word for an engine out of room.
    fn next(
        &mut self,
        from: &Ask,
        path: (&[Move], &[Spends]),
        (way, owe): (u16, u8),
        to: &mut Board,
    ) -> Result<Made, StepError> {
        // Another open step may have been made after it since.
        let ways = self.ways.get_mut(self.at).ok_or(StepError::OutOfRange)?;
        if way == 0 {
            *ways = 1;
        } else if u32::from(way) >= *ways {
            return Ok(Made::NoWay);
        }
        let mut log = self.way.get(self.at).copied().unwrap_or(Log::NONE);
        // The sources of plain mana are looked for on the board of `from`.
        if !self.there && path.1.iter().any(|u| u.from != 0) {
            self.run(&log)?;
        }
        self.there = false;
        if log.add(self.cx, from, path, Some(way))?.is_none() {
            return Ok(Made::Unseen);
        }
        let went = self.run(&log)?;
        // Not those of a step that only led to this one.
        let ways = self.ways.get_mut(self.at).ok_or(StepError::OutOfRange)?;
        *ways = self.open.ways.max(*ways);
        if let Some(fixed) = self.fixed.get_mut(self.at) {
            *fixed = self.open.fixed;
        }
        match went {
            Went::Done => {}
            // No way has this number. One after it can be another one, where the answers that come first ask for more.
            Went::Fails if self.open.beyond && u32::from(way) + 1 >= *ways => {
                return Ok(Made::NoWay);
            }
            Went::Fails => return Ok(Made::Fails),
            // Short: its cost needs a window of its own, which a step does not open.
            Went::Short | Went::Asks(_) | Went::Unseen | Went::Far => return Ok(Made::Unseen),
        }
        let of = (self.of, self.said);
        let at = (self.terms.price, Known::default());
        if fill_under(self.cx, self.seat, of, at, to).is_err() {
            return Ok(Made::Unseen);
        }
        log.out = self.terms.apply(self.cx, to).1;
        to.total = self.total;
        for (i, &slot) in to.seat.slots.iter().enumerate() {
            to.keep |= Set::from(hand::has(&self.keep, slot)) << i & to.seat.field;
        }
        let at = self.way.get_mut(self.at + 1);
        let Some(at) = at.filter(|_| log.seal(to).is_some()) else {
            return Ok(Made::Unseen);
        };
        *at = log;
        // One that is done has the rows of the game: the other types it can make, and the uses it has left.
        for u in self.under.iter().take(owe.into()) {
            if rows_under(self.cx, (&mut *to, &mut Begun::default()), u).is_err() {
                return Ok(Made::Unseen);
            }
        }
        // One of those under way too, if its source has left.
        to.begun_before(from, path.0);
        self.at += 1;
        self.there = true;
        self.last = *to;
        Ok(Made::Yes)
    }
}

impl<'e: 'u, 'u, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource> Real
    for Steps<'_, '_, 'e, 'u, J, L, G, C>
{
    fn make(
        &mut self,
        from: &Ask,
        path: (&[Move], &[Spends]),
        way: u16,
        owe: u8,
        to: &mut Board,
    ) -> Made {
        self.next(from, path, (way, owe), to)
            .unwrap_or(Made::Unseen)
    }

    fn back(&mut self) {
        self.at = self.at.saturating_sub(1);
        self.there = false;
    }

    /// The fingerprint that finds a loop, which leaves out only what no rule reads (CR 104.4b).
    fn mark(&mut self) -> u64 {
        let clamp = *self.cx.env.derive.prog.tally_clamp();
        loops::fingerprint(self.cx.g, &clamp).max(1)
    }

    fn last(&self) -> Step {
        let base = |at: usize| self.way.get(at).map_or(usize::MAX, |log| log.base.into());
        Step {
            sources: [base(self.at), base(self.at + 1)],
            fixed: self.fixed.get(self.at).copied().unwrap_or(false),
        }
    }
}

/// What was seen of the step that answers by number.
#[derive(Clone, Copy, Debug, Default)]
struct Open {
    /// How many ways it has along the one that was made.
    ways: u32,
    /// Whether it was made, and has no way of that number.
    beyond: bool,
    /// [`Step::fixed`].
    fixed: bool,
}

/// Makes the steps of `log`: what became of them, and of the one that answers by number.
fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    log: &Log,
) -> Result<(Went, Open), StepError> {
    let mut open = Open::default();
    let was = core::mem::replace(&mut cx.env.planned, true);
    let went = part(cx, (seat, log), (0, log.recs().len()), &mut open);
    cx.env.planned = was;
    Ok((went?, open))
}

/// Makes the steps from `from` up to `to`. One whose source an earlier step gives up is begun before
/// that, and the steps up to it are made while its mana cost is asked for (CR 113.7a, 602.2b, 605.3a).
fn part<'a, 'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'a, 'e, J, L, G, C>,
    (seat, log): (u8, &Log),
    (mut from, to): (usize, usize),
    open: &mut Open,
) -> Result<Went, StepError> {
    while from < to {
        let i = log.outer(from, to);
        let Some(rec) = log.recs().get(i) else {
            return Ok(Went::Fails);
        };
        let mut seen = Open::default();
        if rec.way.is_some() {
            *open = seen;
        }
        let Some(ability) = ability(cx, seat, rec)? else {
            return Ok(Went::Fails);
        };
        if rec.way.is_some() {
            cx.pull(ViewId::Chars)?;
            let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, rec.slot, ability);
            let untaps = |ab: &Ability<'_>| ab.costs.iter().any(|l| l.part().does == Does::Untap);
            seen.fixed = ab.is_some_and(|ab| fixed(&ab) && !untaps(&ab));
        }
        let mut says = Says::new(rec, log, i as u8);
        let at = (rec.slot, ability);
        let mut before = |cx: &mut Ctx<'a, 'e, J, L, G, C>| part(cx, (seat, log), (from, i), open);
        let inside: Option<&mut real::Inside<'_, 'a, 'e, J, L, G, C>> =
            if i == from { None } else { Some(&mut before) };
        let mut say = |cx: &mut Ctx<'a, 'e, J, L, G, C>, top, ask| match ask {
            Some(ask) => says.say(cx, top, ask),
            None => {
                let paid = activate::pay_with(cx, top, log.pays(i as u8))?;
                Ok(paid.then_some(0))
            }
        };
        let went = if rec.rest {
            let f = cx.top().ok_or(StepError::NoGame)?;
            real::ended(cx, f, &mut say)?
        } else {
            real::one(cx, seat, at, &mut say, inside)?
        };
        if rec.way.is_some() {
            (seen.ways, seen.beyond) = (says.ways, went == Went::Done && says.way != 0);
            *open = seen;
        }
        if went != Went::Done || says.way != 0 {
            return Ok(if went == Went::Done {
                Went::Fails
            } else {
                went
            });
        }
        from = i + 1;
    }
    Ok(Went::Done)
}

/// The ability of the source of `rec` that adds the type it wants: abilities that differ in the type
/// alone are one row, and one source of plain mana.
fn ability<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    rec: &Rec,
) -> Result<Option<u8>, StepError> {
    let ty = rec.types.iter().position(|&n| n != 0);
    let ty = 1u8 << ty.unwrap_or(rec.mask.trailing_zeros() as usize & 7);
    let types = |y: Yield| match y.words {
        _ if y.n != 0 => y.mask,
        [a, b] => [a, b]
            .iter()
            .filter(|w| **w != 0)
            .fold(0, |m, &w| m | crate::mana::type_mask(mana::key_of(w))),
    };
    if rec.plain {
        cx.pull(ViewId::Chars)?;
        let mut want = activate::mana_mask(cx, rec.slot)?;
        let mut other = None;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, rec.slot, i);
            let Some(ab) = ab else { continue };
            let ready = activate::try_ready(cx, seat, rec.slot, &ab, true)?;
            let y = activate::question::adds(cx, (seat, rec.slot), i, true)?;
            if ready && y.is_some_and(|y| types(y) & ty != 0) {
                return Ok(Some(i));
            }
            other = other.or(ready.then_some(i));
        }
        // The type may be that of what a trigger adds to it (CR 106.12a).
        return Ok(other);
    }
    if rec.mask.count_ones() < 2 {
        return Ok(Some(rec.ability));
    }
    let before = (rec.mask & (ty - 1)).count_ones() as u8;
    let mut adds = |i| activate::question::adds(cx, (seat, rec.slot), i, true);
    let one = adds(rec.ability)?
        .map(types)
        .is_some_and(u8::is_power_of_two);
    // Else the choice is a trigger's (CR 106.12a), and the row is one ability.
    let each = one && adds(rec.ability + before)?.map(types) == Some(ty);
    Ok(Some(rec.ability + if each { before } else { 0 }))
}

/// How one step answers what it asks.
struct Says<'r> {
    rec: &'r Rec,
    log: &'r Log,
    i: u8,
    /// The picks and the types it has not named yet.
    picks: [u16; 8],
    types: [u8; mana::TYPES],
    /// What is left of the number of its way, and how many ways there are along it.
    way: u32,
    ways: u32,
}

impl<'r> Says<'r> {
    fn new(rec: &'r Rec, log: &'r Log, i: u8) -> Self {
        let mut picks = [u16::MAX; 8];
        for (to, &p) in picks.iter_mut().zip(&rec.picks).take(rec.n.into()) {
            *to = p;
        }
        Self {
            rec,
            log,
            i,
            picks,
            types: rec.types,
            way: rec.way.unwrap_or(0).into(),
            ways: 1,
        }
    }

    /// The entry of `list` for the X that the ability in frame `f` announces (CR 107.3a), or for the type of the
    /// mana of a trigger that hears its tap (CR 605.4a); `None` where it asks for neither.
    fn told(&mut self, f: FrameRef, list: &[u32]) -> Option<Option<u32>> {
        if f.pc == activate::stage::ANNOUNCE {
            let c = code(class::CHOOSE, self.rec.x.into());
            return Some(list.contains(&c).then_some(c));
        }
        if f.pc != activate::stage::FOR_MANA {
            return None;
        }
        let mut words = [0; mana::TYPES];
        let types = (0..mana::TYPES as u8).filter(|t| self.rec.mask >> t & 1 != 0);
        for (w, t) in words.iter_mut().zip(types) {
            *w = mana::word(mana::key(0, t, 0), 1);
        }
        let n = self.rec.mask.count_ones() as usize;
        let same = n == list.len();
        Some(
            same.then(|| self.colour(words.get(..n).unwrap_or(&[]), list))
                .flatten(),
        )
    }

    /// The code that answers what frame `top` asks.
    fn say<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        top: FrameRef,
        ask: Asks,
    ) -> Result<Option<u32>, StepError> {
        let mut buf = [0u32; LIST];
        let mut sink = Sink::head(&mut buf);
        legal::try_enumerate(cx, top, ask.kind, &mut sink)?;
        let n = (sink.count() as usize).min(LIST);
        let list = buf.get(..n).unwrap_or(&[]);
        let below = (top.kind == FrameKind::Choose).then(|| cx.frame(top.below));
        let of = below.unwrap_or(Some(top));
        let of = of.filter(|f| f.kind == FrameKind::Activate);
        if of.is_some_and(|f| f.pc == activate::stage::COSTS) {
            // Several objects of one part are asked for by a frame of their own.
            for p in &mut self.picks {
                let c = code(class::CHOOSE, u32::from(*p) + FIRST);
                if *p != u16::MAX && list.contains(&c) {
                    *p = u16::MAX;
                    return Ok(Some(c));
                }
            }
            if self.picks.iter().all(|&p| p == u16::MAX)
                && let Some(&done) = list.iter().find(|&&c| class_of(c) == class::DONE)
            {
                return Ok(Some(done));
            }
        } else if top.pc == activate::stage::PAY && top.kind == FrameKind::Activate {
            return spends(cx, top, list, self.log.pays(self.i));
        } else if self.rec.way.is_none()
            && let Some(said) = of.and_then(|f| self.told(f, list))
        {
            return Ok(said);
        } else if let Some(f) = of
            && (self.rec.way.is_none() || self.rec.mask.count_ones() > 1)
            && let Some((_, words, n)) = unit_pick::words(cx, f)
        {
            return Ok(self.colour(words.get(..n).unwrap_or(&[]), list));
        }
        if self.rec.way.is_none() {
            return Ok(None);
        }
        let Some(k) = self.way.checked_rem(list.len() as u32) else {
            return Ok(None);
        };
        self.way /= list.len() as u32;
        self.ways = self.ways.saturating_mul(list.len() as u32);
        Ok(list.get(k as usize).copied())
    }

    /// The option of a unit whose type is still to be named; of any type if none is.
    fn colour(&mut self, words: &[u32], list: &[u32]) -> Option<u32> {
        let ty = |w: &u32| usize::from(mana::ty(mana::key_of(*w)));
        let left = |w: &u32| self.types.get(ty(w)).is_some_and(|&n| n != 0);
        let i = words.iter().position(left);
        if let Some(t) = i
            .and_then(|i| words.get(i))
            .and_then(|w| self.types.get_mut(ty(w)))
        {
            *t -= 1;
        }
        let lowest = || (0..words.len()).min_by_key(|&i| words.get(i).map_or(0, ty));
        let c = code(class::CHOOSE, i.or_else(lowest)? as u32);
        list.contains(&c).then_some(c)
    }
}

/// The option of frame `f` that spends just the units `pays` (CR 118.3a, 601.2h).
pub(super) fn spends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    list: &[u32],
    pays: impl Iterator<Item = u32> + Clone,
) -> Result<Option<u32>, StepError> {
    let seat = super::super::super::pay::payer(cx, f);
    let pool = crate::mana::pool(cx.g, seat);
    for &c in list.iter().filter(|&&c| class_of(c) == class::CHOOSE) {
        let Some(way) = spend::way(cx, f, arg_of(c))? else {
            continue;
        };
        if spend::takes(&pool, &way, pays.clone()) {
            return Ok(Some(c));
        }
    }
    Ok(None)
}
