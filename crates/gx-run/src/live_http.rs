//! `live --serve`: one read-only HTTP endpoint per machine over the
//! `<out>.live.json` files under a directory (issue #4359, PR 3). No game
//! process opens a port; this one process reads their files.
//!
//! - `GET /runs`: the rows of `live --json`, each with `alive` and `progressing`.
//! - `GET /metrics`: the same as Prometheus text.
//! - `GET /healthz`: `ok` while this server answers, with the counts.
//!
//! Two questions stay apart. **Alive**: the run's process exists (or the run
//! is `done`). **Progressing**: alive and its time since the last transition
//! is not flagged ([`crate::live_query::FACTOR`]). A run that is alive and not
//! progressing is reported, in `/runs` and `/metrics`; nothing here kills or
//! restarts it, and `/healthz` stays 200 for it (a probe on it must not
//! restart a slow game). A file that has not been rewritten for [`STALE_MS`]
//! while its process lives is reported as `stale` (the writer thread is the
//! thing that stopped).
//!
//! The files carry wall times and nothing here is an input to a result file.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::live_query::{Row, load, row_json};

/// The default address: this machine only.
pub const DEFAULT_ADDR: &str = "127.0.0.1:9477";
/// A live process whose file is older than this has a stopped writer.
pub const STALE_MS: u64 = 60_000;

/// A row with the two questions answered apart.
pub struct Status {
    pub row: Row,
    /// The process exists (or the run finished).
    pub alive: bool,
    /// Alive, and not flagged as far over its run's longest decision.
    pub progressing: bool,
    /// Milliseconds since the file was last written.
    pub file_age_ms: u64,
    pub stale: bool,
}

/// Every worker under `dir`, finished runs included, the slowest first.
pub fn statuses(dir: &Path) -> Result<Vec<Status>, String> {
    Ok(load(dir, true)?
        .into_iter()
        .map(|row| {
            let age = std::fs::metadata(&row.file)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .map_or(0, |d| d.as_millis() as u64);
            let run = row.state == "run";
            Status {
                alive: row.state != "dead",
                progressing: run && !row.flagged && age <= STALE_MS,
                stale: run && age > STALE_MS,
                file_age_ms: age,
                row,
            }
        })
        .collect())
}

fn runs_json(ss: &[Status]) -> String {
    let items: Vec<String> = ss
        .iter()
        .map(|s| {
            format!(
                "{{\"alive\":{},\"progressing\":{},\"stale\":{},\"file_age_ms\":{},\"row\":{}}}",
                s.alive,
                s.progressing,
                s.stale,
                s.file_age_ms,
                row_json(&s.row)
            )
        })
        .collect();
    format!("[{}]\n", items.join(",\n"))
}

fn label(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn metrics(ss: &[Status]) -> String {
    let mut o = String::new();
    let fam = |o: &mut String, name: &str, help: &str, f: &dyn Fn(&Status) -> Option<f64>| {
        o.push_str(&format!("# HELP {name} {help}\n# TYPE {name} gauge\n"));
        for s in ss {
            if let Some(v) = f(s) {
                let r = &s.row;
                o.push_str(&format!(
                    "{name}{{file=\"{}\",tool=\"{}\",pid=\"{}\",worker=\"{}\",state=\"{}\"}} {v}\n",
                    label(&r.file),
                    label(&r.tool),
                    r.pid,
                    r.worker,
                    r.state
                ));
            }
        }
    };
    let b = |x: bool| Some(f64::from(u8::from(x)));
    fam(
        &mut o,
        "gx_run_alive",
        "1 while the run's process exists or the run finished",
        &|s| b(s.alive),
    );
    fam(
        &mut o,
        "gx_run_progressing",
        "1 while alive and not far over the run's longest decision",
        &|s| b(s.progressing),
    );
    fam(
        &mut o,
        "gx_run_stale",
        "1 when the process lives and its file stopped being rewritten",
        &|s| b(s.stale),
    );
    fam(
        &mut o,
        "gx_run_file_age_seconds",
        "seconds since the file was written",
        &|s| Some(s.file_age_ms as f64 / 1e3),
    );
    fam(
        &mut o,
        "gx_run_since_transition_seconds",
        "seconds since the last applied answer",
        &|s| s.row.since_ms.map(|m| m as f64 / 1e3),
    );
    fam(
        &mut o,
        "gx_run_games_done",
        "games finished in the run",
        &|s| Some(s.row.games_done as f64),
    );
    fam(&mut o, "gx_run_games_total", "games in the run", &|s| {
        Some(s.row.games_total as f64)
    });
    fam(
        &mut o,
        "gx_run_decisions",
        "decisions so far in the current game",
        &|s| Some(s.row.decisions as f64),
    );
    fam(
        &mut o,
        "gx_run_think_seconds",
        "bot thinking time over the seats",
        &|s| Some(s.row.think_ms as f64 / 1e3),
    );
    fam(
        &mut o,
        "gx_run_engine_seconds",
        "engine time over the seats",
        &|s| Some(s.row.engine_ms as f64 / 1e3),
    );
    o
}

/// The answer to one request line: status, content type, body.
pub fn respond(dir: &Path, request_line: &str) -> (u16, &'static str, String) {
    let mut it = request_line.split_whitespace();
    let (method, target) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
    if method != "GET" {
        return (405, "text/plain", "read-only: GET only\n".into());
    }
    let path = target.split('?').next().unwrap_or("");
    let ss = match statuses(dir) {
        Ok(s) => s,
        Err(e) => return (500, "text/plain", format!("{e}\n")),
    };
    match path {
        "/runs" => (200, "application/json", runs_json(&ss)),
        "/metrics" => (200, "text/plain; version=0.0.4", metrics(&ss)),
        "/healthz" => {
            let n = |f: &dyn Fn(&Status) -> bool| ss.iter().filter(|s| f(s)).count();
            let body = format!(
                "ok workers={} alive={} progressing={} dead={}\n",
                ss.len(),
                n(&|s| s.alive && s.row.state == "run"),
                n(&|s| s.progressing),
                n(&|s| !s.alive)
            );
            (200, "text/plain", body)
        }
        _ => (
            404,
            "text/plain",
            "not found: /runs /metrics /healthz\n".into(),
        ),
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    }
}

fn serve_one(dir: &Path, stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    if BufReader::new(&stream).take_line(&mut line).is_err() {
        return;
    }
    let (code, ctype, body) = respond(dir, &line);
    let head = format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reason(code),
        body.len()
    );
    let mut s = stream;
    let _ = s
        .write_all(head.as_bytes())
        .and_then(|()| s.write_all(body.as_bytes()));
}

/// Reads the request line only (the headers are never used), bounded.
trait TakeLine {
    fn take_line(&mut self, out: &mut String) -> std::io::Result<usize>;
}

impl<R: BufRead> TakeLine for R {
    fn take_line(&mut self, out: &mut String) -> std::io::Result<usize> {
        use std::io::Read;
        let mut limited = self.by_ref().take(4096);
        limited.read_line(out)
    }
}

/// A running server; dropping it stops the thread.
pub struct Server {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Binds `addr` (port 0 picks one) and serves `dir` on a thread.
    pub fn start(dir: PathBuf, addr: &str) -> std::io::Result<Server> {
        let listener = TcpListener::bind(addr)?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    break;
                }
                if let Ok(s) = stream {
                    serve_one(&dir, s);
                }
            }
        });
        Ok(Server {
            addr,
            stop,
            thread: Some(thread),
        })
    }

    /// Serves until the process ends.
    pub fn wait(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
