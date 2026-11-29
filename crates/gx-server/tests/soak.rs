//! Soak (18, phase 1): many short bot games created over a real socket by
//! eight concurrent clients against a host capped at eight games. Every
//! game is played to its end, recorded and freed; the cap is never passed;
//! afterwards the host holds no game, every bot thread has ended and every
//! connection is closed (the host's and the transport's own counters).
//! Skips, saying so, without the card release.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use gx_bench::real::RealBook;
use gx_server::host::{Caps, Host};
use gx_server::net::{self, Shared};
use gx_server::record;
use gx_server::wire;

type P = &'static RealBook;

const CLIENTS: usize = 8;
const PER_CLIENT: usize = 3;
const CAP: usize = 8;

/// One `create` of four bot seats; `Err` with the reason when refused.
fn create(addr: SocketAddr, k: usize) -> Result<String, String> {
    let mut w = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    let mut r = BufReader::new(w.try_clone().map_err(|e| e.to_string())?);
    let seats = if k.is_multiple_of(2) {
        r#"["fixed","random","fixed","random"]"#
    } else {
        r#"["random","random","fixed","fixed"]"#
    };
    writeln!(
        w,
        "{{\"t\":\"create\",\"v\":1,\"format\":2,\"seats\":{seats}}}"
    )
    .map_err(|e| e.to_string())?;
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    let v = wire::read(line.trim_end())?;
    match wire::kind(&v) {
        "created" => Ok(v
            .get("game")
            .and_then(wire::Value::str)
            .unwrap_or("")
            .into()),
        _ => Err(v
            .get("reason")
            .and_then(wire::Value::str)
            .unwrap_or("")
            .into()),
    }
}

/// Waits on the host's change signal (at most 50 ms a wait, 900 waits:
/// 45 s) until `f`.
fn wait(shared: &Shared<P>, f: impl Fn(&Host<P>) -> bool) {
    // Bounded by waits that time out (50 ms each, 900 of them), not by
    // a clock: every handled line also wakes this wait.
    let mut h = shared.lock();
    let mut idle = 0;
    while !f(&h) {
        assert!(idle < 900, "timed out");
        let (g, t) = shared
            .changed
            .wait_timeout(h, Duration::from_millis(50))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        h = g;
        idle += usize::from(t.timed_out());
    }
}

#[test]
fn many_bot_games_at_once_leak_nothing() {
    let Some(r) = gx_server::real::program().unwrap_or_else(|e| panic!("{e}")) else {
        println!("soak: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let dir = base.join(format!("gx-soak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let caps = Caps {
        games: CAP,
        ..Caps::DEFAULT
    };
    let mut lobby = gx_server::real::lobby(r, Some(dir.clone()), false);
    // A fixed seed: the games, and so the answer count, are the same each run.
    lobby.seed = Box::new(|| Ok(42));
    let shared = Shared::new(Host::with_lobby(lobby, caps));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve(listener, s));

    let peak = Arc::new(AtomicUsize::new(0));
    let full = Arc::new(AtomicUsize::new(0));
    let clients: Vec<_> = (0..CLIENTS)
        .map(|c| {
            let (sh, peak, full) = (Arc::clone(&shared), Arc::clone(&peak), Arc::clone(&full));
            std::thread::spawn(move || {
                let mut ids = Vec::new();
                for i in 0..PER_CLIENT {
                    loop {
                        match create(addr, c * PER_CLIENT + i) {
                            Ok(id) => break ids.push(id),
                            Err(e) if e == "server full: games" => {
                                full.fetch_add(1, Ordering::SeqCst);
                                wait(&sh, |h| h.games.len() < CAP);
                            }
                            Err(e) => panic!("create: {e}"),
                        }
                    }
                    peak.fetch_max(sh.lock().games.len(), Ordering::SeqCst);
                }
                ids
            })
        })
        .collect();
    let ids: Vec<String> = clients
        .into_iter()
        .flat_map(|c| c.join().unwrap_or_else(|_| panic!("a client failed")))
        .collect();
    wait(&shared, |h| h.games.is_empty());
    for n in 0.. {
        if shared.bots.load(Ordering::SeqCst) + shared.conns.load(Ordering::SeqCst) == 0 {
            break;
        }
        assert!(n < 900, "threads still running");
        let h = shared.lock();
        drop(shared.changed.wait_timeout(h, Duration::from_millis(20)));
    }
    let mut decisions = 0;
    for id in &ids {
        let l = record::load(&record::path(&dir, id)).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(l.over.is_some(), "{id} was played to its end");
        decisions += l.rows.len();
    }
    println!(
        "soak: {} games, {decisions} answers, peak {} held (cap {CAP}), {} creates refused as full",
        ids.len(),
        peak.load(Ordering::SeqCst),
        full.load(Ordering::SeqCst),
    );
    assert_eq!(ids.len(), CLIENTS * PER_CLIENT);
    assert!(peak.load(Ordering::SeqCst) <= CAP);
    assert!(record::unfinished(&dir).unwrap_or_default().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
