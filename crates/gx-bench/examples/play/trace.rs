//! What a recorded game keeps for the evidence bundle: one line per decision,
//! the `Full` journal rows and chain hash at the end, and a panic's site and
//! backtrace. A panic hook, installed by the soak, leaves the last panic of
//! each thread here for the game that caught it.

use std::cell::RefCell;

use gx_core::control::Decision;
use gx_log::replay::{Record, verify_into};
use gx_state::event::{EmitDerived, EmitStore};
use gx_state::store::n4::Store;

/// One decision, as `decisions.tsv` lists it.
#[derive(Clone, Copy, Debug)]
pub struct DecLine {
    pub idx: u64,
    pub turn: u32,
    pub seat: u8,
    pub kind: u8,
    pub topic: u8,
    pub count: u16,
    /// The code the policy answered with; `u32::MAX` while unanswered (a panic).
    pub chosen: u32,
    /// The per-decision key mixed into the game hash (no history in it).
    pub key: u64,
    /// The running game hash after this decision was mixed in.
    pub hash: u64,
    /// The seats a target choice listed (bit `s` for seat `s`); 0 for
    /// every other decision.
    pub seats: u16,
}

/// A caught panic.
#[derive(Clone, Debug)]
pub struct PanicInfo {
    /// `file:line` of the panic.
    pub site: String,
    /// The message and the backtrace.
    pub text: String,
}

/// A recorded game.
#[derive(Default)]
pub struct Trace {
    pub lines: Vec<DecLine>,
    /// The `Full` journal rows the ring still held at the end.
    pub rows: Vec<[u8; 16]>,
    /// Index of `rows[0]` in the whole log (rows before it were overwritten).
    pub first_row: u64,
    /// The chain hash over every row of the game.
    pub chain: u64,
    /// The store at the end of the game, as the state blob encodes it.
    pub blob: Vec<u8>,
    /// The record re-applied to its start store, against the end store:
    /// the note for `replay.txt`, or why it did not match.
    pub reapplied: Option<Result<String, String>>,
    pub panic: Option<PanicInfo>,
}

impl Trace {
    pub fn push(&mut self, idx: u64, turn: u32, d: &Decision, key: u64, hash: u64) {
        self.lines.push(DecLine {
            idx,
            turn,
            seat: d.seat,
            kind: d.kind as u8,
            topic: d.topic as u8,
            count: d.count,
            chosen: u32::MAX,
            key,
            hash,
            seats: 0,
        });
    }

    /// Records the seats the last pushed target choice listed.
    pub fn listed(&mut self, seats: u16) {
        if let Some(l) = self.lines.last_mut() {
            l.seats = seats;
        }
    }

    /// Records the code the last pushed decision was answered with.
    pub fn answered(&mut self, code: u32) {
        if let Some(l) = self.lines.last_mut() {
            l.chosen = code;
        }
    }

    /// The shortest repeating window at the end of the game, by the rule of
    /// the soak notes: the smallest period `p` under 40 such that the last
    /// keys repeat with period `p` for more than `5 p` decisions. Returns
    /// `(start, period)`.
    pub fn cycle(&self) -> Option<(usize, usize)> {
        let n = self.lines.len();
        (1..40usize).find_map(|p| {
            let mut i = n.checked_sub(p + 1)?;
            while self.lines[i].key == self.lines[i + p].key {
                if i == 0 {
                    i = usize::MAX;
                    break;
                }
                i -= 1;
            }
            let s = i.wrapping_add(1);
            (n - s > 5 * p).then_some((s, p))
        })
    }

    /// `decisions.tsv`: all lines when `last` is `None`, else the last `last`.
    pub fn tsv(&self, last: Option<usize>) -> String {
        let from = last.map_or(0, |l| self.lines.len().saturating_sub(l));
        let mut o = String::from("index\tturn\tseat\tkind\ttopic\toptions\tchosen\thash_after\n");
        for l in &self.lines[from..] {
            let c = if l.chosen == u32::MAX {
                "-".to_owned()
            } else {
                l.chosen.to_string()
            };
            o += &format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{c}\t{:016x}\n",
                l.idx, l.turn, l.seat, l.kind, l.topic, l.count, l.hash
            );
        }
        o
    }

    /// The first journal row where `self` and `other` differ: its index and
    /// the event kind of the row of `self` (the kind field leads the row).
    pub fn first_diff(&self, other: &Trace) -> Option<(u64, u16)> {
        if self.first_row != other.first_row && !self.rows.is_empty() && !other.rows.is_empty() {
            return Some((self.first_row.min(other.first_row), 0));
        }
        let n = self.rows.len().max(other.rows.len());
        (0..n).find_map(|i| {
            let (a, b) = (self.rows.get(i), other.rows.get(i));
            (a != b).then(|| {
                let r = a.or(b).copied().unwrap_or([0; 16]);
                (self.first_row + i as u64, u16::from_le_bytes([r[0], r[1]]))
            })
        })
    }

    /// `events.log`: the chain hash, the index of the first row held and the
    /// row count (little-endian u64 each), then the 16-byte rows as `gx-log`
    /// writes them.
    pub fn events_log(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(24 + self.rows.len() * 16);
        o.extend_from_slice(&self.chain.to_le_bytes());
        o.extend_from_slice(&self.first_row.to_le_bytes());
        o.extend_from_slice(&(self.rows.len() as u64).to_le_bytes());
        for r in &self.rows {
            o.extend_from_slice(r);
        }
        o
    }
}

/// Refolds the chain hash over the rows of an `events.log` and compares it
/// with the header's: `Ok` names the match. A log whose ring wrapped lost its
/// first rows and cannot refold from the seed; that is `Err` with the reason.
/// (The rows alone cannot re-apply to a store: a shuffle's order and a
/// frame body travel beside them, which this journal does not keep.)
pub fn refold(log: &[u8]) -> Result<String, String> {
    let word = |i: usize| -> Option<u64> {
        Some(u64::from_le_bytes(
            log.get(8 * i..8 * i + 8)?.try_into().ok()?,
        ))
    };
    let (Some(chain), Some(first), Some(n)) = (word(0), word(1), word(2)) else {
        return Err("short header".to_owned());
    };
    if first != 0 {
        return Err(format!("wrapped: the first {first} rows are gone"));
    }
    let rows = log.get(24..).unwrap_or(&[]);
    if rows.len() as u64 != n * 16 {
        return Err(format!("{} row bytes for {n} rows", rows.len()));
    }
    let h = rows
        .as_chunks::<16>()
        .0
        .iter()
        .fold(gx_log::log::SEED, gx_log::log::step);
    if h == chain {
        Ok(format!("match {chain:016x} over {n} rows\n"))
    } else {
        Err(format!(
            "differ: log says {chain:016x}, rows refold to {h:016x}"
        ))
    }
}

/// Re-applies `rec` to its start store and compares the refolded chain hash
/// and the final store with `end` (the generator aside, as `gx-log` does).
pub fn reapply(rec: &Record<Store>, end: &Store) -> Result<String, String> {
    let mut st = Box::new(Store::EMPTY);
    let mut d = Box::new(<<Store as EmitStore>::Derived as EmitDerived>::ZERO);
    match verify_into(rec, end, &mut st, &mut d) {
        Ok(f) => Ok(format!(
            "reapplied {} events to the start store: hash {:016x}, end store matches\n",
            f.events, f.hash
        )),
        Err(e) => Err(format!("reapply failed: {e:?}\n")),
    }
}

thread_local! {
    static LAST_PANIC: RefCell<Option<PanicInfo>> = const { RefCell::new(None) };
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While set on this thread, a panic is recorded but not printed (a recorded
/// game catches its own panic).
pub fn quiet(on: bool) {
    QUIET.with(|q| q.set(on));
}

/// Makes every panic leave its site and backtrace for [`take_panic`], and
/// print as before unless the thread is [`quiet`]. Installed once.
pub fn install_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            record(info);
            if !QUIET.with(std::cell::Cell::get) {
                prev(info);
            }
        }));
    });
}

fn record(info: &std::panic::PanicHookInfo<'_>) {
    {
        let site = info.location().map_or_else(
            || "unknown".to_owned(),
            |l| format!("{}:{}", l.file(), l.line()),
        );
        let msg = info
            .payload()
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| {
                info.payload()
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
            });
        let text = format!(
            "{}\nat {site}\n\n{}\n",
            msg.unwrap_or_else(|| "panic".to_owned()),
            std::backtrace::Backtrace::force_capture()
        );
        LAST_PANIC.with(|p| *p.borrow_mut() = Some(PanicInfo { site, text }));
    }
}

/// The last panic on this thread, once.
pub fn take_panic() -> Option<PanicInfo> {
    LAST_PANIC.with(|p| p.borrow_mut().take())
}
