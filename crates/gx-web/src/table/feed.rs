//! `gx-web::table::feed`: the game record a table reads and writes.
//!
//! A table keeps the record's entries in game order (`Session::entries`,
//! every answer and leave) and, beside each event it reads, the number of
//! entries applied when it read it ([`Table::entries_through`]): a past view
//! is a fresh table fed the entries up to that event. A fed table
//! ([`Table::fed`]) has no bots and no person driver: [`Table::drain_some`]
//! applies its feed ([`Table::drain_feed`]) entry by entry, each answer to
//! whichever seat the decision is posed to, as `gx_server::record::replay`
//! does. A mirror is a fed table attached to a live one.
//!
//! Design: [18-production-service.md](../../../docs/hld/18-production-service.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_server::record::Entry;
use gx_server::session::Answer;
use gx_view::ce::part::Program;

use crate::table::Table;

/// The entries a fed table applies, in order.
#[derive(Default)]
pub(super) struct Feed {
    /// The record's entries.
    entries: Vec<Entry>,
    /// The next one to apply.
    next: usize,
}

impl<P: Program> Table<P> {
    /// The setup the table plays (the session's): a mirror or a replay is a
    /// new session of the same setup.
    pub fn setup(&self) -> &gx_server::session::Setup {
        self.session.setup()
    }

    /// The record's program source text (SVC-5 sets it), `None` when the
    /// table plays a program it does not need to name.
    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    /// Sets the record's program source text.
    pub fn set_source(&mut self, s: String) {
        self.source = Some(s);
    }

    /// The record's entries applied so far (`Session::recorded`), and the
    /// entries themselves in game order.
    pub fn recorded(&self) -> usize {
        self.session.recorded()
    }

    /// The record's entries in game order, as a replay applies them.
    pub fn entries(&self) -> Vec<Entry> {
        self.session.entries()
    }

    /// The record's entry count when event `seq` was read: the entries a
    /// replay applies to reach that event. `None` past the head (or below
    /// the first event).
    pub fn entries_through(&self, seq: i64) -> Option<usize> {
        let k = usize::try_from(seq.checked_sub(1)?).ok()?;
        self.entry_at.get(k).map(|&n| n as usize)
    }

    /// Appends `more` to a fed table's feed (no-op on a table its bots or
    /// its person drive): a mirror is fed its live table's new entries.
    pub fn feed(&mut self, more: &[Entry]) {
        if let Some(f) = self.feed.as_mut() {
            f.entries.extend_from_slice(more);
        }
    }

    /// Applies up to `n` of a fed table's entries, each to whichever seat the
    /// decision is posed to (as `record::replay` does), reading the
    /// viewpoint's lines after each. `true` once the feed is used up or the
    /// game is over; an entry the session refuses halts the table as
    /// `diverged`, naming the entry and the reason.
    pub(super) fn drain_feed(&mut self, n: usize) -> bool {
        for _ in 0..n {
            if self.end.over {
                return true;
            }
            let Some((k, entry)) = self.next_entry() else {
                break;
            };
            if let Err(e) = self.apply_entry(entry) {
                self.stop(format!("diverged: entry {k}: {e}"));
                return true;
            }
            self.absorb();
        }
        self.absorb();
        let used_up = self.feed.as_ref().is_none_or(|f| f.next >= f.entries.len());
        if !self.end.over && !used_up {
            return false;
        }
        self.settled();
        true
    }

    /// The next entry to apply and its position in the feed.
    fn next_entry(&mut self) -> Option<(usize, Entry)> {
        let f = self.feed.as_mut()?;
        let k = f.next;
        let e = *f.entries.get(k)?;
        f.next += 1;
        Some((k, e))
    }

    /// Applies one record entry to the session, `Err` the refusal's reason.
    fn apply_entry(&mut self, entry: Entry) -> Result<(), String> {
        match entry {
            Entry::Answer(id) => {
                let Some(p) = self.session.posed() else {
                    return Err("no decision is posed".into());
                };
                let (tag, seat) = (self.session.tag().unwrap_or(0), p.decision.answerer);
                self.session
                    .answer_codes(seat, &Answer { tag, ids: vec![id] })
                    .map_err(|r| r.reason())
            }
            Entry::Leave(seat) => self.session.concede(seat).map_err(|r| r.reason()),
        }
    }
}
