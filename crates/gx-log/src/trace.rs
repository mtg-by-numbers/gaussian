//! `gx-log::trace`: the event trace, the `Full` journal written out as lines a checker reads.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md) ("Undo
//! marks": every event is a row of the `Full` log, frame events included, D17);
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A [`Recorder`] writes one run to one file, a JSON object per line, and holds
//! no rule: an event row goes out as its own fields, a rollback as one line (the
//! rows after it did not happen), and a harness adds a line per engine call, per
//! result and per posed decision (a few store fields and the store's frame
//! stack). It never changes a game. What a control row packs into its operands
//! is named by the reader, `tools/tla/rows.py`, which rebuilds the frame stack
//! from the kept rows and checks it against every `dec` line.
//!
//! Only a test harness builds one, when [`ENV`] names a directory; no session,
//! search or bench path names this module. [`Recorder::create`] allocates (one
//! fixed buffer, two paths) and nothing after it does: make the recorder before
//! the run, outside a checked scope, and it may then record inside one (14).
//!
//! # Line format, version 2
//!
//! ```text
//! {"t":"trace","v":2,"harness":H,"id":ID,"seats":N,"commit":C,"point":P}
//! {"t":"e","i":I,"k":KIND,"ca":CAUSE,"bt":BATCH,"a":A,"b":B,"c":C,"s":SEAT,"f":FLAGS,"stn":N,"st":[WORD,..]}
//! {"t":"rb","ln":L,"to":T,"drop":D}
//! {"t":"call","ln":L,"o":CALL,..}
//! {"t":"ret","ln":L,"o":RESULT,"d":TEXT}
//! {"t":"note","ln":L,"o":WHAT,"d":TEXT}
//! {"t":"dec","ln":L,"i":I,"seat":S,"ans":S,"dk":KIND,"topic":TOPIC,"at":AT,"n":OPTIONS,"tag":TAG,
//!  "seats":N,"start":S,"act":S,"pri":S,"left":MASK,"win":MASK,"hfl":FLAGS,"turn":N,"cur":N,"pend":0|1,
//!  "stack":N,"trig":[N,..],"fs":[[AT,KIND,FLAGS,SIZE,PC,BELOW,BODY],..]}
//! {"t":"end","ln":L,"rows":R,"why":WHY}
//! ```
//!
//! - `trace` is the first line: the harness, what replays the run, its seats, the
//!   commit (a label, [`ENV_COMMIT`]) and the engine point that was on (empty: none).
//! - `e` is one appended event row. `i` is its index, the count of rows kept so far;
//!   `k` its kind name as `docs/hld/spec/events.toml` spells it (`?` with the kind
//!   byte in `kn` for a kind without one). `ca`, `bt`, `a`, `b`, `c` and `f` are left
//!   out when 0 and `s` when 15 (no seat). `stn` is the length in words of the row's
//!   staged payload (a frame's body) and `st` its first 64 words; both are left out
//!   when the row staged none.
//! - `rb`: the log went back to a mark (CR 734.1). The `drop` newest rows are gone,
//!   `to` rows are kept, and the next `e` line has `i` equal to `to`.
//! - `call` and `ret` bracket one engine call of the harness and never nest; `note`
//!   is a line of the harness's own. The harness names them and their fields.
//! - `dec` is a posed decision as the engine returned it (`seat`, `ans`, kind,
//!   topic, the posing frame's offset `at`, `n` options, `tag`) with what the store
//!   holds then: the seat header (`seats` to `hfl`), the turn number and the turn
//!   plan's cursor, the decision-pending flag, the objects on the stack, the pending
//!   trigger rows by controller, and `fs`, the frame stack bottom first: each frame's
//!   offset, the five fields of its header and its first eight body bytes in hex.
//! - `end` is the last line: the rows kept and how the run ended (`panic` when the
//!   recorder is dropped by a panic: the run stopped where the lines stop). A file
//!   takes its name when its run ends, so a named file has one.
//!
//! `ln` numbers the lines after the header that are not `e` rows, from 1 (the
//! header has none), so with `i` a reader sees a line that is missing. A file
//! whose write failed keeps its `.tmp` name.

use gx_state::event::emit::{DECISION_PENDING, frame};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The environment variable that names the directory event traces go to; unset, no harness records.
pub const ENV: &str = "GX_TRACE_DIR";
/// Names engine points (one, several with commas between, or `*` for all): only runs on
/// those wrong engines are recorded, each under its point's name (unset: the real engine's).
pub const ENV_POINT: &str = "GX_TRACE_POINT";
/// The commit the header line states (a label; unset: `unknown`).
pub const ENV_COMMIT: &str = "GX_TRACE_COMMIT";

/// Frame kind names by header byte (04 "Frames"); a harness test holds them equal to `gx-core`'s.
pub const FRAME: [&str; 16] = [
    "Game",
    "Turn",
    "Step",
    "Priority",
    "Cast",
    "Activate",
    "Resolve",
    "Choose",
    "TriggerOrder",
    "Sba",
    "Replace",
    "DeclareAttackers",
    "DeclareBlockers",
    "CombatDamage",
    "Subgame",
    "Melee",
];
/// Decision kind names by `dkind` (04 "Decisions").
pub const DECISION: [&str; 6] = [
    "Priority",
    "Choose",
    "TriggerOrder",
    "DeclareAttackers",
    "DeclareBlockers",
    "Mulligan",
];
/// Topic names by topic byte (04 "Decisions").
pub const TOPIC: [&str; 10] = [
    "Plain",
    "Mana",
    "Target",
    "Announce",
    "Hand",
    "Permanent",
    "YesNo",
    "Replacement",
    "StateBased",
    "Library",
];

/// The buffer lines pass through; a full one goes to the file.
const BUF: usize = 1 << 16;
/// Staged words written per row; the rest are counted (`stn`).
const STAGED: usize = 64;

/// A posed decision as the harness read it from `gx-core` (numbers only).
#[derive(Clone, Copy, Debug, Default)]
pub struct Posed {
    /// Whose decision it is.
    pub seat: u8,
    /// The answering seat.
    pub answerer: u8,
    /// The decision kind byte.
    pub kind: u8,
    /// The topic byte.
    pub topic: u8,
    /// Byte offset of the posing frame.
    pub frame: u16,
    /// Legal actions.
    pub count: u16,
    /// The decision's tag.
    pub tag: u32,
}

/// What an event trace's first line says of its run.
#[derive(Clone, Copy, Debug)]
pub struct Head<'a> {
    /// The harness: `scenario`, `template`, `soak`.
    pub harness: &'a str,
    /// What replays the run: a scenario path, or tables, seed and policy.
    pub id: &'a str,
    /// Seats in the game.
    pub seats: u8,
    /// The engine point that is on, or empty for the real engine.
    pub point: &'a str,
}

/// The directory [`ENV`] names, if it is set and not empty.
pub fn dir() -> Option<PathBuf> {
    std::env::var_os(ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Writes one run's event trace. Every method after [`Recorder::create`] is free of allocation.
pub struct Recorder {
    out: File,
    tmp: PathBuf,
    path: PathBuf,
    buf: Box<[u8]>,
    len: usize,
    /// Rows alive: the next row's index.
    rows: u64,
    /// Lines written that are not event rows: the last one's `ln`.
    lines: u64,
    /// A write failed: lines are lost and the file keeps its temporary name.
    failed: bool,
    staged: [u16; STAGED],
    staged_n: usize,
    why: [u8; 48],
    why_n: usize,
}

impl Recorder {
    /// Opens `path` (its directories are made) and writes the header line. The file takes
    /// its name when the recorder is dropped, so a reader never sees half of one. The one
    /// call that allocates: make it before the run, outside a checked scope (14).
    pub fn create(path: &Path, head: &Head<'_>) -> std::io::Result<Recorder> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".{}.{n}.tmp", std::process::id()));
        let tmp = PathBuf::from(tmp);
        Ok(Recorder::over(File::create(&tmp)?, tmp, path, head))
    }

    /// A recorder over `out`, the open file `tmp` that is renamed to `path` at the end
    /// ([`Recorder::create`] makes both; a test hands a file that refuses writes).
    pub fn over(out: File, tmp: PathBuf, path: &Path, head: &Head<'_>) -> Recorder {
        let mut r = Recorder {
            out,
            tmp,
            path: path.to_owned(),
            buf: vec![0u8; BUF].into_boxed_slice(),
            len: 0,
            rows: 0,
            lines: 0,
            failed: false,
            staged: [0; STAGED],
            staged_n: 0,
            why: [0; 48],
            why_n: 0,
        };
        let commit = std::env::var(ENV_COMMIT).unwrap_or_else(|_| "unknown".to_owned());
        r.raw(b"{\"t\":\"trace\",\"v\":2");
        r.text("harness", head.harness);
        r.text("id", head.id);
        r.num("seats", u64::from(head.seats));
        r.text("commit", &commit);
        r.text("point", head.point);
        r.close();
        r
    }

    /// Rows alive so far: appended and not rolled back.
    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// Whether a write failed: the file is then not whole and is never given its name.
    pub fn failed(&self) -> bool {
        self.failed
    }

    // ------------------------------------------------------------ bytes

    /// Bytes of a line, through the buffer: a full buffer goes to the file first, so a
    /// line has no longest length.
    fn raw(&mut self, mut b: &[u8]) {
        while !b.is_empty() {
            if self.len == self.buf.len() {
                self.flush();
            }
            let n = b.len().min(self.buf.len() - self.len);
            let (now, rest) = b.split_at(n);
            if let Some(d) = self.buf.get_mut(self.len..self.len + n) {
                d.copy_from_slice(now);
            }
            self.len += n;
            b = rest;
        }
    }

    fn digits(&mut self, mut v: u64) {
        let mut d = [0u8; 20];
        let mut i = d.len();
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.raw(&d[i..]);
    }

    fn key(&mut self, k: &str) {
        self.raw(b",\"");
        self.raw(k.as_bytes());
        self.raw(b"\":");
    }

    fn num(&mut self, k: &str, v: u64) {
        self.key(k);
        self.digits(v);
    }

    /// A string value: quotes, backslashes and control bytes become `_`.
    fn quoted(&mut self, s: &str) {
        self.raw(b"\"");
        for &c in s.as_bytes() {
            let c = if c < 0x20 || c == b'"' || c == b'\\' {
                b'_'
            } else {
                c
            };
            self.raw(&[c]);
        }
        self.raw(b"\"");
    }

    fn text(&mut self, k: &str, s: &str) {
        self.key(k);
        self.quoted(s);
    }

    fn name(&mut self, k: &str, table: &[&str], i: u8) {
        self.text(k, table.get(usize::from(i)).copied().unwrap_or("?"));
    }

    /// Starts a line of type `t` that is not an event row: its running number comes first.
    fn open(&mut self, t: &str) {
        self.lines += 1;
        self.raw(b"{\"t\":");
        self.quoted(t);
        self.num("ln", self.lines);
    }

    fn close(&mut self) {
        self.raw(b"}\n");
    }

    /// The buffer goes to the file. A failed write is remembered and the lines are lost,
    /// never a game: the event trace is a by-product.
    fn flush(&mut self) {
        let bytes = self.buf.get(..self.len).unwrap_or(&[]);
        self.failed = self.failed || self.out.write_all(bytes).is_err();
        self.len = 0;
    }

    // ------------------------------------------------------------ rows

    /// The staged words of the row the next [`Recorder::row`] takes.
    pub fn staged(&mut self, words: &[u16]) {
        self.staged_n = words.len();
        for (d, s) in self.staged.iter_mut().zip(words) {
            *d = *s;
        }
    }

    /// One appended event row: its own fields, one that holds its usual value left out.
    pub fn row(&mut self, ev: &Event) {
        let kind = K::from_u8(ev.kind);
        self.raw(b"{\"t\":\"e\"");
        self.num("i", self.rows);
        self.text("k", kind.map_or("?", K::name));
        if kind.is_none() {
            self.num("kn", u64::from(ev.kind));
        }
        for (k, v, usual) in [
            ("ca", u32::from(ev.cause), 0),
            ("bt", u32::from(ev.batch), 0),
            ("a", ev.a, 0),
            ("b", ev.b, 0),
            ("c", ev.c(), 0),
            ("s", u32::from(ev.seat()), 15),
            ("f", u32::from(ev.flags()), 0),
        ] {
            if v != usual {
                self.num(k, u64::from(v));
            }
        }
        if self.staged_n > 0 {
            self.num("stn", self.staged_n as u64);
            self.key("st");
            for i in 0..self.staged_n.min(STAGED) {
                self.raw(if i == 0 { b"[" } else { b"," });
                self.digits(u64::from(self.staged[i]));
            }
            self.raw(b"]");
            self.staged_n = 0;
        }
        self.close();
        self.rows += 1;
    }

    /// The log dropped its newest `drop` rows (a rollback to a mark, CR 734.1).
    pub fn rollback(&mut self, drop: u64) {
        self.rows = self.rows.saturating_sub(drop);
        self.open("rb");
        self.num("to", self.rows);
        self.num("drop", drop);
        self.close();
    }

    // ------------------------------------------------------------ the harness's lines

    /// A harness line of type `t` (`call`, `ret`, `note`) named `what`, with numbers and one text.
    pub fn line(&mut self, t: &str, what: &str, nums: &[(&str, u64)], detail: &str) {
        self.open(t);
        self.text("o", what);
        for &(k, v) in nums {
            self.num(k, v);
        }
        if !detail.is_empty() {
            self.text("d", detail);
        }
        self.close();
    }

    /// [`Recorder::line`] with the text formatted in place (an error's `Debug`).
    pub fn line_fmt(&mut self, t: &str, what: &str, detail: core::fmt::Arguments<'_>) {
        struct Safe<'a>(&'a mut Recorder);
        impl core::fmt::Write for Safe<'_> {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                for &c in s.as_bytes() {
                    let ok = c >= 0x20 && c != b'"' && c != b'\\';
                    self.0.raw(&[if ok { c } else { b'_' }]);
                }
                Ok(())
            }
        }
        self.open(t);
        self.text("o", what);
        self.raw(b",\"d\":\"");
        let _ = core::fmt::write(&mut Safe(self), detail);
        self.raw(b"\"");
        self.close();
    }

    /// How the run ended, for the last line (`over`, `cap`, a stall's reason).
    pub fn end(&mut self, why: &str) {
        self.why_n = why.len().min(self.why.len());
        for (d, s) in self.why.iter_mut().zip(why.as_bytes()) {
            *d = if s.is_ascii_graphic() && *s != b'"' && *s != b'\\' {
                *s
            } else {
                b'_'
            };
        }
    }

    /// A posed decision, with the store fields the events alone make awkward: the seats,
    /// the turn, the stack, the pending triggers by controller and the store's frame stack,
    /// each frame as `[offset, kind, flags, size, stage, frame below, first eight body bytes]`.
    pub fn decision<G: EmitStore>(&mut self, g: &G, p: &Posed) {
        let r = g.regions_ref();
        let h = r.header.seat_fields;
        self.open("dec");
        self.num("i", self.rows);
        self.num("seat", u64::from(p.seat));
        self.num("ans", u64::from(p.answerer));
        self.name("dk", &DECISION, p.kind);
        self.name("topic", &TOPIC, p.topic);
        self.num("at", u64::from(p.frame));
        self.num("n", u64::from(p.count));
        self.num("tag", u64::from(p.tag));
        for (k, v) in ["seats", "start", "act", "pri", "left", "win", "fmt", "hfl"]
            .into_iter()
            .zip(h)
        {
            if k != "fmt" {
                self.num(k, u64::from(v));
            }
        }
        self.num("turn", u64::from(r.turn_plan.turn_no));
        self.num("cur", u64::from(r.turn_plan.cursor));
        self.num("pend", u64::from(r.control.flags & DECISION_PENDING));
        let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len();
        self.num("stack", stack as u64);
        let mut by = [0u64; 8];
        for (i, t) in r.pending.iter().enumerate() {
            if !zone::bit(r.pending_free, i)
                && let Some(c) = by.get_mut(usize::from(t.controller))
            {
                *c += 1;
            }
        }
        self.key("trig");
        for (i, c) in by.iter().take(r.n).enumerate() {
            self.raw(if i == 0 { b"[" } else { b"," });
            self.digits(*c);
        }
        self.raw(b"]");
        self.frames(r.frames, usize::from(r.control.used));
        self.close();
    }

    /// The store's frame stack as `fs`, read from the first `used` bytes of the frame region.
    fn frames(&mut self, frames: &[u8], used: usize) {
        let mut at = 0usize;
        self.key("fs");
        self.raw(b"[");
        while let Some(hdr) = frames
            .get(at..used.min(frames.len()))
            .and_then(|f| f.first_chunk::<{ frame::HEADER }>())
        {
            let word = |i: usize| u16::from_le_bytes([hdr[i], hdr[i + 1]]);
            let size = usize::from(word(frame::SIZE));
            if size < frame::HEADER {
                break;
            }
            self.raw(if at == 0 { b"[" } else { b",[" });
            self.digits(at as u64);
            self.raw(b",");
            self.quoted(
                FRAME
                    .get(usize::from(hdr[frame::KIND]))
                    .copied()
                    .unwrap_or("?"),
            );
            for v in [
                u16::from(hdr[frame::FLAGS]),
                word(frame::SIZE),
                word(frame::PC),
                word(frame::BELOW),
            ] {
                self.raw(b",");
                self.digits(u64::from(v));
            }
            self.raw(b",\"");
            let body = frames.get(at + frame::HEADER..at + size.min(2 * frame::HEADER));
            for b in body.unwrap_or(&[]) {
                self.raw(&[b"0123456789abcdef"[usize::from(b >> 4)]]);
                self.raw(&[b"0123456789abcdef"[usize::from(b & 15)]]);
            }
            self.raw(b"\"]");
            at += size;
        }
        self.raw(b"]");
    }
}

/// The end line, then the file's name: a file whose write failed keeps its temporary
/// name, and standard error says so once.
impl Drop for Recorder {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.end("panic");
        }
        self.open("end");
        self.num("rows", self.rows);
        self.raw(b",\"why\":\"");
        let (why, n) = (self.why, self.why_n);
        self.raw(why.get(..n).unwrap_or(&[]));
        self.raw(b"\"");
        self.close();
        self.flush();
        if self.failed {
            eprintln!(
                "event trace: a write failed, {} is not whole and keeps that name",
                self.tmp.display()
            );
        } else if let Err(e) = std::fs::rename(&self.tmp, &self.path) {
            eprintln!("event trace: {}: {e}", self.path.display());
        }
    }
}
