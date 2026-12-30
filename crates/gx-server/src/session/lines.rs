//! `gx-server::session::lines`: the messages a session writes to each seat:
//! `update`, `decision`, `view`, `over`.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::sync::Arc;

use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use super::{Defs, For, N, Out, Session, St, State, VERSION, kind_name, multi};
use crate::posed::Posed;
use crate::record::Happened;
use crate::view;

impl<P: Program> Session<P> {
    /// Writes this transition's messages: each seat's visible events, then
    /// the decision to its answering seat or the result to every seat. A
    /// muted seat ([`Session::mute`]) is written nothing while the game
    /// runs; `over` reaches every seat, muted or not. A watching viewer
    /// ([`Session::watch`]) is written its own `update`, and `over` when the
    /// game ends; `Posed` writes it nothing (it answers nothing). `before` is
    /// the game before this transition, for who is told of it only later
    /// (`session::held`).
    pub(super) fn publish(&mut self, before: Option<Box<St>>) {
        self.chain = self.log.hash;
        self.undo_told();
        let holds = (0..N as u8).chain([view::PUBLIC]).any(|to| self.waits(to));
        let before: Option<Arc<St>> = before.filter(|_| holds).map(Arc::from);
        for s in 0..N as u8 {
            if self.quiet(s) {
                self.pass_by(s, before.as_ref());
                continue;
            }
            let mut defs = core::mem::take(&mut self.defs[usize::from(s)]);
            if let Some(line) = self.tell(s, &mut defs, before.as_ref()) {
                self.push(s, line);
            }
            self.defs[usize::from(s)] = defs;
        }
        if self.watch != 0 {
            let mut defs = core::mem::take(&mut self.watch_defs);
            if let Some(line) = self.tell(self.watch, &mut defs, before.as_ref()) {
                self.watch_out.push(line);
            }
            self.watch_defs = defs;
        } else {
            self.pass_by(view::PUBLIC, before.as_ref());
        }
        self.drop_told();
        match self.state.clone() {
            State::Posed(_) => self.pose_again(),
            State::Over | State::Halt(_) => {
                for s in 0..N as u8 {
                    let line = self.over_line(s);
                    self.push(s, line);
                }
                if self.watch != 0 {
                    let line = self.over_line(self.watch);
                    self.watch_out.push(line);
                }
            }
        }
    }

    /// Writes the posed decision to its seat.
    pub(super) fn pose_again(&mut self) {
        let State::Posed(p) = self.state.clone() else {
            return;
        };
        if !self.quiet(p.decision.answerer) {
            let line = self.decision_line(&p);
            self.push(p.decision.answerer, line);
        }
    }

    pub(super) fn push(&mut self, seat: u8, line: String) {
        if let Some(q) = self.out.get_mut(usize::from(seat)) {
            q.push(line);
        }
    }

    /// Begins the message `t` to `seat`, or to a viewer that is no seat: `seq` is its number among those
    /// written to this recipient ([`Self::told`] counts it once it is written).
    fn header(&self, o: &mut Out, t: &str, seat: u8) {
        o.obj();
        o.str("t", t);
        o.int("v", VERSION);
        let n = self.told.get(usize::from(seat).min(N)).copied();
        o.int("seq", n.map_or(1, |n| n + 1) as i64);
    }

    /// Counts one message as written to `seat`.
    fn told(&mut self, seat: u8) {
        if let Some(n) = self.told.get_mut(usize::from(seat).min(N)) {
            *n += 1;
        }
    }

    /// `seat`'s `update`: the events it may see and the definitions `defs`
    /// has not sent it yet, which it takes up; `None` when there are none.
    /// The recipient is a seat or a viewer that is no seat
    /// ([`crate::view::PUBLIC`], [`crate::view::ALL`]): one writer for both.
    pub(super) fn update(
        &mut self,
        seat: u8,
        defs: &mut Defs,
        rows: &[Happened],
        rolled: bool,
    ) -> Option<String> {
        let mut o = Out::new();
        self.header(&mut o, "update", seat);
        if rolled {
            o.bool("rollback", true);
        }
        o.arr_at("events");
        let mut sent = 0usize;
        let g = &mut self.g;
        self.nums.follow(seat, rows, |nums, ev| {
            let mut f = For {
                g: &mut *g,
                seat,
                defs: &mut *defs,
                nums,
            };
            sent += usize::from(view::write_event(&mut o, &mut f, ev));
        });
        self.nums.catch_up(seat, &mut self.g);
        o.end_arr();
        view::write_defs(&mut o, defs, &self.prog, &self.names);
        o.end_obj();
        let some = sent > 0 || rolled;
        if some {
            self.told(seat);
        }
        some.then(|| o.finish())
    }

    /// The `decision` message for the answering seat.
    pub(super) fn decision_line(&mut self, p: &Posed) -> String {
        let d = p.decision;
        let seat = d.answerer;
        let (p, about) = self.as_shared(p);
        let p = self.as_attacking(&p);
        let p = &p;
        let mut o = Out::new();
        self.header(&mut o, "decision", seat);
        o.int("tag", i64::from(self.tag().unwrap_or(0)));
        o.int("seat", i64::from(d.seat));
        o.int("answerer", i64::from(seat));
        o.str("kind", kind_name(d.kind));
        o.bool("multi", multi(d.kind));
        let stack = view::segment(&mut self.g, zone::stack(N)).len();
        o.int("stack", stack as i64);
        let mut defs = core::mem::take(&mut self.defs[usize::from(seat) % N]);
        let pulled = self.pull_chars();
        {
            let orders = view::OrderRows::of(&mut self.g, &self.nums, seat, &p.decision, &p.codes);
            let order = view::told_order_with(
                &mut self.g,
                &self.nums,
                seat,
                &p.decision,
                &p.codes,
                orders.as_ref(),
            );
            let ordered = order.as_deref().unwrap_or(&p.codes);
            let ch = self.d.view();
            let mut f = For {
                g: &mut self.g,
                seat,
                defs: &mut defs,
                nums: &self.nums,
            };
            view::write_ask(&mut o, &mut f, pulled.then_some(&ch), &self.prog, p);
            if let Some(a) = &about {
                view::write_share(&mut o, &mut f, a);
            }
            if !self.attacks.is_empty()
                && p.decision.kind == gx_core::control::DecisionKind::DeclareAttackers
            {
                view::write_given_attacks(&mut o, &mut f, &self.attacks);
            }
            o.arr_at("options");
            for &c in ordered {
                view::write_option_with(&mut o, &mut f, &self.prog, c, p.topic, orders.as_ref());
            }
            o.end_arr();
            view::write_view_with(&mut o, &mut f, pulled.then_some(&ch));
        }
        view::write_defs(&mut o, &mut defs, &self.prog, &self.names);
        self.defs[usize::from(seat) % N] = defs;
        self.told(seat);
        o.end_obj();
        o.finish()
    }

    /// Pulls `chars` current for a view's derived numbers (a cache the
    /// engine pulls itself; no event, no store write). `false` when a layer
    /// the view does not build is live: the view then sends none.
    pub(super) fn pull_chars(&mut self) -> bool {
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.x).is_ok()
    }

    /// The `over` message to `seat`: winners, life, turns, and why a halt.
    pub(super) fn over_line(&mut self, seat: u8) -> String {
        let mut o = Out::new();
        self.header(&mut o, "over", seat);
        o.int("winners", i64::from(self.winners()));
        o.ints("life", self.life().iter().map(|&l| i64::from(l)));
        let turns = self.turns();
        o.int("turns", i64::from(turns));
        if let State::Halt(why) = &self.state {
            o.str("halt", why);
        }
        self.told(seat);
        o.end_obj();
        o.finish()
    }

    /// The `view` line for `seat` (a seat or a viewer that is no seat): its
    /// view and every definition it needs. `defs` is cleared and refilled, so
    /// the line carries every card the view names.
    pub(super) fn view_line(&mut self, seat: u8, defs: &mut Defs) -> String {
        *defs = Defs::default();
        let mut o = Out::new();
        self.header(&mut o, "view", seat);
        let pulled = self.pull_chars();
        {
            let ch = self.d.view();
            let mut f = For {
                g: &mut self.g,
                seat,
                defs: &mut *defs,
                nums: &self.nums,
            };
            view::write_view_with(&mut o, &mut f, pulled.then_some(&ch));
        }
        view::write_defs(&mut o, defs, &self.prog, &self.names);
        self.told(seat);
        o.end_obj();
        o.finish()
    }

    /// Seat `seat`'s full resync: its view and every definition it needs,
    /// then the posed decision again when it is that seat's. While what it is told waits, the view
    /// is that of the game before that (`session::held`).
    pub fn resync(&mut self, seat: u8) -> Vec<String> {
        if self.defs.get(usize::from(seat)).is_none() {
            return Vec::new();
        }
        let mut defs = core::mem::take(&mut self.defs[usize::from(seat)]);
        let line = self.as_told(seat, |s| s.view_line(seat, &mut defs));
        self.defs[usize::from(seat)] = defs;
        let mut lines = vec![line];
        match self.state.clone() {
            State::Posed(p) if p.decision.answerer == seat => lines.push(self.decision_line(&p)),
            State::Posed(_) => {}
            _ => lines.push(self.over_line(seat)),
        }
        lines
    }
}
