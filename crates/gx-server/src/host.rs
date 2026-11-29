//! `gx-server::host`: sessions by game id, seat tokens, and the handling of
//! one client line, transport-free (the TCP loop is [`crate::net`]).
//!
//! A seat proves itself with the token issued when its game was created
//! (17, "Seats and tokens"); every later line on that connection acts for
//! that seat only. The host never trusts a client: answers go through
//! [`Session::answer`]'s checks, and the export (which holds every hidden
//! card) is sent only once the game is over.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_view::ce::part::Program;

use crate::session::{N, Session, State};
use crate::wire;

/// One hosted game.
pub struct Game<P: Program> {
    /// The game id clients name.
    pub id: String,
    /// The session.
    pub session: Session<P>,
    tokens: [String; N],
    /// Seats with a live connection or a bot.
    pub joined: [bool; N],
    /// Lines for a seat outside the session's own (replies, refusals).
    replies: [Vec<String>; N],
}

/// Every hosted game.
pub struct Host<P: Program> {
    /// The games, in creation order.
    pub games: Vec<Game<P>>,
}

impl<P: Program> Default for Host<P> {
    fn default() -> Self {
        Self { games: Vec::new() }
    }
}

/// Equal in time independent of where the strings first differ.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl<P: Program> Host<P> {
    /// Hosts `session` as game `id` with one token per seat; its index.
    pub fn add(&mut self, id: &str, session: Session<P>, tokens: [String; N]) -> usize {
        self.games.push(Game {
            id: id.to_string(),
            session,
            tokens,
            joined: [false; N],
            replies: Default::default(),
        });
        self.games.len() - 1
    }

    /// Checks a `hello` line; on success the seat is joined and the game's
    /// index and seat are returned, with the `welcome` and resync lines
    /// queued for it.
    pub fn hello(&mut self, line: &str) -> Result<(usize, u8), String> {
        let v = wire::read(line)?;
        if wire::kind(&v) != "hello" || wire::int(&v, "v") != Some(crate::session::VERSION) {
            return Err("expected a version 1 hello".into());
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
        let gi = self
            .games
            .iter()
            .position(|g| g.id == id)
            .ok_or("no such game")?;
        let g = self.games.get_mut(gi).ok_or("no such game")?;
        let si = usize::from(seat);
        let t = g.tokens.get(si).ok_or("no such seat")?;
        if !same(t, token) {
            return Err("bad token".into());
        }
        if g.joined.get(si).copied().unwrap_or(true) {
            return Err("seat already connected".into());
        }
        g.joined[si] = true;
        g.replies[si].push(wire::welcome(id, seat, N));
        let lines = g.session.resync(seat);
        g.session.take_out(seat);
        g.replies[si].extend(lines);
        Ok((gi, seat))
    }

    /// Marks a seat joined without a token (a bot the host runs itself).
    pub fn join_bot(&mut self, gi: usize, seat: u8) {
        if let Some(g) = self.games.get_mut(gi) {
            if let Some(j) = g.joined.get_mut(usize::from(seat)) {
                *j = true;
            }
            let lines = g.session.resync(seat);
            g.session.take_out(seat);
            g.replies[usize::from(seat) % N].extend(lines);
        }
    }

    /// The seat's connection closed: the seat is free, and every line
    /// waiting for it is dropped (a seat that joins again is resynced).
    pub fn leave(&mut self, gi: usize, seat: u8) {
        let Some(g) = self.games.get_mut(gi) else {
            return;
        };
        let si = usize::from(seat);
        if let Some(j) = g.joined.get_mut(si) {
            *j = false;
        }
        if let Some(r) = g.replies.get_mut(si) {
            *r = Vec::new();
        }
        g.session.take_out(seat);
    }

    /// Lines waiting for seat `seat` of game `gi` (the net loop's limit).
    pub fn waiting(&self, gi: usize, seat: u8) -> usize {
        self.games.get(gi).map_or(0, |g| {
            g.replies.get(usize::from(seat)).map_or(0, Vec::len) + g.session.waiting(seat)
        })
    }

    /// Handles one line from seat `seat` of game `gi`.
    pub fn handle(&mut self, gi: usize, seat: u8, line: &str) {
        let Some(g) = self.games.get_mut(gi) else {
            return;
        };
        let si = usize::from(seat) % N;
        let v = match wire::read(line) {
            Ok(v) => v,
            Err(e) => return g.replies[si].push(wire::refused(None, &e)),
        };
        match wire::kind(&v) {
            "answer" => match wire::read_answer(&v) {
                Ok(a) => {
                    if let Err(r) = g.session.answer(seat, &a) {
                        g.replies[si].push(wire::refused(Some(a.tag), &r.reason()));
                    }
                }
                Err(e) => g.replies[si].push(wire::refused(None, &e)),
            },
            "resync" => {
                let lines = g.session.resync(seat);
                g.replies[si].extend(lines);
            }
            "export" if matches!(g.session.state(), State::Posed(_)) => {
                g.replies[si].push(wire::refused(
                    None,
                    "the export holds hidden cards: after the game only",
                ));
            }
            "export" => g.replies[si].push(g.session.export()),
            other => g.replies[si].push(wire::refused(
                None,
                &format!("unknown message type {other:?}"),
            )),
        }
        // A seat nobody holds keeps no lines: joining resyncs it.
        for s in 0..N as u8 {
            if !g.joined.get(usize::from(s)).copied().unwrap_or(false) {
                g.session.take_out(s);
            }
        }
    }

    /// Takes every line waiting for seat `seat` of game `gi`: replies first,
    /// then the session's messages, in order.
    pub fn take(&mut self, gi: usize, seat: u8) -> Vec<String> {
        let Some(g) = self.games.get_mut(gi) else {
            return Vec::new();
        };
        let mut lines = core::mem::take(&mut g.replies[usize::from(seat) % N]);
        lines.extend(g.session.take_out(seat));
        lines
    }
}
