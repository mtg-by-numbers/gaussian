//! The leader's answer script a follower repeats (`--script`, `--lslog`; D13).
//!
//! A leader run plays the deal normally and writes a canonical trace; the `D`
//! records of that trace are the script: for every canonical decision `k` of
//! game `g`, the leader's option count, option hash and chosen canonical
//! action code. This module reads those rows once into a sorted `Vec` (no hash
//! map) and answers every posed decision from the row it finds, so a follower
//! plays the leader's line past any benign encoding difference instead of
//! diverging at the first one. Either engine can lead: this is the gaussian
//! half of the lockstep the gorge driver already follows
//! (`tools/xengine/README.md`, "Answer-script lockstep").
//!
//! Alignment is by `k`, the canonical posed-decision ordinal, exactly as in
//! the traces: a one-option decision is elided by both engines and does not
//! advance `k`, so an elision never consumes a script row (grain rule 3), and
//! the two engines eliding different numbers of internal decisions is why `k`
//! cannot be derived from a native step.
//!
//! The log is the gorge driver's format, so one reader aggregates both
//! directions: one `L` row per posed decision —
//! `L game k kind purpose n hash code index status note` — and a `C` footer per
//! status. A `match` (same option count and hash) keeps the policy's own
//! answer, which is what keeps a followed game identical to an unfollowed one
//! when the two engines agree; every other row submits the leader's action
//! code through our own option list, which is what lets deeper differences
//! keep surfacing instead of stopping at the first.
//!
//! This is a driver, not an engine: it changes what answer is submitted, never
//! what the engine offers.

use core::fmt::Write as _;

use gx_oracle::canon::options_hash;
use gx_oracle::trace::{Record, parse_line};

/// Same option count and hash: the policy's own answer is submitted.
pub(crate) const MATCH: u8 = 0;
/// Same `k`, a different option set: the leader's action code is submitted.
pub(crate) const OPTIONS: u8 = 1;
/// A matching option set whose leader code is absent here (a defect).
pub(crate) const MISSING_CODE: u8 = 2;
/// A decision the leader did not pose: the policy's own answer is submitted.
pub(crate) const NO_ROW: u8 = 3;
/// Leader rows no follower decision reached (counted once, at exit).
pub(crate) const LEADER_EXTRA: u8 = 4;
/// How many statuses the `C` footer counts.
pub(crate) const STATUSES: usize = 5;
/// Status names in index order ([`MATCH`], [`OPTIONS`], [`MISSING_CODE`],
/// [`NO_ROW`], [`LEADER_EXTRA`]).
pub(crate) const STATUS_NAMES: [&str; STATUSES] =
    ["match", "options", "missing-code", "no-row", "leader-extra"];
/// The footer's order: the gorge driver sorts its status names, so the two
/// logs read the same way.
pub(crate) const FOOTER: [u8; STATUSES] = [LEADER_EXTRA, MATCH, MISSING_CODE, NO_ROW, OPTIONS];

/// One leader decision, decoded from its `D` record.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    game: u32,
    k: u32,
    purpose: u64,
    n: u16,
    hash: u64,
    code: u64,
}

/// The leader trace's header, when the script has one: what tells a script of
/// another deal from ours.
#[derive(Clone, Default, Debug)]
struct Head {
    start: Option<String>,
    seats: u8,
}

/// Every `D` record of one leader trace, sorted by `(game, k)`.
#[derive(Clone, Default, Debug)]
pub(crate) struct Script {
    rows: Vec<Row>,
    head: Head,
}

impl Script {
    /// Reads every `D` line of a leader trace; every other record is skipped.
    /// A trace written by a killed run can end mid-row, and that truncated
    /// last row is the one malformation the reader ignores; anything else is
    /// an error, and so is a repeated `(game, k)`.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let lines: Vec<&str> = text.lines().collect();
        let mut rows = Vec::new();
        let mut head = Head::default();
        for (i, line) in lines.iter().enumerate() {
            if let Some(rest) = line.strip_prefix("# ") {
                head = head_of(rest);
                continue;
            }
            if !line.starts_with("D\t") {
                continue;
            }
            match parse_line(line) {
                Ok(Record::Decision(r)) => rows.push(Row {
                    game: r.game,
                    k: r.k,
                    purpose: r.purpose,
                    n: r.n,
                    hash: r.options_hash,
                    code: r.action,
                }),
                _ if i + 1 == lines.len() => break,
                _ => return Err(format!("line {} is not a decision record", i + 1)),
            }
        }
        rows.sort_unstable_by_key(|r| (r.game, r.k));
        if let Some(w) = rows
            .windows(2)
            .find(|w| w[0].game == w[1].game && w[0].k == w[1].k)
        {
            return Err(format!(
                "decision {} of game {} appears twice",
                w[0].k, w[0].game
            ));
        }
        Ok(Self { rows, head })
    }

    /// The leader's row for posed decision `k` of `game`.
    pub(crate) fn find(&self, game: u32, k: u32) -> Option<&Row> {
        let i = self
            .rows
            .binary_search_by_key(&(game, k), |r| (r.game, r.k))
            .ok()?;
        self.rows.get(i)
    }

    /// Refuses a script written for another deal: the leader trace's header
    /// names its seat count and the sha256 of the start file it played, and
    /// both must be this run's. A bare `D`-record file has no header and no
    /// check to make.
    pub(crate) fn verify(&self, start: &str, seats: usize) -> Result<(), String> {
        if self.head.seats != 0 && usize::from(self.head.seats) != seats {
            return Err(format!(
                "--script: the leader played {} seats, this run plays {seats}",
                self.head.seats
            ));
        }
        match self.head.start.as_deref() {
            Some(s) if s != start => Err(format!(
                "--script: the script is another deal (leader start {s}, this run {start})"
            )),
            _ => Ok(()),
        }
    }

    /// The script rows no follower decision reached: `posed` is the number of
    /// posed decisions of each game this run played, in game order, so a game
    /// this run did not play has no entry.
    pub(crate) fn unreached(&self, posed: &[u32]) -> u32 {
        let mut n = 0u32;
        for r in &self.rows {
            if !posed.get(r.game as usize).is_some_and(|&c| r.k < c) {
                n = n.saturating_add(1);
            }
        }
        n
    }
}

/// The header's `key=value` words (`start=<sha256>`, `seats=<N>`).
fn head_of(rest: &str) -> Head {
    let mut head = Head::default();
    for word in rest.split_whitespace() {
        let Some((key, val)) = word.split_once('=') else {
            continue;
        };
        match key {
            "start" => head.start = Some(val.to_owned()),
            "seats" => head.seats = val.parse().unwrap_or(0),
            _ => {}
        }
    }
    head
}

/// The follower's answer state: the script, what each status counted, and the
/// `L` rows the run writes when it is over.
pub(crate) struct LsLog {
    /// `--script` or `--lslog`: when false every hook is a branch on this byte.
    on: bool,
    script: Script,
    counts: [u32; STATUSES],
    lines: String,
    line: String,
}

impl LsLog {
    pub(crate) fn new(on: bool, script: Script) -> Self {
        Self {
            on,
            script,
            counts: [0; STATUSES],
            lines: String::new(),
            line: String::with_capacity(192),
        }
    }

    pub(crate) const fn on(&self) -> bool {
        self.on
    }

    /// The `L` rows of every posed decision so far, one per line.
    pub(crate) fn lines(&self) -> &str {
        &self.lines
    }

    /// How many decisions each status counted, in index order.
    pub(crate) const fn counts(&self) -> [u32; STATUSES] {
        self.counts
    }

    /// The answer to submit at one posed decision: `chosen` is the policy's own
    /// index into the sorted, de-duplicated `opts`. Only called while
    /// [`Self::on`].
    pub(crate) fn answer(
        &mut self,
        game: u32,
        k: u32,
        dec_kind: u8,
        purpose: u64,
        opts: &[u64],
        chosen: u16,
    ) -> u16 {
        let n = opts.len() as u16;
        let hash = options_hash(opts);
        let mut out = chosen;
        let mut status = NO_ROW;
        let mut row = None;
        if let Some(r) = self.script.find(game, k) {
            row = Some(*r);
            let same = r.n == n && r.hash == hash;
            status = if same { MATCH } else { OPTIONS };
            match opts.iter().position(|&c| c == r.code) {
                // A matching set keeps the policy's own answer; a different
                // one answers the leader's code, so the game goes on down the
                // leader's line.
                Some(_) if same => {}
                Some(j) => out = j as u16,
                None if same => status = MISSING_CODE,
                None => {}
            }
        }
        self.counts[usize::from(status)] = self.counts[usize::from(status)].saturating_add(1);
        self.log(game, k, dec_kind, purpose, n, hash, opts, out, status, row);
        out
    }

    /// Appends one `L` row, in the gorge driver's field order (the last field
    /// is the leader's row, empty for `no-row`).
    #[allow(clippy::too_many_arguments)]
    fn log(
        &mut self,
        game: u32,
        k: u32,
        dec_kind: u8,
        purpose: u64,
        n: u16,
        hash: u64,
        opts: &[u64],
        out: u16,
        status: u8,
        row: Option<Row>,
    ) {
        self.line.clear();
        let _ = write!(
            self.line,
            "L\t{game}\t{k}\t{dec_kind}\t{purpose:016x}\t{n}\t{hash:016x}\t{:016x}\t{out}\t{}\t",
            opts[usize::from(out)],
            STATUS_NAMES[usize::from(status)]
        );
        if let Some(r) = row {
            let _ = write!(
                self.line,
                "lead-n={} lead-hash={:016x} lead-code={:016x}",
                r.n, r.hash, r.code
            );
            if r.purpose != purpose {
                let _ = write!(self.line, " lead-purpose={:016x}", r.purpose);
            }
        }
        self.lines.push_str(&self.line);
        self.lines.push('\n');
    }
}
