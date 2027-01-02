//! `gx-server::session`: one seated game: setup, step, pose, validate,
//! apply, and the messages each seat is sent.
//!
//! A session owns its store, `derived`, `Scratch` and program. It steps the
//! engine under the `Full` journal into a collector, so the events of each
//! transition are known; after each transition it writes, for every seat,
//! the events that seat may see ([`crate::view`]) and, for the seat to act,
//! the decision with its options. An answer is checked against the options
//! listed for the posed decision before the engine sees it (the client sends
//! intents only); a refused answer changes nothing. The same setup and the
//! same answers give the same game: [`Session::export`] writes both and
//! [`Session::replay`] plays them again.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md),
//! [13-multiplayer.md](../../../docs/hld/13-multiplayer.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_core::control::game::{self, Options};
use gx_core::control::{Decision, DecisionKind, Env, Outcome, StepError, StoreRng};
use gx_state::event::EmitStore;
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4 as lay;
use gx_view::ce::part::Program;

mod attack;
mod deferred;
#[cfg(test)]
mod deferred_tests;
mod divide;
mod full;
mod held;
mod lines;
mod native;
mod search;
mod snap;
mod watch;

use snap::Snap;

pub use search::{Position, SearchJob};

use crate::deal::{Deal, Dealt};
use crate::json::Out;
use crate::posed::{self, Posed};
use crate::record::{self, Collect};
use crate::view::{self, Defs, For, Numbers};

/// The session's store: the four-seat layout (13: four-seat pods).
pub type St = lay::Store;
/// Its `derived`.
pub type Dv = lay::Derived;
/// Its `Scratch`.
pub use gx_state::scratch::n4::Scratch;
/// A store with its `derived`.
type Buffers = (Box<St>, Box<Dv>);
/// Seats of the layout.
pub const N: usize = lay::N;

/// Wire protocol version (17). 2: a decision's `tag` counts the seat's own decisions, `over` has no
/// count of all seats' decisions, and `seq` counts the messages to one recipient.
pub const VERSION: i64 = 2;

/// What a session is created from: the host's decks and table settings.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Setup {
    /// One deck per seat, 2 to [`N`] seats, card ids of the program, top of
    /// library first.
    pub decks: Vec<Vec<u16>>,
    /// Commanders per seat (CR 903.3); all empty for a game without them.
    pub commanders: Vec<Vec<u16>>,
    /// Starting life (CR 103.4, 119.1): `0` derives it from the format row
    /// for the seat count; a nonzero value overrides it. `Default` is 0.
    pub life: u32,
    /// The format row (`gx_prog::format`).
    pub format: u8,
    /// The store generator's seed.
    pub seed: u64,
    /// What the numbers told for hidden objects ([`crate::view::Numbers`]) are drawn from beside the seed, which
    /// shuffles and bots use too. A table that draws its seed draws this as well; 0 where the seed is named.
    pub mask: u64,
    /// The automatic-payment game option (05).
    pub autopay: bool,
    /// The winner of the random result chooses the starting seat (CR
    /// 103.1); `false` keeps the random result as the starting seat.
    pub start_choice: bool,
    /// A fixed deal (17 "Fixed deal"): every transition runs with it.
    pub deal: Option<Deal>,
}

/// A seat's answer: one option id, or several for a declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The decision's tag, as sent: [`Session::tag`].
    pub tag: u32,
    /// Option ids; a declaration's are applied in option-list order.
    pub ids: Vec<u32>,
}

/// Why an answer was refused; the session is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The game is over.
    Over,
    /// No decision is posed to this seat.
    NotYours {
        /// The seat that asked.
        seat: u8,
    },
    /// The tag is not the posed decision's.
    Stale {
        /// The posed decision's tag.
        want: u32,
    },
    /// No option id.
    Empty,
    /// An id the posed decision did not list.
    NotListed {
        /// The id.
        id: u32,
    },
    /// Several ids for a decision that is not a declaration.
    NotMulti,
    /// What the choice does is more at once than the engine has room for: it is taken back, and the
    /// question stands ([`full`]). It names the table that is full.
    Full(String),
    /// The engine refused the transition (a bug, reported, state restored).
    Engine(String),
    /// The seat has left the game (a concession is made once).
    Left {
        /// The seat.
        seat: u8,
    },
    /// The game record could not be appended (18: append before publish);
    /// the answer is undone.
    Record(String),
}

impl Refusal {
    /// The reason sent to the seat.
    pub fn reason(&self) -> String {
        match self {
            Refusal::Over => "the game is over".into(),
            Refusal::NotYours { seat } => format!("no decision is posed to seat {seat}"),
            Refusal::Stale { want } => format!("stale tag: the posed decision is {want}"),
            Refusal::Empty => "no option id".into(),
            Refusal::NotListed { id } => format!("option {id} is not listed"),
            Refusal::NotMulti => "several ids are allowed only for declarations".into(),
            Refusal::Full(e) => format!(
                "there is no room in the game for all that this choice does at once: choose something else, \
                 or concede ({e})"
            ),
            Refusal::Engine(e) => format!("engine: {e}"),
            Refusal::Left { seat } => format!("seat {seat} has left the game"),
            Refusal::Record(e) => format!("record: {e}"),
        }
    }
}

/// Where the game is.
#[derive(Clone, Debug)]
pub enum State {
    /// A decision is posed.
    Posed(Posed),
    /// The game is over.
    Over,
    /// The engine stopped at a frame with no handler, or failed.
    Halt(String),
}

/// What one concession did ([`Session::depart`]).
enum Departed {
    /// The seat had already left.
    Gone,
    /// Another seat's cast or activation is open: nothing was written.
    Waits,
    /// The seat left; the leave is recorded at the current answer index.
    Left,
}

/// What `control::leave` and the step after it did for one seat.
enum LeaveStep {
    /// The seat had already left.
    Gone,
    /// The departure waits for another seat's open mark (#433).
    Blocked,
    /// The seat left and the engine stepped to this outcome.
    Stepped(Outcome),
}

/// One seated game.
pub struct Session<P: Program> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    prog: P,
    names: Vec<String>,
    setup: Setup,
    answers: Vec<u32>,
    /// Recorded leaves (18, phase 1): each at its place among the answers.
    leaves: Vec<record::Leave>,
    /// Where each answer and leave is appended before any seat is told.
    sink: Option<Box<dyn record::Sink + Send>>,
    state: State,
    log: Collect,
    chain: u64,
    defs: [Defs; N],
    /// The number each recipient is told for each object.
    nums: Numbers,
    out: [Vec<String>; N],
    /// How many messages each seat was written, and last the viewer that is no seat. One count for
    /// all would tell a seat by its gaps that another one was asked something (CR 400.2, 103.6).
    told: [u64; N + 1],
    decisions: u64,
    /// How many decisions each seat was posed: the last is the `tag` its answer names. The engine's own
    /// tag counts over all seats, so it would tell a seat that another one was asked something
    /// (CR 400.2, 103.6).
    asked: [u32; N],
    /// The amounts given of the division a seat is being asked for, when the session asks for it itself
    /// (`session::divide`).
    shares: Vec<u32>,
    /// The engine attack codes chosen so far in a buffered `DeclareAttackers` declaration
    /// (`session::attack`).
    attacks: Vec<u32>,
    /// Each seat's decisions answered (a native seat's `Ctx::ordinal`).
    ordinals: [u32; N],
    /// The decision answered just before the posed one, if any: what tells a
    /// declaration's first decision from a later one (a search seat reads it,
    /// `session::search`).
    prev: Option<Decision>,
    /// How often a bot of this game chose what it had no room for (`session::full`).
    bot_refusals: u32,
    /// The fixed deal's source, when the table has one (else the store's).
    dealt: Option<Dealt>,
    /// Seats whose concession waits for another seat's open cast or
    /// activation (CR 104.3a, #433): applied, and recorded, at the first
    /// settled answer after which no such mark is open. Not durable: a
    /// server restart before then loses the request (it is not in the
    /// record until it takes effect).
    deferred: u8,
    /// Seats that read no wire line (a bit mask): a native seat reads none,
    /// so the session writes it none ([`Session::mute`]).
    muted: u8,
    /// The viewer this session also writes for ([`view::PUBLIC`] or
    /// [`view::ALL`]; 0 = none, [`Session::watch`]).
    watch: u8,
    /// What the viewer has been sent definitions of.
    watch_defs: Defs,
    /// The lines waiting for the viewer.
    watch_out: Vec<String>,
    /// How far each seat, and last the viewer, has been told of the game's events.
    told_of: [held::Told; N + 1],
}

/// The wire name of a decision kind.
pub const fn kind_name(k: DecisionKind) -> &'static str {
    match k {
        DecisionKind::Priority => "priority",
        DecisionKind::Choose => "choose",
        DecisionKind::TriggerOrder => "trigger_order",
        DecisionKind::DeclareAttackers => "declare_attackers",
        DecisionKind::DeclareBlockers => "declare_blockers",
        DecisionKind::Mulligan => "mulligan",
    }
}

const fn multi(k: DecisionKind) -> bool {
    matches!(
        k,
        DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
    )
}

impl<P: Program> Session<P> {
    /// Starts a game of `setup` over `prog` (card names by id - 1 in
    /// `names`, sent only with a card a seat may see) and steps it to its
    /// first decision.
    pub fn new(prog: P, names: Vec<String>, setup: Setup) -> Result<Self, String> {
        // A game of fewer seats than the layout holds plays the same rules
        // (13, D30): the seats above its decks are never dealt in.
        if !(2..=N).contains(&setup.decks.len()) {
            return Err(format!(
                "2 to {N} decks needed, {} given",
                setup.decks.len()
            ));
        }
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(setup.seed));
        let nums = Numbers::new(setup.seed, setup.mask);
        let dealt = match &setup.deal {
            Some(d) => Some(Dealt::new(d, &setup.decks, &names)?),
            None => None,
        };
        let mut s = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            prog,
            names,
            setup,
            answers: Vec::new(),
            leaves: Vec::new(),
            sink: None,
            state: State::Over,
            log: Collect::default(),
            chain: gx_log::log::SEED,
            defs: Default::default(),
            nums,
            out: Default::default(),
            told: [0; N + 1],
            decisions: 0,
            asked: [0; N],
            shares: Vec::new(),
            attacks: Vec::new(),
            ordinals: [0; N],
            prev: None,
            bot_refusals: 0,
            dealt,
            deferred: 0,
            muted: 0,
            watch: 0,
            watch_defs: Defs::default(),
            watch_out: Vec::new(),
            told_of: Default::default(),
        };
        s.start().map_err(|e| format!("start: {e:?}"))?;
        let o = s.engine(None).map_err(|e| format!("first step: {e:?}"))?;
        s.settle(o);
        s.publish(None);
        Ok(s)
    }

    fn start(&mut self) -> Result<(), StepError> {
        let decks: Vec<&[u16]> = self.setup.decks.iter().map(Vec::as_slice).collect();
        let lists: Vec<&[u16]> = self.setup.commanders.iter().map(Vec::as_slice).collect();
        let setup = game::Setup {
            decks: &decks,
            life: self.setup.life,
            format: self.setup.format,
        };
        let options = Options {
            autopay: self.setup.autopay,
        };
        let cmdr = lists.iter().any(|l| !l.is_empty());
        let ask = self.setup.start_choice;
        match self.dealt.as_mut() {
            Some(src) => {
                let mut env = Env::new(src, &self.prog, &mut *self.x);
                let mut cx = gx_core::control::Ctx::<Full, Collect, St, Dealt>::new(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut env,
                );
                crate::deal::begin(&mut cx, &setup, &lists, options, cmdr, ask)
            }
            None => {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
                let mut cx = gx_core::control::Ctx::<Full, Collect, St, StoreRng>::new(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut env,
                );
                crate::deal::begin(&mut cx, &setup, &lists, options, cmdr, ask)
            }
        }
    }

    /// One engine transition: `step`, or `apply` of `(tag, index)`; with
    /// the table's fixed deal as the chance source when it has one.
    fn engine(&mut self, answer: Option<(u32, u16)>) -> Result<Outcome, StepError> {
        match self.dealt.as_mut() {
            Some(src) => {
                let mut env = Env::new(src, &self.prog, &mut *self.x);
                crate::deal::transition::<Dealt>(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut env,
                    answer,
                )
            }
            None => {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
                crate::deal::transition::<StoreRng>(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut env,
                    answer,
                )
            }
        }
    }

    /// Records outcome `o` as the session's state, listing a decision once.
    fn settle(&mut self, o: Outcome) {
        self.shares.clear();
        self.attacks.clear();
        if let Outcome::Decision(d) = &o
            && let Some(n) = self.asked.get_mut(usize::from(d.answerer))
        {
            *n += 1;
        }
        self.state = match o {
            Outcome::Decision(d) => State::Posed(posed::pose(
                &mut self.g,
                &mut self.d,
                &mut self.x,
                &self.prog,
                d,
            )),
            Outcome::Over => State::Over,
            Outcome::Halt(k) => State::Halt(format!("no handler for frame {k:?}")),
        };
    }

    /// The posed decision, if any.
    pub fn posed(&self) -> Option<&Posed> {
        match &self.state {
            State::Posed(p) => Some(p),
            _ => None,
        }
    }

    /// The tag of the posed decision, as its answerer is told it: the number of the decision among those
    /// posed to that seat.
    pub fn tag(&self) -> Option<u32> {
        let seat = self.posed()?.decision.answerer;
        self.asked.get(usize::from(seat)).copied()
    }

    /// Where the game is.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The program the game runs over.
    pub fn program(&self) -> &P {
        &self.prog
    }

    /// The card names, by id - 1 (as `Session::new` was given them).
    pub fn card_names(&self) -> &[String] {
        &self.names
    }

    /// The setup.
    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    /// Answers applied so far (option ids, in order).
    pub fn answers(&self) -> &[u32] {
        &self.answers
    }

    /// Decisions answered.
    pub fn decisions(&self) -> u64 {
        self.decisions
    }

    /// The hash of every event of the game, in order.
    pub fn chain(&self) -> u64 {
        self.chain
    }

    /// The winners' seat mask (13-seat-header), 0 while the game runs.
    pub fn winners(&self) -> u8 {
        self.g.header.seat_fields[5]
    }

    /// The seats that have left the game (13-seat-header's left mask).
    pub fn left(&self) -> u8 {
        self.g.header.seat_fields[4]
    }

    /// Each seat's life.
    pub fn life(&self) -> [i32; N] {
        core::array::from_fn(|i| self.g.seats.get(i).map_or(0, |s| s.life))
    }

    /// Turns begun (the turn plan's count).
    pub fn turns(&mut self) -> u32 {
        EmitStore::regions(&mut *self.g).turn_plan.turn_no
    }

    /// The slots seat `seat` may not know (tests: the hidden-card check).
    pub fn hidden_from(&mut self, seat: u8) -> Vec<u16> {
        view::hidden_from(&mut self.g, seat)
    }

    /// Takes the lines waiting for seat `seat`.
    pub fn take_out(&mut self, seat: u8) -> Vec<String> {
        self.out
            .get_mut(usize::from(seat))
            .map(core::mem::take)
            .unwrap_or_default()
    }

    /// How many lines wait for seat `seat`.
    pub fn waiting(&self, seat: u8) -> usize {
        self.out.get(usize::from(seat)).map_or(0, Vec::len)
    }

    /// Seat `seat` reads no wire line: the session writes it no `update`,
    /// and no `decision` while it is the answerer (`over` still reaches it,
    /// being one clone and the line a bot loop ends on).
    pub fn mute(&mut self, seat: u8) {
        self.muted |= 1u8.checked_shl(u32::from(seat)).unwrap_or(0);
    }

    /// Checks `a` from seat `seat` against the posed decision and applies
    /// it; then writes every seat's messages. A refusal changes nothing. Its ids are the option ids the
    /// seat was sent; [`Self::answer_codes`] takes the engine's.
    pub fn answer(&mut self, seat: u8, a: &Answer) -> Result<(), Refusal> {
        self.answer_chain(seat, a.tag, core::slice::from_ref(&a.ids))
            .map(|_| ())
    }

    /// [`Self::answer`] with the engine's action codes, as [`Posed`] lists them and a record keeps them: for what
    /// reads no message (a native seat, a replay).
    pub fn answer_codes(&mut self, seat: u8, a: &Answer) -> Result<(), Refusal> {
        self.chain_of(seat, a.tag, core::slice::from_ref(&a.ids), false, false)
            .map(|_| ())
    }

    /// Replays one already-engine-ordered recorded entry directly into `gx-core` without
    /// session-level buffering (`record::replay`).
    pub(crate) fn answer_recorded(&mut self, seat: u8, a: &Answer) -> Result<(), Refusal> {
        self.chain_of(seat, a.tag, core::slice::from_ref(&a.ids), false, true)
            .map(|_| ())
    }

    /// Several answers of seat `seat` as one transaction (D16): `groups[0]`
    /// answers the decision of tag `tag`; each later group answers the
    /// decision posed next, only while that decision is still seat `seat`'s,
    /// of the first one's kind, and lists the group's first id (a
    /// declaration's closing `done`, a trigger order's next row); the chain
    /// stops at the first group the engine no longer asks for. Every id is
    /// checked like a single answer; a refusal of any restores the session as
    /// it was before the first (one snapshot), and the record and the seats
    /// see the whole chain once, after its last id. Returns the groups
    /// applied.
    pub fn answer_chain(
        &mut self,
        seat: u8,
        tag: u32,
        groups: &[Vec<u32>],
    ) -> Result<usize, Refusal> {
        self.chain_of(seat, tag, groups, true, false)
    }

    /// The posed option the answer names as `id`, which is the seat's own name for it when `told`; an option it was
    /// told under another id is not listed, so no guess tells it a slot.
    fn code(&mut self, seat: u8, id: u32, told: bool) -> Option<u32> {
        match &self.state {
            State::Posed(p) if told => view::code_of(&mut self.g, &self.nums, seat, p, id),
            State::Posed(p) => p.index_of(id).map(|_| id),
            _ => None,
        }
    }

    /// Resolves wire ids of a multi-step `TriggerOrder` chain against the initial posed decision
    /// before popping rows renumbers the remaining told rows (`view::OrderRows`).
    fn order_chain(&mut self, seat: u8, groups: &[Vec<u32>]) -> Vec<Option<u32>> {
        let State::Posed(p) = &self.state else {
            return vec![None; groups.len()];
        };
        let ids: Vec<Option<u32>> = groups.iter().map(|g| g.first().copied()).collect();
        view::codes_of(&mut self.g, &self.nums, seat, p, &ids)
    }

    /// The engine action code for wire/engine `id` at group `k`, using `fixed` when pre-resolved.
    fn group_code(
        &mut self,
        seat: u8,
        fixed: Option<&[Option<u32>]>,
        k: usize,
        id: u32,
        told: bool,
    ) -> Option<u32> {
        match fixed {
            Some(m) => m.get(k).copied().flatten(),
            None => self.code(seat, id, told),
        }
    }

    /// Resolves every id in group `sent` (at index `k`) and orders a declaration's ids.
    fn resolve_group(
        &mut self,
        seat: u8,
        fixed: Option<&[Option<u32>]>,
        k: usize,
        sent: &[u32],
        told: bool,
    ) -> Result<Vec<u32>, u32> {
        let mut ids = Vec::with_capacity(sent.len());
        for &id in sent {
            let code = self.group_code(seat, fixed, k, id, told).ok_or(id)?;
            ids.push(code);
        }
        self.posed()
            .map_or_else(|| Ok(ids.clone()), |p| p.declaration_order(seat, &ids))
    }

    /// [`Self::answer_chain`]; `told`: the ids are those the seat was sent, else the engine's codes;
    /// `direct`: replay of an already-recorded engine answer (skips session-level buffering).
    fn chain_of(
        &mut self,
        seat: u8,
        tag: u32,
        groups: &[Vec<u32>],
        told: bool,
        direct: bool,
    ) -> Result<usize, Refusal> {
        if groups.is_empty() || groups.iter().any(Vec::is_empty) {
            return Err(Refusal::Empty);
        }
        let first = self.check(seat, tag)?;
        if groups.iter().any(|g| g.len() > 1) && !multi(first.kind) {
            return Err(Refusal::NotMulti);
        }
        let own = |s: &mut Self| told.then(|| s.sharing()).flatten().filter(|x| x.own);
        if let Some(s) = own(self) {
            let id = groups.first().and_then(|g| g.first()).copied();
            self.share(seat, s, id.ok_or(Refusal::Empty)?)?;
            return Ok(1);
        }
        if !direct && self.attacking() {
            return self.answer_attack_chain(seat, groups, told);
        }
        let fixed = (told && first.kind == DecisionKind::TriggerOrder && groups.len() > 1)
            .then(|| self.order_chain(seat, groups));
        let snap = self.snap();
        let mut rows = Vec::with_capacity(groups.iter().map(Vec::len).sum());
        let mut applied = 0;
        for (k, sent) in groups.iter().enumerate() {
            let head = sent
                .first()
                .and_then(|&id| self.group_code(seat, fixed.as_deref(), k, id, told));
            let asks = head.is_some_and(|id| self.asks(seat, first.kind, id));
            if k > 0 && (!asks || own(self).is_some()) {
                break;
            }
            let ids = match self.resolve_group(seat, fixed.as_deref(), k, sent, told) {
                Ok(v) => v,
                Err(id) => {
                    self.restore(snap);
                    return Err(Refusal::NotListed { id });
                }
            };
            for &id in &ids {
                if let Err(e) = self.apply_one(seat, first.kind, id) {
                    self.restore(snap);
                    return Err(e);
                }
                rows.push(record::Row::answer(id, self.log.hash));
            }
            applied += 1;
        }
        self.close(snap, rows)?;
        Ok(applied)
    }

    /// Ends a transaction of the answers `rows`: the concessions that waited for it, the record, every seat's messages.
    fn close(&mut self, snap: Snap, mut rows: Vec<record::Row>) -> Result<(), Refusal> {
        if let Err(e) = self.flush_deferred(&mut rows) {
            self.restore(snap);
            return Err(e);
        }
        self.commit(snap, &rows)
    }

    /// Whether the posed decision is seat `seat`'s, of kind `kind`, and
    /// lists option `id`.
    fn asks(&self, seat: u8, kind: DecisionKind, id: u32) -> bool {
        matches!(&self.state, State::Posed(p)
            if p.decision.answerer == seat && p.decision.kind == kind && p.index_of(id).is_some())
    }

    /// Seat `seat` concedes (CR 104.3a): a recorded leave, then the engine's
    /// leave procedure (`control::leave`, CR 800.4a), then the engine steps
    /// to its next decision. Any seat still in the game may concede at any
    /// decision; a refusal changes nothing. While another seat's cast or
    /// activation is open the concession is accepted and pending (#433):
    /// nothing is written or recorded, the seat plays on, and it leaves at
    /// the first settled answer after which no such mark is open
    /// ([`Session::flush_deferred`]); conceding again meanwhile is a no-op.
    pub fn concede(&mut self, seat: u8) -> Result<(), Refusal> {
        if !matches!(self.state, State::Posed(_)) {
            return Err(Refusal::Over);
        }
        let bit = 1u8.checked_shl(u32::from(seat)).unwrap_or(0);
        if self.deferred & bit != 0 {
            return Ok(());
        }
        let snap = self.snap();
        match self.depart(seat) {
            Ok(Departed::Gone) => Err(Refusal::Left { seat }),
            Ok(Departed::Waits) => {
                self.deferred |= bit;
                Ok(())
            }
            Ok(Departed::Left) => {
                let mut rows = vec![record::Row::leave(seat, self.log.hash)];
                if let Err(e) = self.flush_deferred(&mut rows) {
                    self.restore(snap);
                    return Err(e);
                }
                self.commit(snap, &rows)
            }
            Err(e) => {
                self.restore(snap);
                Err(e)
            }
        }
    }

    /// One concession through the engine: the seat leaves (its leave
    /// recorded at the current answer index, so a replay applies it at the
    /// decision it took effect at), waits, or had already gone. The caller
    /// restores its snapshot on an error.
    fn depart(&mut self, seat: u8) -> Result<Departed, Refusal> {
        match self.leave_engine(seat) {
            Ok(LeaveStep::Gone) => Ok(Departed::Gone),
            Ok(LeaveStep::Blocked) => Ok(Departed::Waits),
            Ok(LeaveStep::Stepped(o)) if matches!(self.asks_left(&o), Ok(false)) => {
                self.settle(o);
                self.leaves.push(record::Leave {
                    at: self.answers.len(),
                    seat,
                });
                Ok(Departed::Left)
            }
            Ok(LeaveStep::Stepped(_)) => Err(Refusal::Engine(
                "a decision is posed to a seat that has left".into(),
            )),
            Err(e) => Err(full::refused(e)),
        }
    }

    /// `control::leave` for `seat`, then one `step`: `Gone` if already
    /// gone, `Blocked` while another seat's cast or activation is open (the
    /// engine wrote nothing). Withdraws decisions posed to a left seat; a
    /// decision still posed to one is refused as `Engine` by the caller.
    fn leave_engine(&mut self, seat: u8) -> Result<LeaveStep, StepError> {
        let bit = 1u8.checked_shl(u32::from(seat)).unwrap_or(0);
        if self.live(|cx| Ok(cx.live_mask()))? & bit == 0 {
            return Ok(LeaveStep::Gone);
        }
        if !self.live(|cx| game::leave(cx, bit))? && self.live(|cx| game::blocked(cx, bit))? {
            return Ok(LeaveStep::Blocked);
        }
        if let Some(d) = self.dealt.as_mut() {
            d.leave(seat);
        }
        self.engine(None).map(LeaveStep::Stepped)
    }

    /// Whether outcome `o` asks a seat that has left the game.
    fn asks_left(&mut self, o: &Outcome) -> Result<bool, StepError> {
        let Outcome::Decision(d) = o else {
            return Ok(false);
        };
        let live = self.live(|cx| Ok(cx.live_mask()))?;
        Ok(live & 1u8.checked_shl(u32::from(d.answerer)).unwrap_or(0) == 0)
    }

    /// Runs `f` over a control context of this session's store.
    fn live<T>(
        &mut self,
        f: impl FnOnce(
            &mut gx_core::control::Ctx<'_, '_, Full, Collect, St, StoreRng>,
        ) -> Result<T, StepError>,
    ) -> Result<T, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        let mut cx = gx_core::control::Ctx::<Full, Collect, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    /// Appends `rows` (and the result, when the game just ended) to the
    /// record, then publishes; a failed append undoes the transition (18:
    /// no seat is told of a move a crash could lose).
    fn commit(&mut self, snap: Snap, rows: &[record::Row]) -> Result<(), Refusal> {
        let over = match self.state {
            State::Posed(_) => None,
            _ => Some(self.winners()),
        };
        if let Some(sink) = self.sink.as_mut()
            && let Err(e) = sink.append(rows, over)
        {
            self.restore(snap);
            return Err(Refusal::Record(e));
        }
        self.publish(Some(snap.g));
        Ok(())
    }

    /// Appends every later answer and leave to `sink` (the game record).
    pub fn set_sink(&mut self, sink: Box<dyn record::Sink + Send>) {
        self.sink = Some(sink);
    }

    /// Answers and leaves recorded so far.
    pub fn recorded(&self) -> usize {
        self.answers.len() + self.leaves.len()
    }

    /// Answers and leaves in game order (the record's entries).
    pub fn entries(&self) -> Vec<record::Entry> {
        record::merge(&self.answers, &self.leaves)
    }

    /// The posed decision, if tag `tag` from seat `seat` is addressed to it.
    fn check(&self, seat: u8, tag: u32) -> Result<Decision, Refusal> {
        let p = match &self.state {
            State::Posed(p) => p,
            _ => return Err(Refusal::Over),
        };
        let d = p.decision;
        if d.answerer != seat {
            return Err(Refusal::NotYours { seat });
        }
        let want = self.tag().unwrap_or(0);
        if tag != want {
            return Err(Refusal::Stale { want });
        }
        Ok(d)
    }

    /// Applies one id to the posed decision, which must still be seat
    /// `seat`'s and of kind `kind` (a declaration's later ids).
    fn apply_one(&mut self, seat: u8, kind: DecisionKind, id: u32) -> Result<(), Refusal> {
        let (tag, index, answered) = match &self.state {
            State::Posed(p) if p.decision.answerer == seat && p.decision.kind == kind => (
                p.decision.tag,
                p.index_of(id).ok_or(Refusal::NotListed { id })?,
                p.decision,
            ),
            State::Posed(_) => return Err(Refusal::NotYours { seat }),
            _ => return Err(Refusal::Over),
        };
        let o = self.engine(Some((tag, index))).map_err(full::refused)?;
        self.answers.push(id);
        self.decisions += 1;
        self.prev = Some(answered);
        if let Some(n) = self.ordinals.get_mut(usize::from(seat)) {
            *n += 1;
        }
        self.settle(o);
        Ok(())
    }

    /// The game as "setup plus answers and leaves", one JSON line (17,
    /// `replay`).
    pub fn export(&self) -> String {
        crate::wire::replay_line(&self.setup, &self.entries())
    }

    /// Plays an export again: the setup, then every answer and leave in
    /// order, each answer to whichever seat the decision is posed to.
    pub fn replay(prog: P, names: Vec<String>, line: &str) -> Result<Self, String> {
        let (setup, entries) = crate::wire::parse_replay(line)?;
        record::replay(prog, names, setup, &entries, |_, _| Ok(()))
    }
}
