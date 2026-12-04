//! `gx-web::table`: one four-seat session, its bot seats, and the table's
//! viewpoint turned into the reference protocol.
//!
//! A table's viewpoint is `Config.human`: the human seat's lines
//! (`Session::take_out` and `Session::resync` for that seat), or, when it is
//! a viewer that is no seat (`gx_server::view::PUBLIC`, `ALL`), the
//! viewer's own lines (`Session::take_watch`, `Session::resync_watch`). The
//! adapter reads only that one viewpoint, so it can send only what the
//! viewpoint may see (CR 400.2): there is no other source of card
//! identities. Bot seats answer from their own `decision` lines through
//! `gx-server::bot`, as `gx-server`'s bot seats do; a `native-*` seat reads
//! none of them, and the session answers it from the seat's own view
//! (`Session::native_choose`). A table with no person seated ([`Table::fed`],
//! or a watching table) answers no intent: its drivers are bots or the
//! recorded entries it is fed. Every answer, the human's included, goes
//! through `Session::answer`, which checks it against the listed options.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::collections::BTreeMap;

use gx_front::json::Value;
use gx_server::bot::Policy;
use gx_server::session::{N, Session, State};
use gx_server::view;
use gx_server::wire;
use gx_view::ce::part::Program;

use crate::ask::{self, Bad, Pending};
use crate::board::{self, Board, Cause, Def, End, Names, Obj};
use crate::frames;
use crate::out::W;

mod feed;
mod make;

pub use make::*;

use feed::Feed;

/// Bot decisions answered in one drain before the table halts (a guard
/// against a policy that never ends the game).
const BOT_BUDGET: usize = 200_000;

/// Human answers a table takes before it halts: the same bound as the TCP
/// host's answers per game (`gx_server::host::Caps::DEFAULT`), so a held
/// token cannot grow a table's events and frames without end.
pub const ANSWERS: usize = 20_000;

/// How a table is set up.
pub struct Config {
    /// The table id the client routes to (`/t/<id>`).
    pub id: String,
    /// The human seat.
    pub human: u8,
    /// The human seat's token.
    pub token: String,
    /// The policy of every other seat (`fixed`, `random`, or a
    /// `native-<name>` baseline).
    pub policy: String,
    /// The session's seed, sent in `match_start` only once the game is over.
    pub seed: u64,
    /// The bot seats' own generators' seed: a draw apart from the game's,
    /// so a bot's choices tell nothing of the deal.
    pub bot_seed: u64,
    /// The automatic-payment option the session was set up with.
    pub autopay: bool,
}

impl Config {
    /// Whether this table's viewpoint is a viewer that is no seat
    /// ([`view::PUBLIC`], [`view::ALL`]) rather than a person's seat: it
    /// reads the viewer's lines and has no person to answer for it.
    pub fn watches(&self) -> bool {
        view::is_viewer(self.human)
    }
}

/// An HTTP-level refusal: status, code and message.
pub type Refused = (u16, &'static str, String);

/// The refusal of a driver's intent on a table with no person seat.
fn no_person() -> Refused {
    (403, "forbidden", "this table has no person seat".into())
}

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
    /// The record's entry count when the event of sequence number `k` was
    /// read (at `k - 1`): [`Table::entries_through`].
    entry_at: Vec<u32>,
    turn_starts: Vec<i64>,
    pending: Option<Pending>,
    end: End,
    halt: Option<String>,
    /// Bot answers left before the table halts (reset by each human answer).
    bot_left: usize,
    /// Human answers taken so far, and the most the table takes.
    taken: usize,
    answer_cap: usize,
    /// Stream frames not yet dropped, in order (`gx-web::frames`): frame
    /// number `base + k` is at `k`. The hub drops those no open stream
    /// still needs ([`Table::drop_frames_below`]).
    frames: Vec<String>,
    /// How many frames came before `frames[0]`.
    base: usize,
    /// Seats seen drawing from an empty library (CR 704.5b; a public
    /// `draw` event with no card).
    drew_empty: u8,
    /// Seats that conceded through this table (CR 104.3a).
    conceded: u8,
    /// The game ended and its `match_end` waits for the final board.
    ending: bool,
    /// The record's entries a fed table applies, `None` for a table its
    /// bots or its person drive.
    feed: Option<Feed>,
    /// The record's program source text (SVC-5 sets it); a mirror or a
    /// replay is a new session of the same setup.
    source: Option<String>,
}

impl<P: Program> Table<P> {
    /// Seats `cfg.human` against bot seats and runs the bots to the first
    /// decision of the human seat. When the viewpoint is a viewer that is no
    /// seat ([`Config::watches`]) a bot is seated on all four seats and the
    /// table stops after the deal: it has no person to wait for, and its
    /// caller plays the bots in slices ([`Table::drain_some`]).
    pub fn new(session: Session<P>, cfg: Config) -> Result<Self, String> {
        let watches = cfg.watches();
        let mut session = session;
        if watches {
            session.watch(cfg.human)?;
        }
        let mut bots = Vec::with_capacity(N);
        let mut seat_names = Vec::with_capacity(N);
        for s in 0..N as u8 {
            if s == cfg.human {
                bots.push(None);
                seat_names.push("You".to_owned());
            } else {
                let p = Policy::named(&cfg.policy, cfg.bot_seed, s)
                    .ok_or(format!("unknown bot policy {}", cfg.policy))?;
                // A native seat that does not pay for spells itself needs
                // the table's automatic payment: refused here, at table
                // build, as `Host::start` refuses such a seat's table.
                if p.needs_autopay() && !cfg.autopay {
                    return Err(format!("bot policy {} needs autopay", cfg.policy));
                }
                bots.push(Some(p));
                seat_names.push(format!("Seat {s}"));
            }
        }
        let mut t = Self::assemble(session, cfg, bots, seat_names, None);
        if watches {
            t.settled();
            return Ok(t);
        }
        while !t.drain_some(BOT_BUDGET) {}
        Ok(t)
    }

    /// A table that replays a game's record: no bots and no person driver,
    /// read from `cfg.human`'s viewpoint (a seat's own lines, read-only, no
    /// `pending`; or [`view::PUBLIC`] / [`view::ALL`]). `people` is the mask
    /// of seats a person sat at in the game it replays: an all-seeing view
    /// of a game with a person seated is not offered (CR 400.2). The feed is
    /// then played with [`Table::feed`] and [`Table::drain_some`].
    pub fn fed(session: Session<P>, cfg: Config, people: u8) -> Result<Self, String> {
        if cfg.human == view::ALL && people != 0 {
            return Err("an all-seeing view of a game with a person seated is not offered".into());
        }
        let mut session = session;
        if cfg.watches() {
            session.watch(cfg.human)?;
        }
        let bots: Vec<Option<Policy>> = (0..N).map(|_| None).collect();
        let seat_names = (0..N as u8).map(|s| format!("Seat {s}")).collect();
        let mut t = Self::assemble(session, cfg, bots, seat_names, Some(Feed::default()));
        t.settled();
        Ok(t)
    }

    fn assemble(
        session: Session<P>,
        cfg: Config,
        bots: Vec<Option<Policy>>,
        seat_names: Vec<String>,
        feed: Option<Feed>,
    ) -> Self {
        Self {
            session,
            cfg,
            bots,
            seat_names,
            defs: BTreeMap::new(),
            moves: Vec::new(),
            attackers: Vec::new(),
            board: Board::default(),
            events: Vec::new(),
            entry_at: Vec::new(),
            turn_starts: Vec::new(),
            pending: None,
            end: End::default(),
            halt: None,
            bot_left: BOT_BUDGET,
            taken: 0,
            answer_cap: ANSWERS,
            frames: Vec::new(),
            base: 0,
            drew_empty: 0,
            conceded: 0,
            ending: false,
            feed,
            source: None,
        }
    }

    /// Sets the most human answers this table takes (default [`ANSWERS`]).
    pub fn set_answer_cap(&mut self, n: usize) {
        self.answer_cap = n;
    }

    /// The setup.
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Whether this table has a person seat: its viewpoint is a seat and a
    /// person answers for it ([`Table::new`] with a seat; never
    /// [`Table::fed`], never a watching table).
    fn person(&self) -> bool {
        !self.cfg.watches() && self.feed.is_none()
    }

    /// Whether `seat` and `token` are the human seat's (false for a table
    /// with no person seat).
    pub fn authorised(&self, seat: Option<i64>, token: Option<&str>) -> bool {
        self.person() && seat == Some(i64::from(self.cfg.human)) && self.token_ok(token)
    }

    /// Whether `token` is the human seat's (false for a table with no person
    /// seat).
    pub fn token_ok(&self, token: Option<&str>) -> bool {
        self.person() && token.is_some_and(|t| gx_server::host::same(t, &self.cfg.token))
    }

    /// The game is over (or halted).
    pub fn over(&self) -> bool {
        self.end.over
    }

    /// The human seat has conceded: nobody plays this table any more.
    pub fn human_left(&self) -> bool {
        self.person() && self.conceded & (1 << self.cfg.human) != 0
    }

    /// The winners' seat mask.
    pub fn winners(&self) -> u8 {
        self.end.winners
    }

    /// Why the table halted, if it did.
    pub fn halted(&self) -> Option<&str> {
        self.halt.as_deref()
    }

    /// Where the game is: the posed decision and its answerer (tests).
    pub fn state(&self) -> &State {
        self.session.state()
    }

    /// The slots whose identity the human seat may not know (tests).
    pub fn hidden_from_human(&mut self) -> Vec<u16> {
        self.session.hidden_from(self.cfg.human)
    }

    /// The stream frames from number `from` on; `None` when `from` is
    /// below the frames kept (they were dropped: the reader starts again
    /// from the primer, as a new stream does).
    pub fn frames_from(&self, from: usize) -> Option<&[String]> {
        let k = from.checked_sub(self.base)?;
        Some(self.frames.get(k..).unwrap_or_default())
    }

    /// Frames so far, dropped ones included: the number the next frame has.
    pub fn frame_count(&self) -> usize {
        self.base + self.frames.len()
    }

    /// Frames still held in memory.
    pub fn frames_held(&self) -> usize {
        self.frames.len()
    }

    /// Drops the frames numbered below `to` (at most all of them): the
    /// oldest open stream's cursor, or the count when none is open.
    pub fn drop_frames_below(&mut self, to: usize) {
        let n = to.saturating_sub(self.base).min(self.frames.len());
        self.frames.drain(..n);
        self.base += n;
    }

    /// The last event's sequence number (0 before any).
    pub fn head(&self) -> i64 {
        self.events.len() as i64
    }

    /// Whether `seq` is the live position (the last event's number).
    pub fn at_head(&self, seq: i64) -> bool {
        seq == self.head()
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
        board::view(&self.names(), &self.board, &self.seat_names, self.end(), d)
    }

    /// The end as the view states it, with each left seat's cause of loss
    /// read from the seat's own messages, in this order: a concession
    /// through this table (CR 104.3a), life 0 or less (704.5a), 21 combat
    /// damage from one commander (704.6c), a draw from an empty library
    /// (704.5b), else `other`.
    pub fn end(&self) -> End {
        let mut e = self.end;
        let left = u8::try_from(self.board.head[2]).unwrap_or(0);
        for (s, c) in e.lost.iter_mut().enumerate() {
            let bit = 1u8 << s;
            if left & bit == 0 {
                continue;
            }
            let row = self.board.seats.get(s);
            *c = Some(if self.conceded & bit != 0 {
                Cause::Conceded
            } else if row.is_some_and(|r| r.life <= 0) {
                Cause::Life
            } else if row.is_some_and(board::SeatRow::commander_lethal) {
                Cause::CommanderDamage
            } else if self.drew_empty & bit != 0 {
                Cause::EmptyLibrary
            } else {
                Cause::Other
            });
        }
        e
    }

    /// Whether this is a Commander game (a seat row names a commander).
    pub fn commander(&self) -> bool {
        self.board.seats.iter().any(|r| !r.cmdrs.is_empty())
    }

    /// The board as last read (tests).
    pub fn board(&self) -> &Board {
        &self.board
    }

    /// The human seat concedes (CR 104.3a) through `Session::concede` (the
    /// session's leave; the engine withdraws a left seat's decisions). The
    /// bots have not played yet: [`Table::drain_some`] runs them on to the
    /// game's end, as after an intent. Refused when the game is over or the
    /// seat has already left, and for a table with no person seat.
    pub fn concede(&mut self) -> Result<(), Refused> {
        if !self.person() {
            return Err(no_person());
        }
        if self.end.over {
            return Err((409, "over", "the game is over".into()));
        }
        self.session
            .concede(self.cfg.human)
            .map_err(|r| (409, "refused", r.reason()))?;
        self.conceded |= 1 << self.cfg.human;
        self.pending = None;
        self.bot_left = BOT_BUDGET;
        Ok(())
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
        self.answer(seq, player, choices)?;
        while !self.drain_some(BOT_BUDGET) {}
        Ok(())
    }

    /// Answers the pending decision with an intent's `seq`, `player` and
    /// `choices`; the bots have not played yet ([`Table::drain_some`] runs
    /// them). The intent is one session transaction
    /// (`Session::answer_chain`): a declaration's ids then its `done` while
    /// the engine still poses it, or a trigger order's rows one per
    /// decision while the engine still asks the seat to order; any refusal
    /// leaves the session and the pending decision as they were.
    pub fn answer(&mut self, seq: i64, player: i64, choices: &[i64]) -> Result<(), Refused> {
        if !self.person() {
            return Err(no_person());
        }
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
        if self.taken >= self.answer_cap {
            self.stop("the table's answer limit was reached".into());
            return Err((409, "limit", "this table has taken its most answers".into()));
        }
        let (ids, done) = p.answer(seq, choices).map_err(|e| match e {
            Bad::Stale => (409, "stale", format!("decision {seq} is not pending")),
            Bad::Choice(m) => (400, "bad_choice", m),
        })?;
        let groups: Vec<Vec<u32>> = if p.kind == "trigger_order" {
            ids.iter().map(|&id| vec![id]).collect()
        } else {
            [ids]
                .into_iter()
                .chain(done.map(|d| vec![d]))
                .filter(|g| !g.is_empty())
                .collect()
        };
        if groups.is_empty() {
            return Err((400, "bad_choice", "no choice was given".into()));
        }
        self.session
            .answer_chain(self.cfg.human, p.tag, &groups)
            .map_err(|r| (409, "refused", r.reason()))?;
        self.pending = None;
        self.bot_left = BOT_BUDGET;
        self.taken += 1;
        Ok(())
    }

    /// Runs at most `n` bot answers toward the human seat's next decision;
    /// `true` once the human seat must answer or the game is over (the
    /// human seat's board is then read again and its decision frame
    /// written). The caller may let go of the table between calls, so no
    /// request waits on a whole bot run. The bots share one budget of
    /// [`BOT_BUDGET`] answers per human answer; past it the table halts.
    ///
    /// A watching table has no person to wait for, so it plays its bots
    /// until the game is over, and a fed table applies its record's entries
    /// (`gx-web::table::feed`): `true` when the game is over or, for a fed
    /// table, when its feed is used up.
    pub fn drain_some(&mut self, n: usize) -> bool {
        if self.feed.is_some() {
            return self.drain_feed(n);
        }
        for _ in 0..n {
            self.absorb();
            let seat = match self.session.state() {
                State::Posed(p) => p.decision.answerer,
                _ => break,
            };
            if seat == self.cfg.human {
                break;
            }
            let Some(left) = self.bot_left.checked_sub(1) else {
                self.stop("the bot budget ran out".into());
                break;
            };
            self.bot_left = left;
            if let Err(e) = self.bot(seat) {
                self.stop(e);
                break;
            }
        }
        self.absorb();
        let bots_to_play = !self.end.over
            && matches!(self.session.state(), State::Posed(p) if p.decision.answerer != self.cfg.human);
        if bots_to_play {
            return false;
        }
        self.settled();
        true
    }

    /// Reads the viewpoint's board again and writes its decision frame,
    /// once the bots have played: the seat's `resync`, or the viewer's
    /// `resync_watch` (the view, and `over` once the game has ended).
    fn settled(&mut self) {
        if self.cfg.watches() {
            for line in self.session.resync_watch() {
                self.read_line(&line);
            }
        } else if let Some(line) = self.session.resync(self.cfg.human).first() {
            self.read_line(line);
        }
        if let Some(f) = frames::decision(self) {
            self.frames.push(f);
        }
        // The last frame is written from the final board, so it carries
        // every seat's cause of loss.
        if core::mem::take(&mut self.ending) {
            let f = frames::match_end(self);
            self.frames.push(f);
        }
    }

    /// Reads one of the viewpoint's lines: its definitions, the board a
    /// `view`/`decision` line writes, or the game's end.
    fn read_line(&mut self, line: &str) {
        let Ok(v) = wire::read(line) else {
            return;
        };
        board::read_defs(&v, &mut self.defs);
        if wire::kind(&v) == "over" {
            return self.over_line(&v);
        }
        if let Some(b) = v.get("view") {
            self.board = Board::read(b);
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

    /// One bot answer for `seat`: from the seat's own view for a native
    /// policy, else from its own `decision` line.
    fn bot(&mut self, seat: u8) -> Result<(), String> {
        let policy = self
            .bots
            .get_mut(usize::from(seat))
            .and_then(Option::as_mut)
            .ok_or(format!("seat {seat} has no bot"))?;
        if let Policy::Native(b) = policy {
            // A native seat reads none of its lines: the session answers it
            // from the seat's own view, and the answer goes through the same
            // option check as a wire answer.
            self.session.take_out(seat);
            let Some(a) = self.session.native_choose(seat, b) else {
                return Ok(());
            };
            return self
                .session
                .answer(seat, &a)
                .map_err(|r| format!("seat {seat}: {}", r.reason()));
        }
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
        let a = policy.choose(&ask);
        self.session
            .answer(seat, &a)
            .map_err(|r| format!("seat {seat}: {}", r.reason()))
    }

    /// Reads the viewpoint's waiting lines.
    fn absorb(&mut self) {
        let lines = if self.cfg.watches() {
            self.session.take_watch()
        } else {
            self.session.take_out(self.cfg.human)
        };
        for line in lines {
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
            ("draw", None) => {
                let s = e.get("seat").and_then(Value::int).unwrap_or(-1);
                if let Ok(s) = u32::try_from(s) {
                    self.drew_empty |= 1u8.checked_shl(s).unwrap_or(0);
                }
            }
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

    /// Appends an `EventBody` (written for sequence number `head + 1`), with
    /// the record's entry count the event was read at.
    fn push_event(&mut self, body: String) {
        self.events.push(body);
        self.entry_at.push(self.session.recorded() as u32);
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
        // A table with no person seat poses no decision: nobody answers it,
        // and a fed table is driven by its record's entries.
        self.pending = self.person().then_some(p);
        self.push_event(body);
    }

    /// Reads an `over` line. A viewpoint reads one twice once the game has
    /// ended (its waiting lines, then its resync), so the frame that waits
    /// for the final board is armed only by the first one.
    fn over_line(&mut self, v: &Value) {
        self.ending |= !self.end.over;
        self.end = End {
            lost: self.end.lost,
            over: true,
            winners: v
                .get("winners")
                .and_then(Value::int)
                .and_then(|w| u8::try_from(w).ok())
                .unwrap_or(0),
        };
        self.halt = v.get("halt").and_then(Value::str).map(str::to_owned);
        self.pending = None;
    }

    /// Seat names: the human seat's `You`, else `Seat 0..3`.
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
