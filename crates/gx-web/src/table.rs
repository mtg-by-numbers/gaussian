//! `gx-web::table`: one four-seat session, its bot seats, and the human
//! seat's messages turned into the reference protocol.
//!
//! The adapter reads only the human seat's lines (`Session::take_out` and
//! `Session::resync` for that seat), so it can send only what that seat may
//! see (CR 400.2): there is no other source of card identities. Bot seats
//! answer from their own `decision` lines through `gx-server::bot`, as
//! `gx-server`'s bot seats do; a `native-*` seat reads none of them, and the
//! session answers it from the seat's own view (`Session::native_choose`).
//! Every answer, the human's included, goes through `Session::answer`, which
//! checks it against the listed options.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::collections::BTreeMap;

use gx_front::json::Value;
use gx_server::bot::Policy;
use gx_server::real::RealCmdr;
use gx_server::session::{N, Session, State};
use gx_server::wire;
use gx_view::ce::part::Program;

use crate::ask::{self, Bad, Pending};
use crate::board::{self, Board, Cause, Def, End, Names, Obj};
use crate::book::Book;
use crate::frames;
use crate::out::W;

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

/// A table's two seeds (W6-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seeds {
    /// The session's seed: orders every library.
    pub game: u64,
    /// The bot seats' generators' seed.
    pub bots: u64,
}

impl Seeds {
    /// The game seed the host named, else a draw from `fresh` (the
    /// system's random source); the bots' seed is always a draw of its
    /// own, so neither a constant nor the game's seed can be read back
    /// from the bots' play.
    pub fn draw(
        named: Option<u64>,
        mut fresh: impl FnMut() -> Result<u64, String>,
    ) -> Result<Self, String> {
        let game = match named {
            Some(s) => s,
            None => fresh()?,
        };
        Ok(Self {
            game,
            bots: fresh()?,
        })
    }
}

/// A Commander session over `r` (`gx_server::real::commander_setup`):
/// the four decks, one commander each, 40 life; with `deck`, the person's
/// deck request for seat 0 instead, read by `gx_server::table::read_deck`
/// against format row 0 and checked by `format::deck::check` (CR 903.5),
/// card names from the request only. `Err` is the refusal's text.
pub fn commander_session(
    r: &'static RealCmdr,
    seed: u64,
    autopay: bool,
    deck: Option<&Value>,
) -> Result<Session<Book>, String> {
    let mut setup = gx_server::real::commander_setup(r, seed);
    setup.autopay = autopay;
    setup.start_choice = true;
    if let Some(d) = deck {
        let lobby = gx_server::real::commander_lobby(r, None, false);
        let c = gx_server::table::read_deck(&lobby, setup.format, d)?;
        if let Some(x) = setup.decks.first_mut() {
            *x = c.cards;
        }
        if let Some(x) = setup.commanders.first_mut() {
            *x = c.commanders;
        }
    }
    Session::new(Book::Shared(&r.book), r.names.clone(), setup)
}

/// The maker of the lobby's tables (`serve::Creator`): links one program
/// for the four checked lists ([`crate::pool::Pool::link`]: the person's in
/// seat 0, the bots' after), seats them at 40 life with one commander each
/// (CR 903.6, 903.7), and gives the table a fresh id, seat token and seeds
/// drawn from `fresh` (W6-4). `cfg` gives the policy and payment option.
pub fn lobby_creator(
    pool: &'static crate::pool::Pool,
    cfg: Config,
    mut fresh: impl FnMut() -> Result<u64, String> + Send + 'static,
    mut hex: impl FnMut() -> Result<String, String> + Send + 'static,
) -> crate::serve::Creator<Book> {
    Box::new(move |lists| {
        let e500 = |e: String| (500, "server", e);
        let refs: Vec<&crate::pool::List> = lists.iter().collect();
        let l = pool.link(&refs).map_err(|e| (400, "unplayable", e))?;
        let seeds = Seeds::draw(None, &mut fresh).map_err(e500)?;
        let setup = gx_server::session::Setup {
            decks: l.decks,
            commanders: l.commanders,
            life: gx_core::control::commander::starting_life(0, N).unwrap_or(40),
            format: 0,
            seed: seeds.game,
            autopay: cfg.autopay,
            start_choice: true,
            ..Default::default()
        };
        let session = Session::new(Book::Own(Box::new(l.book)), l.names, setup).map_err(e500)?;
        let id = hex().map_err(e500)?;
        Table::new(
            session,
            Config {
                id: format!("t{}", id.get(..10).unwrap_or("0")),
                human: 0,
                token: hex().map_err(e500)?,
                policy: cfg.policy.clone(),
                seed: seeds.game,
                bot_seed: seeds.bots,
                autopay: cfg.autopay,
            },
        )
        .map_err(e500)
    })
}

/// The maker of `gx-web`'s Commander tables (`serve::Maker`): each new
/// table is [`commander_session`] under `cfg`'s id, seat and token, with
/// its own [`Seeds`] drawn from `fresh` (W6-4: never a constant; the game
/// seed is shown only after the game, 17 "Export").
pub fn commander_maker(
    r: &'static RealCmdr,
    cfg: Config,
    mut fresh: impl FnMut() -> Result<u64, String> + Send + 'static,
) -> crate::serve::Maker<Book> {
    Box::new(move |deck| {
        let seeds = Seeds::draw(None, &mut fresh)?;
        let s = commander_session(r, seeds.game, cfg.autopay, deck)?;
        Table::new(
            s,
            Config {
                id: cfg.id.clone(),
                human: cfg.human,
                token: cfg.token.clone(),
                policy: cfg.policy.clone(),
                seed: seeds.game,
                bot_seed: seeds.bots,
                autopay: cfg.autopay,
            },
        )
    })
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
            bot_left: BOT_BUDGET,
            taken: 0,
            answer_cap: ANSWERS,
            frames: Vec::new(),
            base: 0,
            drew_empty: 0,
            conceded: 0,
            ending: false,
        };
        while !t.drain_some(BOT_BUDGET) {}
        Ok(t)
    }

    /// Sets the most human answers this table takes (default [`ANSWERS`]).
    pub fn set_answer_cap(&mut self, n: usize) {
        self.answer_cap = n;
    }

    /// The setup.
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Whether `seat` and `token` are the human seat's.
    pub fn authorised(&self, seat: Option<i64>, token: Option<&str>) -> bool {
        seat == Some(i64::from(self.cfg.human)) && self.token_ok(token)
    }

    /// Whether `token` is the human seat's.
    pub fn token_ok(&self, token: Option<&str>) -> bool {
        token.is_some_and(|t| gx_server::host::same(t, &self.cfg.token))
    }

    /// The game is over (or halted).
    pub fn over(&self) -> bool {
        self.end.over
    }

    /// The human seat has conceded: nobody plays this table any more.
    pub fn human_left(&self) -> bool {
        self.conceded & (1 << self.cfg.human) != 0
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
    /// seat has already left.
    pub fn concede(&mut self) -> Result<(), Refused> {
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
    pub fn drain_some(&mut self, n: usize) -> bool {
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

    /// Reads the human seat's board again and writes its decision frame,
    /// once the bots have played.
    fn settled(&mut self) {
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
        // The last frame is written from the final board, so it carries
        // every seat's cause of loss.
        if core::mem::take(&mut self.ending) {
            let f = frames::match_end(self);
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
        self.ending = true;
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
