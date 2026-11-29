//! `gx-server::record`: the game record (18, phase 1): the pins, the
//! setup, then every answer and every recorded leave in order, append-only;
//! the system of record a game is resumed from by replay.
//!
//! A record is a file of JSON lines, `<game>.gxr` in the server's record
//! directory (a run-time flag; none is built in):
//!
//! ```text
//! {"t":"record","v":2,"game":"g..","pins":{..},"seats":["human",..],"setup":{..}}
//! {"a":17,"h":"<chain hash hex>"}        an answer's option id
//! {"leave":2,"h":"<chain hash hex>"}     a recorded leave (a concession)
//! {"over":8,"h":"<chain hash hex>"}      the result: the winners' mask
//! ```
//!
//! Every entry carries the session's event hash after it ([`Session::chain`]),
//! so a resume compares at every entry and a difference is the divergence
//! alarm. A session appends through a [`Sink`] after it applies an answer and
//! before it publishes a line (18 "Write order"); a failed append undoes the
//! answer. A torn last line (a crash during a write) is cut off on resume:
//! no seat was told of it.
//!
//! Design: [18-production-service.md](../../../docs/hld/18-production-service.md),
//! [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark};
use gx_view::ce::part::Program;

use crate::json::Out;
use crate::session::{N, Session, Setup};
use crate::wire::{self, Value};

/// The record's and the export's version: 2 adds recorded leaves to 17's
/// version 1 `replay` line.
pub const VERSION: i64 = 2;

/// One replayable entry of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// An option id answered by the seat the decision was posed to.
    Answer(u32),
    /// A seat left the game (a concession, CR 104.3a).
    Leave(u8),
}

/// A recorded leave: the seat, after `at` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leave {
    /// Answers applied before it.
    pub at: usize,
    /// The seat.
    pub seat: u8,
}

/// An entry and the session's event hash after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The entry.
    pub entry: Entry,
    /// [`Session::chain`] once it is applied.
    pub chain: u64,
}

impl Row {
    /// An answer row.
    pub fn answer(id: u32, chain: u64) -> Self {
        Self {
            entry: Entry::Answer(id),
            chain,
        }
    }

    /// A leave row.
    pub fn leave(seat: u8, chain: u64) -> Self {
        Self {
            entry: Entry::Leave(seat),
            chain,
        }
    }
}

/// Where a session appends its record.
pub trait Sink {
    /// Appends `rows` and, when the game just ended, its winners; all
    /// durable (as the sink defines it) before `Ok`.
    fn append(&mut self, rows: &[Row], over: Option<u8>) -> Result<(), String>;
}

/// Answers and leaves merged into game order.
pub fn merge(answers: &[u32], leaves: &[Leave]) -> Vec<Entry> {
    let mut out = Vec::with_capacity(answers.len() + leaves.len());
    let mut l = leaves.iter().peekable();
    for (k, &id) in answers.iter().enumerate() {
        while let Some(x) = l.next_if(|x| x.at <= k) {
            out.push(Entry::Leave(x.seat));
        }
        out.push(Entry::Answer(id));
    }
    out.extend(l.map(|x| Entry::Leave(x.seat)));
    out
}

/// Plays `entries` over a new session of `setup`: each answer to the seat
/// its decision is posed to, each leave as that seat's concession. `check`
/// runs after every entry (the resume's hash comparison).
pub fn replay<P: Program>(
    prog: P,
    names: Vec<String>,
    setup: Setup,
    entries: &[Entry],
    mut check: impl FnMut(usize, &Session<P>) -> Result<(), String>,
) -> Result<Session<P>, String> {
    let mut s = Session::new(prog, names, setup)?;
    for (k, e) in entries.iter().enumerate() {
        match *e {
            Entry::Answer(id) => {
                let p = s
                    .posed()
                    .ok_or_else(|| format!("entry {k}: no decision posed"))?;
                let a = crate::session::Answer {
                    tag: p.decision.tag,
                    ids: vec![id],
                };
                let seat = p.decision.answerer;
                s.answer(seat, &a)
            }
            Entry::Leave(seat) => s.concede(seat),
        }
        .map_err(|r| format!("entry {k}: {}", r.reason()))?;
        for q in 0..N as u8 {
            s.take_out(q);
        }
        check(k, &s)?;
    }
    Ok(s)
}

/// What a game was played on (18 "Version pins"): a stored answer means
/// something only to the build and program it was given to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pins {
    /// The wire protocol's version.
    pub protocol: i64,
    /// The engine build: the workspace version.
    pub engine: String,
    /// A hash of the program: the card release's pin and every card's name
    /// in id order (an id means one card only under one program).
    pub program: String,
}

impl Pins {
    /// This build's pins over a program whose cards are `names` (id order).
    pub fn current(names: &[String]) -> Self {
        // FNV-1a over the release tag, then each name and a 0 separator.
        let fnv = |h: u64, b: &[u8]| {
            b.iter()
                .fold(h, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x100_0000_01b3))
        };
        let mut h = fnv(0xcbf2_9ce4_8422_2325, gx_front::ogram::TAG.as_bytes());
        for n in names {
            h = fnv(fnv(h, n.as_bytes()), &[0]);
        }
        Self {
            protocol: crate::session::VERSION,
            engine: env!("CARGO_PKG_VERSION").into(),
            program: format!("{h:016x}"),
        }
    }
}

/// A record's first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The game id.
    pub game: String,
    /// The pins.
    pub pins: Pins,
    /// Each seat's kind: `human`, or a bot policy name (resumed as such).
    pub seats: Vec<String>,
    /// The setup.
    pub setup: Setup,
}

/// The header line.
pub fn header_line(h: &Header) -> String {
    let mut o = Out::new();
    o.obj()
        .str("t", "record")
        .int("v", VERSION)
        .str("game", &h.game);
    o.obj_at("pins")
        .int("protocol", h.pins.protocol)
        .str("engine", &h.pins.engine)
        .str("program", &h.pins.program)
        .end_obj();
    o.arr_at("seats");
    for k in &h.seats {
        o.item_str(k);
    }
    o.end_arr();
    wire::write_setup(&mut o, &h.setup);
    o.end_obj();
    o.finish()
}

fn hex(h: u64) -> String {
    format!("{h:016x}")
}

/// One entry's line.
pub fn row_line(r: &Row) -> String {
    let mut o = Out::new();
    o.obj();
    match r.entry {
        Entry::Answer(id) => o.int("a", i64::from(id)),
        Entry::Leave(seat) => o.int("leave", i64::from(seat)),
    };
    o.str("h", &hex(r.chain)).end_obj();
    o.finish()
}

fn over_line(winners: u8, chain: u64) -> String {
    let mut o = Out::new();
    o.obj()
        .int("over", i64::from(winners))
        .str("h", &hex(chain))
        .end_obj();
    o.finish()
}

/// The record's path for game `id` in `dir`.
pub fn path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.gxr"))
}

/// A game id that is safe as a file name: 1 to 64 of `[0-9a-z-]`.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A record file, appended line by line.
pub struct FileSink {
    f: File,
    sync: bool,
}

impl FileSink {
    /// Creates game `h.game`'s record in `dir` (it must not exist) and
    /// writes its header. `sync`: each append reaches the disk
    /// (`sync_data`) before the session publishes; otherwise it reaches
    /// the operating system only (a process crash loses nothing, a power
    /// loss may lose the tail).
    pub fn create(dir: &Path, h: &Header, sync: bool) -> Result<Self, String> {
        if !valid_id(&h.game) {
            return Err(format!("game id {:?} is not a safe file name", h.game));
        }
        let p = path(dir, &h.game);
        let f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .map_err(|e| format!("record {}: {e}", p.display()))?;
        let mut s = Self { f, sync };
        s.write(&[header_line(h)])?;
        Ok(s)
    }

    fn write(&mut self, lines: &[String]) -> Result<(), String> {
        let mut buf = String::new();
        for l in lines {
            buf.push_str(l);
            buf.push('\n');
        }
        self.f
            .write_all(buf.as_bytes())
            .map_err(|e| e.to_string())?;
        if self.sync {
            self.f.sync_data().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

impl Sink for FileSink {
    fn append(&mut self, rows: &[Row], over: Option<u8>) -> Result<(), String> {
        let mut lines: Vec<String> = rows.iter().map(row_line).collect();
        if let (Some(w), Some(last)) = (over, rows.last()) {
            lines.push(over_line(w, last.chain));
        }
        self.write(&lines)
    }
}

/// A record read back.
#[derive(Clone, Debug)]
pub struct Loaded {
    /// The header.
    pub header: Header,
    /// Every entry, with the hash the live game had after it.
    pub rows: Vec<Row>,
    /// The winners, when the record ends with the result.
    pub over: Option<u8>,
    /// Bytes of whole lines: a torn tail starts here.
    pub whole: u64,
}

fn read_header(v: &Value) -> Result<Header, String> {
    if wire::kind(v) != "record" || wire::int(v, "v") != Some(VERSION) {
        return Err("not a version 2 game record".into());
    }
    let p = v.get("pins").ok_or("record: no pins")?;
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::str).map(String::from);
    Ok(Header {
        game: s(v, "game").ok_or("record: no game")?,
        pins: Pins {
            protocol: wire::int(p, "protocol").ok_or("record: no protocol pin")?,
            engine: s(p, "engine").ok_or("record: no engine pin")?,
            program: s(p, "program").ok_or("record: no program pin")?,
        },
        seats: v
            .get("seats")
            .and_then(Value::arr)
            .ok_or("record: no seats")?
            .iter()
            .map(|k| k.str().map(String::from).ok_or("record: a seat kind"))
            .collect::<Result<_, _>>()?,
        setup: wire::read_setup(v.get("setup").ok_or("record: no setup")?)?,
    })
}

fn read_row(v: &Value) -> Result<(Option<Row>, Option<u8>), String> {
    let chain = v
        .get("h")
        .and_then(Value::str)
        .and_then(|h| u64::from_str_radix(h, 16).ok())
        .ok_or("record: an entry has no hash")?;
    if let Some(w) = wire::int(v, "over") {
        return Ok((None, u8::try_from(w).ok()));
    }
    let entry = match wire::int(v, "a") {
        Some(id) => Entry::Answer(u32::try_from(id).map_err(|_| "record: an id")?),
        None => wire::read_entry(v)?,
    };
    Ok((Some(Row { entry, chain }), None))
}

/// Reads the record at `p`. A last line without its newline is a torn
/// write and is left out; any other bad line is an error.
pub fn load(p: &Path) -> Result<Loaded, String> {
    let bytes = std::fs::read(p).map_err(|e| format!("record {}: {e}", p.display()))?;
    let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let text = std::str::from_utf8(bytes.get(..whole).unwrap_or_default())
        .map_err(|_| "record: not UTF-8")?;
    let mut lines = text.lines();
    let first = wire::read(lines.next().ok_or("record: empty")?)?;
    let header = read_header(&first)?;
    let mut rows = Vec::new();
    let mut over = None;
    for (k, l) in lines.enumerate() {
        if over.is_some() {
            return Err(format!("record line {}: after the result", k + 2));
        }
        let (r, o) = read_row(&wire::read(l)?).map_err(|e| format!("line {}: {e}", k + 2))?;
        rows.extend(r);
        over = o;
    }
    Ok(Loaded {
        header,
        rows,
        over,
        whole: whole as u64,
    })
}

/// Resumes the unfinished game recorded at `p` by replay (18 "Crash
/// recovery"): its pins must equal `pins`, and after every entry the
/// replay's event hash must equal the recorded one, or the game is held
/// (the divergence alarm, returned as the error). The torn tail, if any,
/// is cut off and the session appends to the same file from then on.
pub fn resume<P: Program>(
    prog: P,
    names: Vec<String>,
    pins: &Pins,
    p: &Path,
    sync: bool,
) -> Result<(Header, Session<P>), String> {
    let l = load(p)?;
    if l.over.is_some() {
        return Err("the game is over".into());
    }
    if &l.header.pins != pins {
        return Err(format!(
            "pins differ: recorded {:?}, this build {:?}",
            l.header.pins, pins
        ));
    }
    let entries: Vec<Entry> = l.rows.iter().map(|r| r.entry).collect();
    let mut s = replay(prog, names, l.header.setup.clone(), &entries, |k, s| {
        let want = l.rows.get(k).map_or(0, |r| r.chain);
        if s.chain() == want {
            Ok(())
        } else {
            Err(format!(
                "divergence alarm: entry {k}: replay hash {:016x}, recorded {want:016x}",
                s.chain()
            ))
        }
    })?;
    let f = OpenOptions::new()
        .write(true)
        .open(p)
        .map_err(|e| format!("record {}: {e}", p.display()))?;
    f.set_len(l.whole).map_err(|e| e.to_string())?;
    let mut f = f;
    std::io::Seek::seek(&mut f, std::io::SeekFrom::End(0)).map_err(|e| e.to_string())?;
    s.set_sink(Box::new(FileSink { f, sync }));
    Ok((l.header, s))
}

/// The ids of the unfinished games recorded in `dir` (a record without its
/// result line), in id order. A record that cannot be read is listed too:
/// resuming it says why it is held.
pub fn unfinished(dir: &Path) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        let Some(id) = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".gxr"))
        else {
            continue;
        };
        if valid_id(id) && load(&p).map_or(true, |l| l.over.is_none()) {
            ids.push(id.to_string());
        }
    }
    ids.sort();
    Ok(ids)
}

/// The `Full` journal's sink: this transition's events, how many went
/// before (a mark's `ring_tail` is absolute), and the `gxchain64` hash of
/// every event of the game (gx-log, the `Full` journal ring's fold; F34).
/// A mark carries the hash, so a rollback puts it back exactly, past
/// events already sent included.
#[derive(Debug, Clone)]
pub(crate) struct Collect {
    pub(crate) rows: Vec<Event>,
    pub(crate) base: u64,
    pub(crate) hash: u64,
    /// A rollback reached events already sent (CR 734): seats resync.
    pub(crate) rolled_back: bool,
}

impl Default for Collect {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            base: 0,
            hash: gx_log::log::SEED,
            rolled_back: false,
        }
    }
}

impl FullLog for Collect {
    fn append(&mut self, ev: &Event) {
        self.rows.push(*ev);
        self.hash = gx_log::log::step(self.hash, &ev.to_bytes());
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.base + self.rows.len() as u64,
            chain_hash: self.hash,
        }
    }
    fn check(&self, m: FullMark) -> Result<(), FullLogError> {
        let tail = self.base + self.rows.len() as u64;
        if m.ring_tail > tail {
            return Err(FullLogError::Ahead {
                mark: m.ring_tail,
                tail,
            });
        }
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.check(m)?;
        match m.ring_tail.checked_sub(self.base) {
            Some(k) => self.rows.truncate(k as usize),
            None => {
                // Events already sent are undone: the stream restarts at
                // the mark's position (F34).
                self.rows.clear();
                self.base = m.ring_tail;
                self.rolled_back = true;
            }
        }
        self.hash = m.chain_hash;
        Ok(())
    }
}
