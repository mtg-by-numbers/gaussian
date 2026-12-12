//! `gx-web::table::past`: a seat's view as of an earlier event, rebuilt from
//! the game record (#646).
//!
//! [`Table::past`] copies what a rebuild needs out of a live table (a few
//! hundred bytes of record and a program handle, no engine state), so the
//! caller can let the hub's lock go before [`Past::view`] replays the game
//! from its setup: a fed table of the same seat, with no bots and no person
//! driver, reads the seat's own lines only (CR 400.2: a card that became
//! known after the event stays hidden), and stops reading at the event. The
//! rebuild's head must be that event, else the view is not answered.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use gx_server::record::Entry;
use gx_server::session::{Session, Setup};
use gx_view::ce::part::Program;

use crate::table::{Config, Refused, Table};

/// What a rebuild of one past view needs.
pub struct Past<P> {
    prog: P,
    names: Vec<String>,
    seat_names: Vec<String>,
    setup: Setup,
    entries: Vec<Entry>,
    cfg: Config,
    seq: i64,
}

impl<P: Program + Clone> Table<P> {
    /// The inputs of the view at event `seq` from the human seat's
    /// viewpoint, `None` for a `seq` below 1 or past the head, or for a
    /// table with no person seat.
    pub fn past(&self, seq: i64) -> Option<Past<P>> {
        if self.feed.is_some() || self.cfg.watches() {
            return None;
        }
        let n = self.entries_through(seq)?;
        let mut entries = self.entries();
        entries.truncate(n);
        Some(Past {
            prog: self.session.program().clone(),
            names: self.session.card_names().to_vec(),
            seat_names: self.seat_names.clone(),
            setup: self.setup().clone(),
            entries,
            cfg: Config {
                id: self.cfg.id.clone(),
                human: self.cfg.human,
                token: String::new(),
                policy: self.cfg.policy.clone(),
                seed: self.cfg.seed,
                bot_seed: self.cfg.bot_seed,
                autopay: self.cfg.autopay,
            },
            seq,
        })
    }
}

impl<P: Program> Table<P> {
    /// A past view's last event is read: nothing after it is.
    pub(super) fn past_done(&self) -> bool {
        self.stop_at.is_some_and(|s| self.head() >= s)
    }
}

impl<P: Program> Past<P> {
    /// Replays the record and returns the seat's view as of the event, with
    /// no pending decision. Never replays under a lock the table shares.
    pub fn view(self) -> Result<String, Refused> {
        let people = 1u8 << self.cfg.human;
        let fail = |why: String| {
            (
                500,
                "diverged",
                format!("the past view of seq {} {why}", self.seq),
            )
        };
        let session = Session::new(self.prog, self.names, self.setup).map_err(&fail)?;
        let mut t = Table::fed(session, self.cfg, people).map_err(&fail)?;
        t.seat_names = self.seat_names;
        t.stop_at = Some(self.seq);
        t.feed(&self.entries);
        while !t.drain_feed(super::BOT_BUDGET) {}
        if let Some(why) = t.halted() {
            return Err(fail(format!("halted: {why}")));
        }
        if t.head() != self.seq {
            return Err(fail(format!("reached event {}", t.head())));
        }
        Ok(t.view())
    }
}
