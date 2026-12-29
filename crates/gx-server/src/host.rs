//! `gx-server::host`: games by key, tables, seat tokens, game records, and
//! the handling of one client line, transport-free (the TCP loop is
//! [`crate::net`]).
//!
//! A seat proves itself with the token issued when its game or table was
//! created (17, "Seats and tokens"); every later line on that connection
//! acts for that seat only. The host never trusts a client: answers go
//! through [`Session::answer`]'s checks, decks through the format's deck
//! check, the seed and every id are the server's, and the export (which
//! holds every hidden card) is sent only once the game is over.
//!
//! Every resource is bounded ([`Caps`]): games held (tables included),
//! answers per game, and how long a table may wait for its decks. A game is
//! freed once it is over, no person holds a seat, and every seat still joined
//! has been sent what the session queued for it ([`Host::reap`]: a line
//! nobody has taken is a line a connected seat has not had yet); its record
//! stays, and why it went is kept ([`Host::closed`]) so a seat that asks
//! after it is answered with the reason.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md),
//! [18-production-service.md](../../../docs/hld/18-production-service.md);
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeMap;

use gx_policy::registry::Baseline;
use gx_view::ce::part::Program;

use crate::bot::Policy;
use crate::record::{self, FileSink, Header};
use crate::session::{N, Session, State};
use crate::table::{self, Lobby, Table};
use crate::wire;

mod closed;

pub use closed::{Closed, PANIC_TEXT};

use closed::KEPT;

/// A game's key in the host: never reused, so a connection holding the key
/// of a freed game can never act in another.
pub type Key = u64;

/// One hosted game, or a table waiting for its decks.
pub struct Game<P: Program> {
    /// The game id clients name.
    pub id: String,
    /// The session, once the table's decks are in.
    pub session: Option<Session<P>>,
    /// The table, until its game starts.
    pub table: Option<Table>,
    /// Each seat's kind: `human` or a bot policy.
    pub kinds: [String; N],
    tokens: [String; N],
    /// Seats with a live connection or a bot.
    pub joined: [bool; N],
    /// Lines for a seat outside the session's own (replies, refusals).
    replies: [Vec<String>; N],
    /// The host's `create` count when it was made (a table's age).
    born: u64,
}

impl<P: Program> Game<P> {
    /// Whether the game has ended (or halted).
    pub fn over(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| !matches!(s.state(), State::Posed(_)))
    }

    /// Lines waiting for seat `seat`, its replies first, then the
    /// session's.
    fn waiting(&self, seat: usize) -> usize {
        self.replies.get(seat).map_or(0, Vec::len)
            + self.session.as_ref().map_or(0, |s| s.waiting(seat as u8))
    }

    /// Lines queued for some seat that nobody has taken yet. The `over`
    /// lines of a finished game are among them until each seat's writer
    /// takes them, so a game is not freed while one waits: the seat would
    /// be refused instead of sent it (`net::write_loop`).
    fn undelivered(&self) -> bool {
        (0..N).any(|s| self.waiting(s) > 0)
    }
}

/// The host's bounds (18, phase 1: every resource bounded).
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    /// Games and tables held at once; a `create` past it is refused.
    pub games: usize,
    /// Answers and leaves in one game; an answer past it is refused, and
    /// the game is held as it is (its record replays to that point).
    pub answers: usize,
    /// How many later `create` requests that made a table (a refused one
    /// is not counted) a table
    /// may wait for its decks before it is freed. Counted, not timed: the
    /// server reads no wall clock.
    pub table: u64,
}

impl Caps {
    /// 64 games, 20,000 answers per game (a four-seat game posed 1,053 in
    /// the bench's real-card game), a table waits through 256 creates.
    pub const DEFAULT: Self = Self {
        games: 64,
        answers: 20_000,
        table: 256,
    };
}

/// Every hosted game.
pub struct Host<P: Program> {
    /// The games and tables by key.
    pub games: BTreeMap<Key, Game<P>>,
    next: Key,
    /// `create` requests that made a table (refused ones are not counted).
    creates: u64,
    /// What makes games from tables; `None`: games are added by the host
    /// process only.
    pub lobby: Option<Lobby<P>>,
    /// The bounds.
    pub caps: Caps,
    bots: Vec<(Key, u8, Policy)>,
    /// Why the games the host has let go left it, by key, most recent
    /// [`KEPT`] kept.
    closed: BTreeMap<Key, Closed>,
}

impl<P: Program> Default for Host<P> {
    fn default() -> Self {
        Self {
            games: BTreeMap::new(),
            next: 0,
            creates: 0,
            lobby: None,
            caps: Caps::DEFAULT,
            bots: Vec::new(),
            closed: BTreeMap::new(),
        }
    }
}

/// Equal in time independent of where the strings first differ.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl<P: Program> Host<P> {
    /// A host that makes games from tables through `lobby`.
    pub fn with_lobby(lobby: Lobby<P>, caps: Caps) -> Self {
        Self {
            lobby: Some(lobby),
            caps,
            ..Self::default()
        }
    }

    fn insert(&mut self, g: Game<P>) -> Key {
        let k = self.next;
        self.next += 1;
        self.games.insert(k, g);
        k
    }

    fn game(id: &str, kinds: [String; N], tokens: [String; N]) -> Game<P> {
        Game {
            id: id.to_string(),
            session: None,
            table: None,
            kinds,
            tokens,
            joined: [false; N],
            replies: Default::default(),
            born: 0,
        }
    }

    /// Hosts `session` as game `id` with one token per seat; its key.
    pub fn add(&mut self, id: &str, session: Session<P>, tokens: [String; N]) -> Key {
        let mut g = Self::game(id, Default::default(), tokens);
        g.session = Some(session);
        self.insert(g)
    }

    /// The key of game `id`, if held.
    pub fn key(&self, id: &str) -> Option<Key> {
        self.games.iter().find(|(_, g)| g.id == id).map(|(&k, _)| k)
    }

    /// Bot seats to start: (game, seat, policy). The transport runs each.
    pub fn take_bots(&mut self) -> Vec<(Key, u8, Policy)> {
        core::mem::take(&mut self.bots)
    }

    /// Frees what is done (18, phase 1): games over with no person seated
    /// and no line a seat has not been sent, and tables older than
    /// [`Caps::table`] creates. Each freed game keeps why it went
    /// ([`Host::closed`]). Returns how many were freed.
    pub fn reap(&mut self) -> usize {
        let (ttl, now) = (self.caps.table, self.creates);
        let gone: Vec<(Key, Closed)> = self
            .games
            .iter()
            .filter_map(|(&k, g)| {
                // A person is a `human` seat: every bot seat, a
                // `native-<name>` included, is joined by the thread that
                // plays it (`net::spawn_bot`) and is no reason to hold a
                // finished game.
                let people = g
                    .kinds
                    .iter()
                    .zip(&g.joined)
                    .any(|(k, &j)| j && k.as_str() == "human");
                let waited = now.saturating_sub(g.born);
                if g.table.is_some() && waited > ttl {
                    Some((k, Closed::Stale { waited }))
                } else if g.over() && !people && !g.undelivered() {
                    // The game is over and every seat that is still
                    // joined has been sent what the session queued for it:
                    // nothing is left to play, and nothing left to say.
                    Some((k, Closed::Over))
                } else {
                    None
                }
            })
            .collect();
        let freed = gone.len();
        for (k, why) in gone {
            self.close(k, why);
        }
        freed
    }

    /// Lets game `k` go: its place is freed and `why` is kept, so a seat
    /// that still holds the key is told the reason ([`Host::why_closed`]).
    pub fn close(&mut self, k: Key, why: Closed) {
        self.games.remove(&k);
        if self.closed.len() >= KEPT
            && let Some(&oldest) = self.closed.keys().next()
        {
            self.closed.remove(&oldest);
        }
        self.closed.insert(k, why);
    }

    /// Why the host let game `k` go; `None` while it is held.
    pub fn closed(&self, k: Key) -> Option<&Closed> {
        self.closed.get(&k)
    }

    /// The reason a seat holding `k` is told, after "game closed: ". A key
    /// the host has no record of is a failure of the server itself.
    pub fn why_closed(&self, k: Key) -> String {
        self.closed
            .get(&k)
            .map_or_else(|| "the server failed".to_string(), Closed::reason)
    }

    /// Handles a `create` line (before any `hello`): a table of four seats;
    /// returns the `created` reply. A table whose seats are all bots starts
    /// at once.
    pub fn create(&mut self, line: &str) -> Result<String, String> {
        let v = wire::read(line)?;
        if wire::kind(&v) != "create" || wire::int(&v, "v") != Some(crate::session::VERSION) {
            return Err("expected a version 2 create".into());
        }
        let c = table::read_create(&v)?;
        self.reap();
        if self.games.len() >= self.caps.games {
            return Err("server full: games".into());
        }
        let lobby = self.lobby.as_mut().ok_or("this server creates no tables")?;
        let id = format!("g{}", (lobby.token)()?.get(..16).unwrap_or("0"));
        let mut tokens: [String; N] = Default::default();
        for (t, k) in tokens.iter_mut().zip(&c.seats) {
            if k == "human" {
                *t = (lobby.token)()?;
            }
        }
        // Bot commanders only where the format row has the commander rule
        // (CR 903.3): a constructed row's session refuses a commander list.
        let cmdr = gx_prog::format::format(c.format).is_some_and(|f| f.commander.is_some());
        let mut decks: [Option<table::Checked>; N] = Default::default();
        for (s, (d, k)) in decks.iter_mut().zip(&c.seats).enumerate() {
            if k != "human" {
                let cards = lobby.bot_decks.get(s).cloned().ok_or("no bot deck")?;
                *d = Some(table::Checked {
                    cards,
                    commanders: if cmdr {
                        lobby.bot_commanders.get(s).cloned().unwrap_or_default()
                    } else {
                        Vec::new()
                    },
                });
            }
        }
        // A deal is checked against every deck known now (the bot seats);
        // a person's deck is checked when the table starts.
        let deal = c
            .deal
            .as_ref()
            .map(|r| table::resolve_deal(lobby, r))
            .transpose()?;
        if let Some(d) = &deal {
            for (s, (deck, lib)) in decks.iter().zip(&d.libraries).enumerate() {
                if let Some(deck) = deck {
                    crate::deal::check_seat(s, &deck.cards, lib, &lobby.names)?;
                }
            }
        }
        if let Some(dir) = &lobby.records {
            table::write_tokens(dir, &id, &tokens)?;
        }
        let mut g = Self::game(&id, c.seats, tokens.clone());
        g.born = self.creates;
        g.table = Some(Table {
            format: c.format,
            autopay: c.autopay,
            decks,
            start_choice: c.start_choice,
            deal,
        });
        let k = self.insert(g);
        if let Err(e) = self.start(k) {
            // A table that cannot start is not held.
            self.close(k, Closed::Unstarted(e.clone()));
            return Err(e);
        }
        // Only a create that made a table counts toward `Caps::table`.
        self.creates += 1;
        let shown: Vec<Option<String>> = tokens
            .into_iter()
            .map(|t| (!t.is_empty()).then_some(t))
            .collect();
        Ok(table::created_line(&id, &shown))
    }

    /// Starts table `k`'s game when every seat holds a deck: the seed, the
    /// session, its record (header first), each joined seat's resync and
    /// the bot seats. A table still waiting is left as it is.
    fn start(&mut self, k: Key) -> Result<(), String> {
        let (Some(lobby), Some(g)) = (self.lobby.as_mut(), self.games.get_mut(&k)) else {
            return Err("no such game".into());
        };
        let Some(t) = g.table.as_ref() else {
            return Ok(());
        };
        if t.decks.iter().any(Option::is_none) {
            return Ok(());
        }
        // A native seat that does not pay for its spells needs the table's
        // automatic payment: refused here, at table build, by the same rule
        // the command line asks.
        table::check_autopay(&g.kinds, t.autopay)?;
        let (seed, mask) = ((lobby.seed)()?, (lobby.seed)()?);
        let setup = table::setup(t, seed, mask).ok_or("table: a deck is missing")?;
        let mut s = Session::new((lobby.make)(), lobby.names.clone(), setup.clone())?;
        if let Some(dir) = &lobby.records {
            let h = Header {
                game: g.id.clone(),
                pins: lobby.pins.clone(),
                seats: g.kinds.to_vec(),
                setup,
                source: None,
            };
            s.set_sink(Box::new(FileSink::create(dir, &h, lobby.sync)?));
        }
        g.table = None;
        g.session = Some(s);
        Self::seat_bots(&mut self.bots, k, g, seed);
        Self::mute_native(g);
        // A joined seat is sent its view and decision once; the first
        // lines the session queued are dropped for every seat.
        if let Some(s) = g.session.as_mut() {
            for seat in 0..N as u8 {
                s.take_out(seat);
                if g.joined[usize::from(seat)] {
                    let lines = s.resync(seat);
                    g.replies[usize::from(seat)].extend(lines);
                }
            }
        }
        Ok(())
    }

    fn seat_bots(bots: &mut Vec<(Key, u8, Policy)>, k: Key, g: &Game<P>, seed: u64) {
        for (s, kind) in g.kinds.iter().enumerate() {
            if let Some(p) = Policy::named(kind, seed, s as u8) {
                bots.push((k, s as u8, p));
            }
        }
    }

    /// Silences every native seat of `g`: a native bot reads no wire line,
    /// so the session builds it none ([`Session::mute`]). One helper for
    /// both the table ([`Host::start`]) and a resume from the record.
    fn mute_native(g: &mut Game<P>) {
        let Some(s) = g.session.as_mut() else {
            return;
        };
        for (seat, kind) in g.kinds.iter().enumerate() {
            if kind.starts_with("native-") {
                s.mute(seat as u8);
            }
        }
    }

    /// Resumes game `id` from its record by replay (18 "Crash recovery"):
    /// its tokens from the seat file, its bots started again. A divergence
    /// or a pin mismatch holds the game: the error says why.
    pub fn resume(&mut self, id: &str) -> Result<Key, String> {
        if !record::valid_id(id) {
            return Err("no such game".into());
        }
        if self.games.len() >= self.caps.games {
            return Err("server full: games".into());
        }
        let lobby = self.lobby.as_ref().ok_or("no such game")?;
        let dir = lobby.records.as_ref().ok_or("no such game")?;
        let p = record::path(dir, id);
        if !p.exists() {
            return Err("no such game".into());
        }
        let tokens = table::read_tokens(dir, id)?;
        let (h, s) = record::resume(
            (lobby.make)(),
            lobby.names.clone(),
            &lobby.pins,
            &p,
            lobby.sync,
        )?;
        let kinds: [String; N] = h
            .seats
            .clone()
            .try_into()
            .map_err(|_| "record: four seats")?;
        let seed = h.setup.seed;
        let mut g = Self::game(id, kinds, tokens);
        g.session = Some(s);
        let k = self.insert(g);
        if let Some(g) = self.games.get_mut(&k) {
            Self::seat_bots(&mut self.bots, k, g, seed);
            Self::mute_native(g);
        }
        Ok(k)
    }

    /// Checks a `hello` line; on success the seat is joined and the game's
    /// key and seat are returned, with the `welcome` and resync lines (or
    /// the table) queued for it. A game not held but recorded is resumed.
    pub fn hello(&mut self, line: &str) -> Result<(Key, u8), String> {
        let v = wire::read(line)?;
        if wire::kind(&v) != "hello" || wire::int(&v, "v") != Some(crate::session::VERSION) {
            return Err("expected a version 2 hello".into());
        }
        let id = v
            .get("game")
            .and_then(wire::Value::str)
            .ok_or("hello: no game")?;
        let seat = wire::int(&v, "seat")
            .and_then(|s| u8::try_from(s).ok())
            .ok_or("hello: no seat")?;
        let token = v
            .get("token")
            .and_then(wire::Value::str)
            .ok_or("hello: no token")?;
        let k = match self.key(id) {
            Some(k) => k,
            None => self.resume(id)?,
        };
        let g = self.games.get_mut(&k).ok_or("no such game")?;
        let si = usize::from(seat);
        let t = g.tokens.get(si).ok_or("no such seat")?;
        if t.is_empty() || !same(t, token) {
            return Err("bad token".into());
        }
        if g.joined.get(si).copied().unwrap_or(true) {
            return Err("seat already connected".into());
        }
        g.joined[si] = true;
        g.replies[si].push(wire::welcome(id, seat, N));
        if let Some(t) = &g.table {
            let line = table::table_line(&g.id, t, &g.kinds);
            g.replies[si].push(line);
        } else if let Some(s) = g.session.as_mut() {
            let lines = s.resync(seat);
            s.take_out(seat);
            g.replies[si].extend(lines);
        }
        Ok((k, seat))
    }

    /// Marks a seat joined without a token (a bot the host runs itself).
    pub fn join_bot(&mut self, k: Key, seat: u8) {
        if let Some(g) = self.games.get_mut(&k) {
            if let Some(j) = g.joined.get_mut(usize::from(seat)) {
                *j = true;
            }
            if let Some(s) = g.session.as_mut() {
                let lines = s.resync(seat);
                s.take_out(seat);
                g.replies[usize::from(seat) % N].extend(lines);
            }
        }
    }

    /// The seat's connection closed: the seat is free, and every line
    /// waiting for it is dropped (a seat that joins again is resynced).
    pub fn leave(&mut self, k: Key, seat: u8) {
        let Some(g) = self.games.get_mut(&k) else {
            return;
        };
        let si = usize::from(seat);
        if let Some(j) = g.joined.get_mut(si) {
            *j = false;
        }
        if let Some(r) = g.replies.get_mut(si) {
            *r = Vec::new();
        }
        if let Some(s) = g.session.as_mut() {
            s.take_out(seat);
        }
        self.reap();
    }

    /// Whether game `k` is held.
    pub fn has(&self, k: Key) -> bool {
        self.games.contains_key(&k)
    }

    /// Lines waiting for seat `seat` of game `k` (the net loop's limit).
    pub fn waiting(&self, k: Key, seat: u8) -> usize {
        self.games
            .get(&k)
            .map_or(0, |g| g.waiting(usize::from(seat)))
    }

    /// Handles one line from seat `seat` of game `k`.
    pub fn handle(&mut self, k: Key, seat: u8, line: &str) {
        let answers_cap = self.caps.answers;
        let Some(g) = self.games.get_mut(&k) else {
            return;
        };
        let si = usize::from(seat) % N;
        let v = match wire::read(line) {
            Ok(v) => v,
            Err(e) => return g.replies[si].push(wire::refused(None, &e)),
        };
        let kind = wire::kind(&v);
        if g.table.is_some() {
            return self.handle_table(k, seat, kind, &v);
        }
        let bot = !matches!(g.kinds[si].as_str(), "" | "human");
        let Some(s) = g.session.as_mut() else { return };
        let reply = match kind {
            "answer" => match wire::read_answer(&v) {
                Ok(a) => answer(s, seat, &a, (answers_cap, true), bot)
                    .err()
                    .map(|r| wire::refused(Some(a.tag), &r)),
                Err(e) => Some(wire::refused(None, &e)),
            },
            "concede" if s.recorded() >= answers_cap => {
                Some(wire::refused(None, "the game reached its answer limit"))
            }
            "concede" => s
                .concede(seat)
                .err()
                .map(|r| wire::refused(None, &r.reason())),
            "resync" => {
                let lines = s.resync(seat);
                g.replies[si].extend(lines);
                None
            }
            "export" if matches!(s.state(), State::Posed(_)) => Some(wire::refused(
                None,
                "the export holds hidden cards: after the game only",
            )),
            "export" => Some(s.export()),
            other => Some(wire::refused(
                None,
                &format!("unknown message type {other:?}"),
            )),
        };
        g.replies[si].extend(reply);
        // A seat nobody holds keeps no lines: joining resyncs it.
        for q in 0..N as u8 {
            if !g.joined.get(usize::from(q)).copied().unwrap_or(false) {
                s.take_out(q);
            }
        }
    }

    /// A line to a table before its game starts: `deck` (checked against
    /// the format), `resync` (the table again).
    fn handle_table(&mut self, k: Key, seat: u8, kind: &str, v: &wire::Value) {
        let si = usize::from(seat) % N;
        let (Some(lobby), Some(g)) = (self.lobby.as_ref(), self.games.get_mut(&k)) else {
            return;
        };
        let Some(t) = g.table.as_mut() else { return };
        match kind {
            "deck" if g.kinds[si] != "human" => {
                g.replies[si].push(wire::refused(None, "a bot seat's deck is the server's"));
            }
            "deck" => match table::read_deck(lobby, t.format, v) {
                Ok(d) => {
                    t.decks[si] = Some(d);
                    let line = table::table_line(&g.id, t, &g.kinds);
                    for (q, r) in g.replies.iter_mut().enumerate() {
                        if g.joined[q] && g.kinds[q] == "human" {
                            r.push(line.clone());
                        }
                    }
                    if let Err(e) = self.start(k)
                        && let Some(g) = self.games.get_mut(&k)
                    {
                        g.replies[si].push(wire::refused(None, &format!("start: {e}")));
                    }
                }
                Err(e) => g.replies[si].push(wire::refused(None, &e)),
            },
            "resync" => {
                let line = table::table_line(&g.id, t, &g.kinds);
                g.replies[si].push(line);
            }
            other => g.replies[si].push(wire::refused(
                None,
                &format!("{other:?}: the table is waiting for decks"),
            )),
        }
    }

    /// One step of a native bot seat (`bot::Policy::Native`): the seat's
    /// waiting lines are dropped (it reads none), and when the posed
    /// decision is its own, `policy` answers it from the seat view and the
    /// answer goes through the same caps and checks as a wire answer.
    pub fn native_step(&mut self, k: Key, seat: u8, policy: &mut Baseline) -> Native {
        let cap = self.caps.answers;
        let Some(s) = self.games.get_mut(&k).and_then(|g| g.session.as_mut()) else {
            return Native::Done;
        };
        s.take_out(seat);
        if !matches!(s.state(), State::Posed(_)) {
            return Native::Done;
        }
        let Some(a) = s.native_choose(seat, policy) else {
            return Native::Wait;
        };
        match answer(s, seat, &a, (cap, false), true) {
            Ok(()) => Native::Answered,
            Err(_) => Native::Done,
        }
    }

    /// Takes every line waiting for seat `seat` of game `k`: replies first,
    /// then the session's messages, in order.
    pub fn take(&mut self, k: Key, seat: u8) -> Vec<String> {
        let Some(g) = self.games.get_mut(&k) else {
            return Vec::new();
        };
        let mut lines = core::mem::take(&mut g.replies[usize::from(seat) % N]);
        if let Some(s) = g.session.as_mut() {
            lines.extend(s.take_out(seat));
        }
        lines
    }
}

/// What a native bot seat's step did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Native {
    /// It answered its decision: the game moved.
    Answered,
    /// No decision is its own yet: wait for the other seats.
    Wait,
    /// The game is over or gone, or its answer was refused: the seat leaves.
    Done,
}

/// An answer under the host's caps: no more ids than the decision listed
/// options (18 checklist), no answer past the game's answer limit. `told`: its ids are those the seat was sent
/// (a native seat answers with the engine's codes). `bot`: the server's own, which takes another option where the
/// game has no room for its choice.
fn answer<P: Program>(
    s: &mut Session<P>,
    seat: u8,
    a: &crate::session::Answer,
    (cap, told): (usize, bool),
    bot: bool,
) -> Result<(), String> {
    let listed = s.posed().map_or(0, |p| p.codes.len());
    if a.ids.len() > listed.max(1) {
        return Err(format!("{} ids; the decision lists {listed}", a.ids.len()));
    }
    if s.recorded() + a.ids.len() > cap {
        return Err("the game reached its answer limit".into());
    }
    let done = if bot {
        s.answer_bot(seat, a, told)
    } else if told {
        s.answer(seat, a)
    } else {
        s.answer_codes(seat, a)
    };
    done.map_err(|r| r.reason())
}
