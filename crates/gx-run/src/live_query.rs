//! `live`: what the runs under a directory are doing now (issue #4359), from
//! their `<out>.live.json` files (`pair::live`, and `play`'s own writer).
//!
//! One row per worker, the slowest (longest since its last transition) first,
//! as a table or as `--json`. A worker is flagged when its time since the last
//! transition is far over its own run's longest finished decision
//! ([`FACTOR`] times it, and over [`FLOOR_MS`]), and the table then prints the
//! seed and the command that replays the game. A run that is not `done` and
//! whose process is gone on this machine is `dead`: a killed run, kept apart
//! from a stuck one.
//!
//! The files carry wall times: nothing here is an input to a result file.

use std::path::{Path, PathBuf};

use crate::pair::json::quote;

/// A worker is flagged over this many times its run's longest finished decision.
pub const FACTOR: u64 = 10;
/// ...and over this many milliseconds, so a run's first seconds never flag.
pub const FLOOR_MS: u64 = 5_000;

/// A parsed JSON value (the files are ours: objects, arrays, numbers, strings, bools, null).
#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(v) => v.iter().find(|(n, _)| n == k).map(|(_, v)| v),
            _ => None,
        }
    }
    fn num(&self, k: &str) -> Option<u64> {
        match self.get(k) {
            Some(J::Num(n)) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }
    fn str(&self, k: &str) -> &str {
        match self.get(k) {
            Some(J::Str(s)) => s,
            _ => "",
        }
    }
    fn bool(&self, k: &str) -> bool {
        matches!(self.get(k), Some(J::Bool(true)))
    }
    fn arr(&self, k: &str) -> &[J] {
        match self.get(k) {
            Some(J::Arr(a)) => a,
            _ => &[],
        }
    }
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected `{}` at byte {}", c as char, self.i))
        }
    }
    fn lit(&mut self, w: &str, v: J) -> Result<J, String> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(format!("bad value at byte {}", self.i))
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.eat(b'"')?;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i).ok_or("unterminated string")?;
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or("unterminated escape")?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'u' => {
                            let h = self.b.get(self.i..self.i + 4).ok_or("short \\u")?;
                            let n = u32::from_str_radix(std::str::from_utf8(h).unwrap_or("x"), 16)
                                .map_err(|_| "bad \\u")?;
                            self.i += 4;
                            let ch = char::from_u32(n).unwrap_or('?');
                            out.extend(ch.to_string().bytes());
                        }
                        o => out.push(o),
                    }
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|e| e.to_string())
    }
    fn value(&mut self) -> Result<J, String> {
        self.ws();
        match self.b.get(self.i).copied() {
            Some(b'{') => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(J::Obj(v));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.eat(b':')?;
                    v.push((k, self.value()?));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(J::Obj(v));
                        }
                        _ => return Err(format!("bad object at byte {}", self.i)),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(J::Arr(v));
                }
                loop {
                    v.push(self.value()?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(J::Arr(v));
                        }
                        _ => return Err(format!("bad array at byte {}", self.i)),
                    }
                }
            }
            Some(b'"') => self.string().map(J::Str),
            Some(b't') => self.lit("true", J::Bool(true)),
            Some(b'f') => self.lit("false", J::Bool(false)),
            Some(b'n') => self.lit("null", J::Null),
            Some(_) => {
                let s = self.i;
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c))
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[s..self.i])
                    .ok()
                    .and_then(|t| t.parse().ok())
                    .map(J::Num)
                    .ok_or_else(|| format!("bad number at byte {s}"))
            }
            None => Err("unexpected end".into()),
        }
    }
}

/// Parses one JSON document.
pub fn parse(text: &str) -> Result<J, String> {
    let mut p = P {
        b: text.as_bytes(),
        i: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.i == p.b.len() {
        Ok(v)
    } else {
        Err(format!("trailing text at byte {}", p.i))
    }
}

/// One worker of one run.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub file: String,
    pub tool: String,
    pub pid: u64,
    /// `run`, `done`, or `dead` (not done, its process gone on this machine).
    pub state: &'static str,
    pub worker: usize,
    pub games_done: u64,
    pub games_total: u64,
    pub in_game: bool,
    pub seed: u64,
    pub rotation: u64,
    pub turn: u64,
    pub step: String,
    pub decisions: u64,
    pub cap: u64,
    pub since_ms: Option<u64>,
    /// `seat 2 DeclareBlockers x5`, or empty.
    pub waiting: String,
    pub sims_done: u64,
    pub sims_budget: u64,
    pub think_ms: u64,
    pub engine_ms: u64,
    /// This run's longest finished decision, over every worker and seat.
    pub run_longest_ms: u64,
    pub flagged: bool,
    pub command: Vec<String>,
}

fn alive(pid: u64) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// The rows of one file's document.
pub fn rows_of(file: &str, doc: &J) -> Vec<Row> {
    let done = doc.bool("done");
    let pid = doc.num("pid").unwrap_or(0);
    let state = if done {
        "done"
    } else if alive(pid) {
        "run"
    } else {
        "dead"
    };
    let workers = doc.arr("workers");
    let longest = |w: &J| {
        w.arr("seat_time")
            .iter()
            .filter_map(|s| s.num("longest_ms"))
            .max()
            .unwrap_or(0)
    };
    let run_longest = workers.iter().map(longest).max().unwrap_or(0);
    let command: Vec<String> = doc
        .arr("command")
        .iter()
        .filter_map(|c| {
            if let J::Str(s) = c {
                Some(s.clone())
            } else {
                None
            }
        })
        .collect();
    workers
        .iter()
        .enumerate()
        .map(|(k, w)| {
            let sum = |f: &str| w.arr("seat_time").iter().filter_map(|s| s.num(f)).sum();
            let since_ms = w.num("since_transition_ms");
            let wait = w.get("waiting").filter(|x| matches!(x, J::Obj(_)));
            Row {
                file: file.to_owned(),
                tool: doc.str("tool").to_owned(),
                pid,
                state,
                worker: k,
                games_done: doc.num("games_done").unwrap_or(0),
                games_total: doc.num("games_total").unwrap_or(0),
                in_game: w.bool("in_game"),
                seed: w.num("seed").unwrap_or(0),
                rotation: w.num("rotation").unwrap_or(0),
                turn: w.num("turn").unwrap_or(0),
                step: w.str("step").to_owned(),
                decisions: w.num("decisions").unwrap_or(0),
                cap: w.num("cap").unwrap_or(0),
                since_ms,
                waiting: wait.map_or(String::new(), |x| {
                    format!(
                        "seat {} {} x{}",
                        x.num("seat").unwrap_or(0),
                        x.str("kind"),
                        x.num("options").unwrap_or(0)
                    )
                }),
                sims_done: w.num("sims_done").unwrap_or(0),
                sims_budget: w.num("sims_budget").unwrap_or(0),
                think_ms: sum("think_ms"),
                engine_ms: sum("engine_ms"),
                run_longest_ms: run_longest,
                flagged: state == "run"
                    && since_ms.is_some_and(|s| s > FLOOR_MS.max(FACTOR * run_longest)),
                command: command.clone(),
            }
        })
        .collect()
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else if p.to_string_lossy().ends_with(".live.json") {
            out.push(p);
        }
    }
}

/// Every worker of every run under `dir` (a file is read whole: the writer
/// renames, never edits in place), the slowest first. Finished runs only with `all`.
pub fn load(dir: &Path, all: bool) -> Result<Vec<Row>, String> {
    let mut fs = Vec::new();
    if dir.is_file() {
        fs.push(dir.to_path_buf());
    } else {
        files(dir, &mut fs);
    }
    fs.sort();
    let mut rows = Vec::new();
    for f in fs {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let doc = parse(&text).map_err(|e| format!("{}: {e}", f.display()))?;
        rows.extend(rows_of(&f.display().to_string(), &doc));
    }
    rows.retain(|r| all || r.state != "done");
    rows.sort_by_key(|r| std::cmp::Reverse(r.since_ms.unwrap_or(0)));
    Ok(rows)
}

fn secs(ms: u64) -> String {
    format!("{:.1}s", ms as f64 / 1000.0)
}

/// The table, then one line per flagged game with its seed and command.
pub fn table(rows: &[Row]) -> String {
    let mut o = format!(
        "{:<5} {:<4} {:>8} {:>6} {:>5} {:>5} {:>9} {:>10} {:<24} {:>9} {:>8} {:>8}  {}\n",
        "STATE",
        "FLAG",
        "SINCE",
        "SEED",
        "ROT",
        "TURN",
        "DEC/CAP",
        "STEP",
        "WAITING",
        "SIMS",
        "THINK",
        "ENGINE",
        "RUN (games)"
    );
    for r in rows {
        o.push_str(&format!(
            "{:<5} {:<4} {:>8} {:>6} {:>5} {:>5} {:>9} {:>10} {:<24} {:>9} {:>8} {:>8}  {} ({}/{})\n",
            r.state,
            if r.flagged { "SLOW" } else { "" },
            r.since_ms.map_or("-".to_owned(), secs),
            if r.in_game { r.seed.to_string() } else { "-".to_owned() },
            r.rotation,
            r.turn,
            format!("{}/{}", r.decisions, r.cap),
            r.step,
            r.waiting,
            if r.sims_budget > 0 {
                format!("{}/{}", r.sims_done, r.sims_budget)
            } else {
                "-".to_owned()
            },
            secs(r.think_ms),
            secs(r.engine_ms),
            r.file,
            r.games_done,
            r.games_total
        ));
    }
    for r in rows.iter().filter(|r| r.flagged) {
        o.push_str(&format!(
            "SLOW {} worker {}: seed {} rotation {}, {} since the last transition (longest finished decision {}); command: {}\n",
            r.file,
            r.worker,
            r.seed,
            r.rotation,
            secs(r.since_ms.unwrap_or(0)),
            secs(r.run_longest_ms),
            r.command.join(" ")
        ));
    }
    o
}

/// One row as a JSON object.
pub fn row_json(r: &Row) -> String {
    format!(
        "{{\"file\":{},\"tool\":{},\"pid\":{},\"state\":{},\"worker\":{},\"games_done\":{},\
\"games_total\":{},\"in_game\":{},\"seed\":{},\"rotation\":{},\"turn\":{},\"step\":{},\
\"decisions\":{},\"cap\":{},\"since_transition_ms\":{},\"waiting\":{},\"sims_done\":{},\
\"sims_budget\":{},\"think_ms\":{},\"engine_ms\":{},\"run_longest_ms\":{},\"flagged\":{},\"command\":[{}]}}",
        quote(&r.file),
        quote(&r.tool),
        r.pid,
        quote(r.state),
        r.worker,
        r.games_done,
        r.games_total,
        r.in_game,
        r.seed,
        r.rotation,
        r.turn,
        quote(&r.step),
        r.decisions,
        r.cap,
        r.since_ms.map_or("null".to_owned(), |s| s.to_string()),
        quote(&r.waiting),
        r.sims_done,
        r.sims_budget,
        r.think_ms,
        r.engine_ms,
        r.run_longest_ms,
        r.flagged,
        r.command
            .iter()
            .map(|c| quote(c))
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// The rows as one JSON array.
pub fn json(rows: &[Row]) -> String {
    let items: Vec<String> = rows.iter().map(row_json).collect();
    format!("[{}]\n", items.join(",\n"))
}

/// `live DIR|FILE [--json] [--all]` or `live DIR --serve [ADDR]`: the output
/// text; `--serve` answers only when the server ends.
pub fn run(args: &[String]) -> Result<String, String> {
    let usage = "usage: live DIR|FILE.live.json [--json] [--all] | live DIR --serve [ADDR]";
    let mut dir = None;
    let (mut as_json, mut all) = (false, false);
    let mut serve: Option<String> = None;
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => as_json = true,
            "--all" => all = true,
            "--serve" => {
                let addr = it.next_if(|n| n.contains(':'));
                serve = Some(addr.map_or(crate::live_http::DEFAULT_ADDR.to_owned(), Clone::clone));
            }
            f if !f.starts_with("--") && dir.is_none() => dir = Some(f),
            _ => return Err(usage.into()),
        }
    }
    let dir = dir.ok_or(usage)?;
    if let Some(addr) = serve {
        let s = crate::live_http::Server::start(PathBuf::from(dir), &addr)
            .map_err(|e| format!("{addr}: {e}"))?;
        eprintln!("live: serving {dir} on http://{}", s.addr);
        s.wait();
        return Ok(String::new());
    }
    let rows = load(Path::new(dir), all)?;
    Ok(if as_json { json(&rows) } else { table(&rows) })
}
