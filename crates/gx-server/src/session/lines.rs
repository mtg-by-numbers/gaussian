//! `gx-server::session::lines`: the messages a session writes to each seat:
//! `update`, `decision`, `view`, `over`.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_state::event::{EmitStore, Event};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use super::{Defs, For, N, Out, Session, State, VERSION, kind_name, multi};
use crate::posed::Posed;
use crate::view;

impl<P: Program> Session<P> {
    /// Writes this transition's messages: each seat's visible events, then
    /// the decision to its answering seat or the result to every seat. A
    /// muted seat ([`Session::mute`]) is written nothing while the game
    /// runs; `over` reaches every seat, muted or not. A watching viewer
    /// ([`Session::watch`]) is written its own `update`, and `over` when the
    /// game ends; `Posed` writes it nothing (it answers nothing).
    pub(super) fn publish(&mut self) {
        let rows = core::mem::take(&mut self.log.rows);
        self.log.base += rows.len() as u64;
        self.chain = self.log.hash;
        let rolled = core::mem::take(&mut self.log.rolled_back);
        self.seq += 1;
        for s in 0..N as u8 {
            if self.quiet(s) {
                continue;
            }
            let mut defs = core::mem::take(&mut self.defs[usize::from(s)]);
            if let Some(line) = self.update(s, &mut defs, &rows, rolled) {
                self.push(s, line);
            }
            self.defs[usize::from(s)] = defs;
        }
        if self.watch != 0 {
            let mut defs = core::mem::take(&mut self.watch_defs);
            if let Some(line) = self.update(self.watch, &mut defs, &rows, rolled) {
                self.watch_out.push(line);
            }
            self.watch_defs = defs;
        }
        match self.state.clone() {
            State::Posed(p) => {
                if !self.quiet(p.decision.answerer) {
                    let line = self.decision_line(&p);
                    self.push(p.decision.answerer, line);
                }
            }
            State::Over | State::Halt(_) => {
                let line = self.over_line();
                for s in 0..N as u8 {
                    self.push(s, line.clone());
                }
                if self.watch != 0 {
                    self.watch_out.push(line);
                }
            }
        }
    }

    pub(super) fn push(&mut self, seat: u8, line: String) {
        if let Some(q) = self.out.get_mut(usize::from(seat)) {
            q.push(line);
        }
    }

    pub(super) fn header(&self, o: &mut Out, t: &str) {
        o.obj();
        o.str("t", t);
        o.int("v", VERSION);
        o.int("seq", self.seq as i64);
    }

    /// `seat`'s `update`: the events it may see and the definitions `defs`
    /// has not sent it yet, which it takes up; `None` when there are none.
    /// The recipient is a seat or a viewer that is no seat
    /// ([`crate::view::PUBLIC`], [`crate::view::ALL`]): one writer for both.
    pub(super) fn update(
        &mut self,
        seat: u8,
        defs: &mut Defs,
        rows: &[Event],
        rolled: bool,
    ) -> Option<String> {
        let mut o = Out::new();
        self.header(&mut o, "update");
        if rolled {
            o.bool("rollback", true);
        }
        o.arr_at("events");
        let mut sent = 0usize;
        {
            let mut f = For {
                g: &mut self.g,
                seat,
                defs: &mut *defs,
            };
            for ev in rows {
                sent += usize::from(view::write_event(&mut o, &mut f, ev));
            }
        }
        o.end_arr();
        view::write_defs(&mut o, defs, &self.prog, &self.names);
        o.end_obj();
        (sent > 0 || rolled).then(|| o.finish())
    }

    /// The `decision` message for the answering seat.
    pub(super) fn decision_line(&mut self, p: &Posed) -> String {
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
            view::write_ask(&mut o, &mut f, pulled.then_some(&ch), &self.prog, p);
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
    pub(super) fn pull_chars(&mut self) -> bool {
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.x).is_ok()
    }

    /// The `over` message: winners, life, turns, decisions, and why a halt.
    pub(super) fn over_line(&mut self) -> String {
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

    /// The `view` line for `seat` (a seat or a viewer that is no seat): its
    /// view and every definition it needs. `defs` is cleared and refilled, so
    /// the line carries every card the view names.
    pub(super) fn view_line(&mut self, seat: u8, defs: &mut Defs) -> String {
        *defs = Defs::default();
        let mut o = Out::new();
        self.header(&mut o, "view");
        let pulled = self.pull_chars();
        {
            let ch = self.d.view();
            let mut f = For {
                g: &mut self.g,
                seat,
                defs: &mut *defs,
            };
            view::write_view_with(&mut o, &mut f, pulled.then_some(&ch));
        }
        view::write_defs(&mut o, defs, &self.prog, &self.names);
        o.end_obj();
        o.finish()
    }

    /// Seat `seat`'s full resync: its view and every definition it needs,
    /// then the posed decision again when it is that seat's.
    pub fn resync(&mut self, seat: u8) -> Vec<String> {
        if self.defs.get(usize::from(seat)).is_none() {
            return Vec::new();
        }
        let mut defs = core::mem::take(&mut self.defs[usize::from(seat)]);
        let line = self.view_line(seat, &mut defs);
        self.defs[usize::from(seat)] = defs;
        let mut lines = vec![line];
        match self.state.clone() {
            State::Posed(p) if p.decision.answerer == seat => lines.push(self.decision_line(&p)),
            State::Posed(_) => {}
            _ => lines.push(self.over_line()),
        }
        lines
    }
}
