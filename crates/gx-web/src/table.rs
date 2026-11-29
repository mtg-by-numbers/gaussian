//! `gx-web::table`: one four-seat session, its bot seats, and the human
//! seat's messages turned into the reference protocol.
//!
//! The adapter reads only the human seat's lines (`Session::take_out` and
//! `Session::resync` for that seat), so it can send only what that seat may
//! see (CR 400.2): there is no other source of card identities. Bot seats
//! answer from their own `decision` lines through `gx-server::bot`, as
//! `gx-server`'s bot seats do. Every answer, the human's included, goes
//! through `Session::answer`, which checks it against the listed options.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::collections::BTreeMap;

use gx_front::json::Value;
use gx_server::bot::Policy;
use gx_server::session::{Answer, N, Session, State};
use gx_server::wire;
use gx_view::ce::part::Program;

use crate::ask::{self, Bad, Pending};
use crate::board::{self, Board, Def, End, Names, Obj};
use crate::frames;
use crate::out::W;

/// Bot decisions answered in one drain before the table halts (a guard
/// against a policy that never ends the game).
const BOT_BUDGET: usize = 200_000;

/// How a table is set up.
pub struct Config {
    /// The table id the client routes to (`/t/<id>`).
    pub id: String,
    /// The human seat.
    pub human: u8,
    /// The human seat's token.
    pub token: String,
    /// The policy of every other seat (`fixed` or `random`).
    pub policy: String,
    /// The session's seed (for bots' own generators and `match_start`).
    pub seed: u64,
    /// The automatic-payment option the session was set up with.
    pub autopay: bool,
}

/// An HTTP-level refusal: status, code and message.
pub type Refused = (u16, &'static str, String);

/// The table.
pub struct Table<P: Program> {
    session: Session<P>,
    cfg: Config,
    bots: Vec<Option<Policy>>,
    seat_names: Vec<String>,
    defs: BTreeMap<u16, Def>,
    moves: Vec<u32>,
    attackers: Vec<u16>,
    board: Board,
    /// `EventBody` texts; the event of sequence number `k` is at `k - 1`.
    events: Vec<String>,
    turn_starts: Vec<i64>,
    pending: Option<Pending>,
    end: End,
    halt: Option<String>,
    /// Stream frames, in order (`gx-web::frames`).
    frames: Vec<String>,
}

impl<P: Program> Table<P> {
    /// Seats `cfg.human` against bot seats and runs the bots to the first
    /// decision of the human seat.
    pub fn new(session: Session<P>, cfg: Config) -> Result<Self, String> {
        let mut bots = Vec::with_capacity(N);
        let mut seat_names = Vec::with_capacity(N);
        for s in 0..N as u8 {
            if s == cfg.human {
                bots.push(None);
                seat_names.push("You".to_owned());
            } else {
                let p = Policy::named(&cfg.policy, cfg.seed, s)
                    .ok_or(format!("unknown bot policy {}", cfg.policy))?;
                bots.push(Some(p));
                seat_names.push(format!("Seat {s}"));
            }
        }
        let mut t = Self {
            session,
            cfg,
            bots,
            seat_names,
            defs: BTreeMap::new(),
            moves: Vec::new(),
            attackers: Vec::new(),
            board: Board::default(),
            events: Vec::new(),
            turn_starts: Vec::new(),
            pending: None,
            end: End::default(),
            halt: None,
            frames: Vec::new(),
        };
        t.drain();
        Ok(t)
    }

    /// The setup.
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Whether `seat` and `token` are the human seat's.
    pub fn authorised(&self, seat: Option<i64>, token: Option<&str>) -> bool {
        seat == Some(i64::from(self.cfg.human)) && token == Some(self.cfg.token.as_str())
    }

    /// Whether `token` is the human seat's.
    pub fn token_ok(&self, token: Option<&str>) -> bool {
        token == Some(self.cfg.token.as_str())
    }

    /// The game is over (or halted).
    pub fn over(&self) -> bool {
        self.end.over
    }

    /// The winners' seat mask.
    pub fn winners(&self) -> u8 {
        self.end.winners
    }

    /// Why the table halted, if it did.
    pub fn halted(&self) -> Option<&str> {
        self.halt.as_deref()
    }

    /// The slots whose identity the human seat may not know (tests).
    pub fn hidden_from_human(&mut self) -> Vec<u16> {
        self.session.hidden_from(self.cfg.human)
    }

    /// The stream frames from index `from` on.
    pub fn frames_from(&self, from: usize) -> &[String] {
        self.frames.get(from..).unwrap_or_default()
    }

    /// Frames so far.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The last event's sequence number (0 before any).
    pub fn head(&self) -> i64 {
        self.events.len() as i64
    }

    fn names(&self) -> Names<'_> {
        Names {
            defs: &self.defs,
            moves: &self.moves,
        }
    }

    /// The reference `View` for the human seat.
    pub fn view(&self) -> String {
        let d = self.pending.as_ref().map(|p| p.json.as_str());
        board::view(&self.names(), &self.board, &self.seat_names, self.end, d)
    }

    /// The pending `Decision` text, if one is posed to the human seat.
    pub fn pending(&self) -> Option<&str> {
        self.pending.as_ref().map(|p| p.json.as_str())
    }

    /// `EventBody` texts with a sequence number at or above `since`, as a
    /// JSON array.
    pub fn events_since(&self, since: i64) -> String {
        let from = usize::try_from(since.max(1) - 1).unwrap_or(0);
        let mut w = W::new();
        w.arr();
        for e in self.events.get(from..).unwrap_or_default() {
            w.item_raw(e);
        }
        w.end_arr();
        w.finish()
    }

    /// Answers the pending decision with an intent's `seq`, `player` and
    /// `choices`, then runs the bots to the human seat's next decision.
    pub fn intent(&mut self, seq: i64, player: i64, choices: &[i64]) -> Result<(), Refused> {
        let Some(p) = self.pending.as_ref() else {
            return Err((
                409,
                "conflict",
                "no decision is pending for this seat".into(),
            ));
        };
        if player != i64::from(self.cfg.human) {
            return Err((403, "forbidden", "the intent names another seat".into()));
        }
        let (ids, done) = p.answer(seq, choices).map_err(|e| match e {
            Bad::Stale => (409, "stale", format!("decision {seq} is not pending")),
            Bad::Choice(m) => (400, "bad_choice", m),
        })?;
        let order = p.kind == "trigger_order";
        if order {
            self.order(p.tag, &ids)?;
        } else if !ids.is_empty() {
            let a = Answer { tag: p.tag, ids };
            self.session
                .answer(self.cfg.human, &a)
                .map_err(|r| (409, "refused", r.reason()))?;
        }
        if let Some(tag) = done.and_then(|d| self.still_declaring(d)) {
            let a = Answer {
                tag,
                ids: done.into_iter().collect(),
            };
            if let Err(r) = self.session.answer(self.cfg.human, &a) {
                self.stop(format!("closing a declaration: {}", r.reason()));
            }
        }
        self.pending = None;
        self.drain();
        Ok(())
    }

    /// A trigger order (CR 603.3b) as the session takes it: one `ORDER`
    /// id per decision, the first under `tag`, each later one only while
    /// the session still poses the seat's `trigger_order` listing it (the
    /// engine puts a seat's last row by itself). Every id is checked by
    /// `Session::answer`; a refusal of the first changes nothing, a refusal
    /// of a later one halts the table (the permutation was checked whole
    /// against the listed rows, which stay put while the seat orders).
    fn order(&mut self, tag: u32, ids: &[u32]) -> Result<(), Refused> {
        let mut tag = Some(tag);
        for (k, &id) in ids.iter().enumerate() {
            let Some(t) = tag.take() else { break };
            let a = Answer {
                tag: t,
                ids: vec![id],
            };
            match self.session.answer(self.cfg.human, &a) {
                Ok(()) => {}
                Err(r) if k == 0 => return Err((409, "refused", r.reason())),
                Err(r) => {
                    self.stop(format!("ordering triggers: {}", r.reason()));
                    return Ok(());
                }
            }
            tag = ids.get(k + 1).and_then(|&next| self.still_ordering(next));
        }
        Ok(())
    }

    /// The tag of the human seat's `trigger_order`, when the session still
    /// poses one that lists `id`.
    fn still_ordering(&self, id: u32) -> Option<u32> {
        let p = self.session.posed()?;
        let k = gx_server::session::kind_name(p.decision.kind);
        (p.decision.answerer == self.cfg.human && k == "trigger_order" && p.index_of(id).is_some())
            .then_some(p.decision.tag)
    }

    /// The tag of the human seat's declaration, when the session still
    /// poses one that lists `done`.
    fn still_declaring(&self, done: u32) -> Option<u32> {
        let p = self.session.posed()?;
        let k = gx_server::session::kind_name(p.decision.kind);
        let declaring = matches!(k, "declare_attackers" | "declare_blockers");
        (p.decision.answerer == self.cfg.human && declaring && p.index_of(done).is_some())
            .then_some(p.decision.tag)
    }

    /// Runs bot seats until the human seat must answer or the game ends,
    /// turning the human seat's lines into events and frames; then reads
    /// the human seat's board again.
    fn drain(&mut self) {
        for _ in 0..BOT_BUDGET {
            self.absorb();
            let seat = match self.session.state() {
                State::Posed(p) => p.decision.answerer,
                _ => break,
            };
            if seat == self.cfg.human {
                break;
            }
            if let Err(e) = self.bot(seat) {
                self.stop(e);
                break;
            }
        }
        if matches!(self.session.state(), State::Posed(p) if p.decision.answerer != self.cfg.human)
        {
            self.stop("the bot budget ran out".into());
        }
        let lines = self.session.resync(self.cfg.human);
        if let Some(v) = lines.first().and_then(|l| wire::read(l).ok()) {
            board::read_defs(&v, &mut self.defs);
            if let Some(b) = v.get("view") {
                self.board = Board::read(b);
            }
        }
        if let Some(f) = frames::decision(self) {
            self.frames.push(f);
        }
    }

    fn stop(&mut self, why: String) {
        if self.end.over {
            return;
        }
        self.halt = Some(why);
        self.end.over = true;
        self.pending = None;
        let f = frames::match_end(self);
        self.frames.push(f);
    }

    /// One bot answer for `seat`, from its own `decision` line.
    fn bot(&mut self, seat: u8) -> Result<(), String> {
        let mut lines = self.session.take_out(seat);
        if !lines.iter().any(|l| l.contains("\"t\":\"decision\"")) {
            lines = self.session.resync(seat);
        }
        let line = lines
            .iter()
            .rev()
            .find(|l| l.contains("\"t\":\"decision\""))
            .ok_or(format!("seat {seat}: no decision line"))?;
        let v = wire::read(line)?;
        let ask = wire::read_ask(&v)?;
        let policy = self
            .bots
            .get_mut(usize::from(seat))
            .and_then(Option::as_mut)
            .ok_or(format!("seat {seat} has no bot"))?;
        let a = policy.choose(&ask);
        self.session
            .answer(seat, &a)
            .map_err(|r| format!("seat {seat}: {}", r.reason()))
    }

    /// Reads the human seat's waiting lines.
    fn absorb(&mut self) {
        for line in self.session.take_out(self.cfg.human) {
            let Ok(v) = wire::read(&line) else {
                continue;
            };
            board::read_defs(&v, &mut self.defs);
            match wire::kind(&v) {
                "update" => self.update(&v),
                "decision" => self.decision(&v),
                "over" => self.over_line(&v),
                _ => {}
            }
        }
    }

    fn update(&mut self, v: &Value) {
        for e in v.get("events").and_then(Value::arr).unwrap_or_default() {
            self.event(e);
        }
    }

    /// One session event as a reference `EventBody` and its `event` frame.
    fn event(&mut self, e: &Value) {
        let k = e.get("k").and_then(Value::str).unwrap_or("");
        let obj = e.get("obj").and_then(Obj::read);
        if let Some(o) = &obj {
            let i = usize::from(o.slot);
            if self.moves.len() <= i {
                self.moves.resize(i + 1, 0);
            }
            if let Some(m) = self.moves.get_mut(i).filter(|_| k == "move") {
                *m += 1;
            }
        }
        match (k, &obj) {
            ("turn", _) => {
                self.attackers.clear();
                self.turn_starts.push(self.head() + 1);
            }
            ("attack", Some(o)) => self.attackers.push(o.slot),
            _ => {}
        }
        let Some(body) = frames::event_body(self, e, obj.as_ref()) else {
            return;
        };
        self.push_event(body);
    }

    /// Appends an `EventBody` (written for sequence number `head + 1`).
    fn push_event(&mut self, body: String) {
        self.events.push(body);
        let f = frames::event(self);
        self.frames.push(f);
    }

    fn decision(&mut self, v: &Value) {
        if let Some(b) = v.get("view") {
            self.board = Board::read(b);
        }
        let seq = self.head() + 1;
        let turn = self.board.head[3];
        let p = {
            let pool = self
                .board
                .seats
                .get(usize::from(self.cfg.human))
                .map_or(&[][..], |r| r.pool.as_slice());
            let cx = ask::Cx {
                names: self.names(),
                seats: &self.seat_names,
                attackers: &self.attackers,
                pool,
            };
            ask::pending(v, &cx, seq, turn)
        };
        let body = frames::ask_body(seq, &p);
        self.pending = Some(p);
        self.push_event(body);
    }

    fn over_line(&mut self, v: &Value) {
        self.end = End {
            over: true,
            winners: v
                .get("winners")
                .and_then(Value::int)
                .and_then(|w| u8::try_from(w).ok())
                .unwrap_or(0),
        };
        self.halt = v.get("halt").and_then(Value::str).map(str::to_owned);
        self.pending = None;
        let f = frames::match_end(self);
        self.frames.push(f);
    }

    /// Seat names, the human seat's `You`.
    pub fn seat_names(&self) -> &[String] {
        &self.seat_names
    }

    /// Turn starts (sequence numbers of `turn` events).
    pub fn turn_starts(&self) -> &[i64] {
        &self.turn_starts
    }

    /// Turns begun.
    pub fn turn(&self) -> i64 {
        self.board.head[3]
    }

    /// The human seat's board names and ids (for event lines).
    pub fn lookup(&self) -> Names<'_> {
        self.names()
    }
}
