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
use gx_core::legal;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4 as lay;
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use crate::deal::{Deal, Dealt};
use crate::json::Out;
use crate::posed::{self, Posed};
use crate::record::{self, Collect};
use crate::view::{self, Defs, For};

/// The session's store: the four-seat layout (13: four-seat pods).
pub type St = lay::Store;
/// Its `derived`.
pub type Dv = lay::Derived;
/// Its `Scratch`.
pub use gx_state::scratch::n4::Scratch;
/// Seats of the layout.
pub const N: usize = lay::N;

/// Wire protocol version (17).
pub const VERSION: i64 = 1;

/// What a session is created from: the host's decks and table settings.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Setup {
    /// One deck per seat, card ids of the program, top of library first.
    pub decks: Vec<Vec<u16>>,
    /// Commanders per seat (CR 903.3); all empty for a game without them.
    pub commanders: Vec<Vec<u16>>,
    /// Starting life (CR 103.4).
    pub life: u32,
    /// The format row (`gx_prog::format`).
    pub format: u8,
    /// The store generator's seed.
    pub seed: u64,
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
    /// The decision's tag, as sent.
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

/// What an answer restores on refusal.
struct Snap {
    g: Box<St>,
    d: Box<Dv>,
    answers: usize,
    leaves: usize,
    log: Collect,
    state: State,
    decisions: u64,
    dealt: Option<Dealt>,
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
    out: [Vec<String>; N],
    seq: u64,
    decisions: u64,
    /// The fixed deal's source, when the table has one (else the store's).
    dealt: Option<Dealt>,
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
        if setup.decks.len() != N {
            return Err(format!("{N} decks needed, {} given", setup.decks.len()));
        }
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(setup.seed));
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
            out: Default::default(),
            seq: 0,
            decisions: 0,
            dealt,
        };
        s.start().map_err(|e| format!("start: {e:?}"))?;
        let o = s.engine(None).map_err(|e| format!("first step: {e:?}"))?;
        s.settle(o);
        s.publish();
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

    /// Where the game is.
    pub fn state(&self) -> &State {
        &self.state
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

    fn snap(&self) -> Snap {
        let mut g = Box::new(St::EMPTY);
        *g = *self.g;
        let mut d = Box::new(Dv::ZERO);
        *d = *self.d;
        Snap {
            g,
            d,
            answers: self.answers.len(),
            leaves: self.leaves.len(),
            log: self.log.clone(),
            state: self.state.clone(),
            decisions: self.decisions,
            dealt: self.dealt.clone(),
        }
    }

    fn restore(&mut self, s: Snap) {
        *self.g = *s.g;
        *self.d = *s.d;
        self.answers.truncate(s.answers);
        self.leaves.truncate(s.leaves);
        self.log = s.log;
        self.state = s.state;
        self.decisions = s.decisions;
        self.dealt = s.dealt;
        // A store copied in place clears the legal list's tag (04 "Flow").
        let mut src = StoreRng;
        let env = Env::new(&mut src, &self.prog, &mut *self.x);
        legal::clear_tag(env.legal_tag);
    }

    /// Checks `a` from seat `seat` against the posed decision and applies
    /// it; then writes every seat's messages. A refusal changes nothing.
    pub fn answer(&mut self, seat: u8, a: &Answer) -> Result<(), Refusal> {
        self.answer_chain(seat, a.tag, core::slice::from_ref(&a.ids))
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
        if groups.is_empty() || groups.iter().any(Vec::is_empty) {
            return Err(Refusal::Empty);
        }
        let first = self.check(seat, tag)?;
        if groups.iter().any(|g| g.len() > 1) && !multi(first.kind) {
            return Err(Refusal::NotMulti);
        }
        let snap = self.snap();
        let mut rows = Vec::with_capacity(groups.iter().map(Vec::len).sum());
        let mut applied = 0;
        for (k, ids) in groups.iter().enumerate() {
            let ids = self
                .posed()
                .map_or_else(|| Ok(ids.clone()), |p| p.declaration_order(seat, ids));
            let ids = match ids {
                Ok(v) => v,
                Err(id) => {
                    self.restore(snap);
                    return Err(Refusal::NotListed { id });
                }
            };
            let asked = ids
                .first()
                .is_some_and(|&id| self.asks(seat, first.kind, id));
            if k > 0 && !asked {
                break;
            }
            for &id in &ids {
                if let Err(e) = self.apply_one(seat, first.kind, id) {
                    self.restore(snap);
                    return Err(e);
                }
                rows.push(record::Row::answer(id, self.log.hash));
            }
            applied += 1;
        }
        self.commit(snap, &rows)?;
        Ok(applied)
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
    /// decision; a refusal changes nothing.
    pub fn concede(&mut self, seat: u8) -> Result<(), Refusal> {
        if !matches!(self.state, State::Posed(_)) {
            return Err(Refusal::Over);
        }
        let snap = self.snap();
        match self.leave_engine(seat) {
            Ok(Some(o)) if matches!(self.asks_left(&o), Ok(false)) => self.settle(o),
            Ok(Some(_)) => {
                self.restore(snap);
                return Err(Refusal::Engine(
                    "a decision is posed to a seat that has left".into(),
                ));
            }
            Ok(None) => return Err(Refusal::Left { seat }),
            Err(e) => {
                self.restore(snap);
                return Err(Refusal::Engine(format!("{e:?}")));
            }
        }
        self.leaves.push(record::Leave {
            at: self.answers.len(),
            seat,
        });
        let rows = [record::Row::leave(seat, self.log.hash)];
        self.commit(snap, &rows)
    }

    /// `control::leave` for `seat`, then one `step`; `None` when the seat
    /// is not in the game. The engine withdraws every decision a left seat
    /// was posed (`leave::withdraw`, 13 "Leave") and asks it nothing after,
    /// so the session answers nothing for it and records only the leave. A
    /// decision still posed to a left seat is the engine's fault: refused
    /// as `Engine`, the session restored by the caller.
    fn leave_engine(&mut self, seat: u8) -> Result<Option<Outcome>, StepError> {
        let bit = 1u8.checked_shl(u32::from(seat)).unwrap_or(0);
        if self.live(|cx| Ok(cx.live_mask()))? & bit == 0 {
            return Ok(None);
        }
        self.live(|cx| game::leave(cx, bit))?;
        self.engine(None).map(Some)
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
        self.publish();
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
        if d.tag != tag {
            return Err(Refusal::Stale { want: d.tag });
        }
        Ok(d)
    }

    /// Applies one id to the posed decision, which must still be seat
    /// `seat`'s and of kind `kind` (a declaration's later ids).
    fn apply_one(&mut self, seat: u8, kind: DecisionKind, id: u32) -> Result<(), Refusal> {
        let (tag, index) = match &self.state {
            State::Posed(p) if p.decision.answerer == seat && p.decision.kind == kind => (
                p.decision.tag,
                p.index_of(id).ok_or(Refusal::NotListed { id })?,
            ),
            State::Posed(_) => return Err(Refusal::NotYours { seat }),
            _ => return Err(Refusal::Over),
        };
        let o = self
            .engine(Some((tag, index)))
            .map_err(|e| Refusal::Engine(format!("{e:?}")))?;
        self.answers.push(id);
        self.decisions += 1;
        self.settle(o);
        Ok(())
    }

    /// Writes this transition's messages: each seat's visible events, then
    /// the decision to its answering seat or the result to every seat.
    fn publish(&mut self) {
        let rows = core::mem::take(&mut self.log.rows);
        self.log.base += rows.len() as u64;
        self.chain = self.log.hash;
        let rolled = core::mem::take(&mut self.log.rolled_back);
        self.seq += 1;
        for s in 0..N as u8 {
            if let Some(line) = self.update(s, &rows, rolled) {
                self.push(s, line);
            }
        }
        match self.state.clone() {
            State::Posed(p) => {
                let line = self.decision_line(&p);
                self.push(p.decision.answerer, line);
            }
            State::Over | State::Halt(_) => {
                let line = self.over_line();
                for s in 0..N as u8 {
                    self.push(s, line.clone());
                }
            }
        }
    }

    fn push(&mut self, seat: u8, line: String) {
        if let Some(q) = self.out.get_mut(usize::from(seat)) {
            q.push(line);
        }
    }

    fn header(&self, o: &mut Out, t: &str) {
        o.obj();
        o.str("t", t);
        o.int("v", VERSION);
        o.int("seq", self.seq as i64);
    }

    /// Seat `s`'s `update`: the events it may see, `None` when there are none.
    fn update(&mut self, s: u8, rows: &[Event], rolled: bool) -> Option<String> {
        let mut o = Out::new();
        self.header(&mut o, "update");
        if rolled {
            o.bool("rollback", true);
        }
        o.arr_at("events");
        let mut defs = core::mem::take(&mut self.defs[usize::from(s)]);
        let mut sent = 0usize;
        {
            let mut f = For {
                g: &mut self.g,
                seat: s,
                defs: &mut defs,
            };
            for ev in rows {
                sent += usize::from(view::write_event(&mut o, &mut f, ev));
            }
        }
        o.end_arr();
        view::write_defs(&mut o, &mut defs, &self.prog, &self.names);
        self.defs[usize::from(s)] = defs;
        o.end_obj();
        (sent > 0 || rolled).then(|| o.finish())
    }

    /// The `decision` message for the answering seat.
    fn decision_line(&mut self, p: &Posed) -> String {
        let d = p.decision;
        let seat = d.answerer;
        let mut o = Out::new();
        self.header(&mut o, "decision");
        o.int("tag", i64::from(d.tag));
        o.int("seat", i64::from(d.seat));
        o.int("answerer", i64::from(seat));
        o.str("kind", kind_name(d.kind));
        o.bool("multi", multi(d.kind));
        let stack = {
            let r = EmitStore::regions(&mut *self.g);
            zone::segment(r.order, r.zones, r.index, zone::stack(N)).len()
        };
        o.int("stack", stack as i64);
        let mut defs = core::mem::take(&mut self.defs[usize::from(seat) % N]);
        let pulled = self.pull_chars();
        {
            let ch = self.d.view();
            let mut f = For {
                g: &mut self.g,
                seat,
                defs: &mut defs,
            };
            view::write_ask(&mut o, &mut f, &self.prog, p);
            o.arr_at("options");
            for &c in &p.codes {
                view::write_option(&mut o, &mut f, &self.prog, c, p.topic);
            }
            o.end_arr();
            view::write_view_with(&mut o, &mut f, pulled.then_some(&ch));
        }
        view::write_defs(&mut o, &mut defs, &self.prog, &self.names);
        self.defs[usize::from(seat) % N] = defs;
        o.end_obj();
        o.finish()
    }

    /// Pulls `chars` current for a view's derived numbers (a cache the
    /// engine pulls itself; no event, no store write). `false` when a layer
    /// the view does not build is live: the view then sends none.
    fn pull_chars(&mut self) -> bool {
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.x).is_ok()
    }

    /// The `over` message: winners, life, turns, decisions, and why a halt.
    fn over_line(&mut self) -> String {
        let mut o = Out::new();
        self.header(&mut o, "over");
        o.int("winners", i64::from(self.winners()));
        o.ints("life", self.life().iter().map(|&l| i64::from(l)));
        let turns = self.turns();
        o.int("turns", i64::from(turns));
        o.int("decisions", self.decisions as i64);
        if let State::Halt(why) = &self.state {
            o.str("halt", why);
        }
        o.end_obj();
        o.finish()
    }

    /// Seat `seat`'s full resync: its view and every definition it needs,
    /// then the posed decision again when it is that seat's.
    pub fn resync(&mut self, seat: u8) -> Vec<String> {
        let Some(slot) = self.defs.get_mut(usize::from(seat)) else {
            return Vec::new();
        };
        *slot = Defs::default();
        let mut o = Out::new();
        self.header(&mut o, "view");
        let mut defs = core::mem::take(&mut self.defs[usize::from(seat)]);
        let pulled = self.pull_chars();
        {
            let ch = self.d.view();
            let mut f = For {
                g: &mut self.g,
                seat,
                defs: &mut defs,
            };
            view::write_view_with(&mut o, &mut f, pulled.then_some(&ch));
        }
        view::write_defs(&mut o, &mut defs, &self.prog, &self.names);
        self.defs[usize::from(seat)] = defs;
        o.end_obj();
        let mut lines = vec![o.finish()];
        match self.state.clone() {
            State::Posed(p) if p.decision.answerer == seat => lines.push(self.decision_line(&p)),
            State::Posed(_) => {}
            _ => lines.push(self.over_line()),
        }
        lines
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
