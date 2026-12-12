//! What each turn of a recorded game costs, engine and bot apart (#4348).
//!
//! [`Fixture::trace`] plays a game again with the bot asked live at every
//! decision. Its parts are functions of their own, never inlined, so that a
//! profile of one run tells them apart:
//!
//! | Function | Work |
//! |---|---|
//! | [`list`] | engine: the legal list |
//! | [`engine`] | engine: the apply and the step to the next decision |
//! | [`bot`] | the policy's choice |
//! | [`Asker::view`] | the harness: the copy of the position the bot reads |
//!
//! All but the harness have one instance per answering seat, for tables with
//! different decks. Callgrind with `--dump-before=*trace::mark*` writes one
//! file per span, in the order of the lines printed: first each turn, then, for a
//! turn worth a look, each of its decisions.

use core::hint::black_box;

use super::{Asker, Fixture, attach};
use crate::suite::Error;
use crate::transition::n4::{N, RealWorld};
use gx_core::control::{Decision, Outcome};
use gx_policy::Attach;
use gx_state::journal::NoJournal;

/// Where a span starts: at each turn, or at each decision of one turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spans {
    /// One span a turn; the mulligans are turn 0.
    Turns,
    /// One span a decision of this turn; what follows the turn is one more.
    Decisions(u32),
}

/// One span: a turn, or one decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// The turn it lies in (CR 500.1), 0 before the first.
    pub turn: u32,
    /// The active player.
    pub active: u8,
    /// Its first decision, counted from 0 over the game.
    pub first: u32,
    /// Its decisions.
    pub decisions: u32,
    /// Its decisions with one option.
    pub single: u32,
    /// The most permanents, tokens and stack objects at one of its decisions.
    pub board: [usize; 3],
}

/// A profiler's dump point, called where a span starts and after the last.
#[inline(never)]
fn mark(seed: u64, turn: u32, first: u32) {
    black_box((seed, turn, first));
}

/// Lists seat `S`'s options.
#[inline(never)]
fn list<const S: usize>(world: &mut RealWorld, codes: &mut [u32; 512], d: &Decision) -> usize {
    let n = world.posed(d, codes).3;
    // Work after the call that differs by seat: equal bodies are merged into one symbol.
    black_box((n, S)).0
}

/// Applies answer `a` of seat `S` and steps to the next decision.
#[inline(never)]
fn engine<const S: usize>(world: &mut RealWorld, d: &Decision, a: u16) -> Result<Outcome, Error> {
    let o = world.play_at::<NoJournal>(d, a);
    black_box(S);
    o
}

/// Seat `S`'s policy answers the position `ask` holds.
#[inline(never)]
fn bot<const S: usize>(ask: &mut Asker, d: &Decision, codes: &[u32], told: Attach<'_>) -> u16 {
    black_box((ask.answer(d, codes, told), S)).0
}

type List = fn(&mut RealWorld, &mut [u32; 512], &Decision) -> usize;
type Engine = fn(&mut RealWorld, &Decision, u16) -> Result<Outcome, Error>;
type Bot = fn(&mut Asker, &Decision, &[u32], Attach<'_>) -> u16;
const LIST: [List; N] = [list::<0>, list::<1>, list::<2>, list::<3>];
const ENGINE: [Engine; N] = [engine::<0>, engine::<1>, engine::<2>, engine::<3>];
const BOT: [Bot; N] = [bot::<0>, bot::<1>, bot::<2>, bot::<3>];

impl Fixture {
    /// Plays recorded game `k` again with the bot live and returns its spans.
    /// An answer that differs from the recorded one is an error.
    pub fn trace(&mut self, k: usize, spans: Spans) -> Result<Vec<Span>, Error> {
        let seed = self.games[k].seed;
        let mut ask = Asker::new(seed);
        let mut d = self.start(seed)?;
        let mut out: Vec<Span> = Vec::with_capacity(256);
        for i in 0..self.games[k].answers.len() {
            // The store says the turn before anything is counted in it.
            let g = self.world.position().0;
            let (turn, active) = (g.turn_plan.turn_no, g.header.seat_fields[2]);
            let new = match (spans, out.last()) {
                (_, None) => true,
                (Spans::Turns, Some(s)) => s.turn != turn,
                (Spans::Decisions(t), Some(s)) => turn == t || (s.turn == t && turn != t),
            };
            if new {
                mark(seed, turn, i as u32);
                out.push(Span {
                    turn,
                    active,
                    first: i as u32,
                    ..Span::default()
                });
            }
            let who = usize::from(d.answerer);
            let n = LIST[who](&mut self.world, &mut self.codes, &d);
            let board = ask.view(&self.world)?;
            let a = BOT[who](
                &mut ask,
                &d,
                &self.codes[..n],
                attach(&self.world, &self.facts),
            );
            if a != self.games[k].answers[i] {
                return Err(Error::at("cmdr_set: the bot answered otherwise", (seed, i)));
            }
            let o = ENGINE[who](&mut self.world, &d, a)?;
            if let Some(s) = out.last_mut() {
                s.decisions += 1;
                s.single += u32::from(n == 1);
                s.board = core::array::from_fn(|b| s.board[b].max(board[b]));
            }
            match o {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
        }
        mark(seed, u32::MAX, self.games[k].answers.len() as u32);
        Ok(out)
    }
}

/// `s` as one line of `seed`'s report.
pub(super) fn line(seed: u64, s: &Span) -> String {
    let [permanents, tokens, stack] = s.board;
    format!(
        "span seed={seed} turn={} active={} first={} decisions={} single={} permanents={permanents} tokens={tokens} stack={stack}\n",
        s.turn, s.active, s.first, s.decisions, s.single
    )
}
