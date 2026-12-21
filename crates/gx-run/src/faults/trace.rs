//! `gx-run::faults::trace`: a random game's event trace.
//!
//! Design: `docs/hld/26-policies.md` (the harness); the lines are
//! `gx_log::trace`'s. [`Tap`] is the `Full` log that feeds a recorder and hands
//! every call on to the log it wraps. [`Logged`] is the game's log: it writes a
//! `call` and a `ret` line around each engine call (`start`, `apply`, `leave`,
//! and the `step` after a departure) and a `dec` line at each posed decision.
//! With no trace asked for it holds nothing and the game runs under no
//! journal, as before.

use gx_log::log::FullRing;
use gx_log::trace::{self, Head, Posed, Recorder};
use gx_state::event::Event;
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal, StagedLog};
use std::path::Path;

use super::{Opts, mix};
use crate::pair::game::{Live, Source, Tables};

/// The `Full` log that records: every call goes to the log it wraps, then to the event
/// trace. The wrapped log's `ring_tail` must count its rows (`FullRing`'s does).
pub struct Tap<L> {
    /// The log the game runs under.
    pub inner: L,
    /// The event trace.
    pub rec: Recorder,
}

impl<L: FullLog> FullLog for Tap<L> {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, ev: &Event) {
        self.inner.append(ev);
        self.rec.row(ev);
    }
    fn mark(&self) -> FullMark {
        self.inner.mark()
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.inner.check(mark)
    }
    /// The rollback line is written once the wrapped log went back: one it refuses
    /// cut no row.
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        let before = self.inner.mark().ring_tail;
        self.inner.restore(mark)?;
        self.rec.rollback(before.saturating_sub(mark.ring_tail));
        Ok(())
    }
}

impl<L: FullLog> StagedLog for Tap<L> {
    fn stage(&mut self, ev: &Event, words: &[u16]) {
        if let Some(s) = self.inner.staged() {
            s.stage(ev, words);
        }
        self.rec.staged(words);
    }
}

/// A table of deck lists as the event trace names it, in the folder and in the header's
/// `id`: numbered lists by their numbers. Any other file stem may be a product's name
/// and is not written: the table is then `lists-` and eight hex digits folded from its
/// stems in seat order, so two tables of one run never share a folder or an `id`.
fn table(stems: &[String]) -> String {
    let digits = |s: &String| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if stems.iter().all(digits) {
        return stems.join("+");
    }
    let fold = |h, s: &String| mix(s.bytes().fold(h, |h, b| mix(h ^ u64::from(b))) ^ 0xFF);
    format!("lists-{:08x}", stems.iter().fold(0, fold) as u32)
}

/// The game's log: its event trace when one is asked for, else none.
pub(super) struct Logged(Option<Tap<FullRing>>);

impl Logged {
    /// Opens the game's event trace when `o` or `GX_TRACE_DIR` names a directory.
    pub(super) fn open(t: &Tables, seed: u64, cap: u64, o: &Opts<'_>) -> Logged {
        let Some(dir) = o.trace.map(Path::to_owned).or_else(trace::dir) else {
            return Logged(None);
        };
        let decks = match &t.source {
            Source::Fixed => "fixed".to_owned(),
            Source::Lists(stems) => table(stems),
        };
        let conceding = match o.concede {
            0 => String::new(),
            n => format!("-c{n}"),
        };
        let file = format!("s{seed:06}-{}{conceding}.ndjson", o.policy);
        let path = dir.join(&decks).join(file);
        let stood: usize = t.standins.per_deck.iter().sum();
        let id = format!(
            "decks={decks} seed={seed} policy={} cap={cap} concede={} standins={stood}",
            o.policy, o.concede
        );
        let head = Head {
            harness: "soak",
            id: &id,
            seats: t.seats as u8,
            point: "",
        };
        let inner = FullRing::new();
        match Recorder::create(&path, &head) {
            Ok(rec) => Logged(Some(Tap { inner, rec })),
            Err(e) => {
                eprintln!("event trace: {}: {e}", path.display());
                Logged(None)
            }
        }
    }

    /// A harness line: a `call`, or a `ret` that poses nothing.
    fn line(&mut self, t: &str, what: &str, nums: &[(&str, u64)], detail: &str) {
        if let Some(l) = self.0.as_mut() {
            l.rec.line(t, what, nums, detail);
        }
    }

    /// The `ret` line of an engine call that runs the game on and, at a decision, its
    /// `dec` line.
    fn ret(&mut self, live: &Live, r: &Result<bool, String>) {
        let Some(rec) = self.0.as_mut().map(|l| &mut l.rec) else {
            return;
        };
        match r {
            Ok(true) => {
                rec.line("ret", "decision", &[], "");
                let d = &live.dec;
                let p = Posed {
                    seat: d.seat,
                    answerer: d.answerer,
                    kind: d.kind as u8,
                    topic: d.topic as u8,
                    frame: d.frame,
                    count: d.count,
                    tag: d.tag,
                };
                rec.decision(&*live.g, &p);
            }
            Ok(false) => rec.line("ret", "over", &[], ""),
            Err(e) => rec.line("ret", "err", &[], e),
        }
    }

    /// Starts the game: under the `Full` journal when it is traced.
    pub(super) fn begin(&mut self, t: &Tables, seed: u64) -> Result<Live, String> {
        self.line("call", "start", &[], "");
        let live = match self.0.as_mut() {
            Some(l) => Live::begin_with::<Full, _>(t, seed, 0, l),
            None => Live::begin(t, seed),
        };
        match live {
            Ok(live) => {
                self.ret(&live, &Ok(true));
                Ok(live)
            }
            Err(e) => {
                self.line("ret", "err", &[], &e);
                self.end("stall");
                Err(e)
            }
        }
    }

    /// Answer `i` (action `code`) to the posed decision.
    pub(super) fn apply(
        &mut self,
        live: &mut Live,
        t: &Tables,
        i: u16,
        code: u32,
    ) -> Result<bool, String> {
        let nums = [("idx", u64::from(i)), ("code", u64::from(code))];
        self.line("call", "apply", &nums, "");
        let r = match self.0.as_mut() {
            Some(l) => live.apply_with::<Full, _>(t, i, l),
            None => live.apply(t, i),
        };
        self.ret(live, &r);
        r
    }

    /// Seat `seat` concedes before the posed decision is answered: a `leave` call and,
    /// when the seat left, a `step` call that runs the game on. Whether the game goes
    /// on. A seat the engine does not let leave yet stays (`blocked`), and the posed
    /// decision stands.
    pub(super) fn concede(
        &mut self,
        live: &mut Live,
        t: &Tables,
        seat: u8,
    ) -> Result<bool, String> {
        self.line("call", "leave", &[("mask", 1u64 << seat)], "");
        let left = match self.0.as_mut() {
            Some(l) => live.leave_with::<Full, _>(t, seat, l),
            None => live.leave_with::<NoJournal, _>(t, seat, &mut ()),
        };
        match &left {
            Ok(true) => self.line("ret", "ok", &[], ""),
            Ok(false) => self.line("ret", "blocked", &[], ""),
            Err(e) => self.line("ret", "err", &[], e),
        }
        if !left? {
            return Ok(true);
        }
        self.line("call", "step", &[], "");
        let r = match self.0.as_mut() {
            Some(l) => live.step_with::<Full, _>(t, l),
            None => live.step_with::<NoJournal, _>(t, &mut ()),
        };
        self.ret(live, &r);
        r
    }

    /// The event trace's last line says why the game stopped.
    pub(super) fn end(&mut self, why: &str) {
        if let Some(l) = self.0.as_mut() {
            l.rec.end(why);
        }
    }
}
