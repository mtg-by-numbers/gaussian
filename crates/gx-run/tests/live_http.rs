//! `live --serve`: the read-only endpoint over `<out>.live.json` files
//! (issue #4359, PR 3). Port 0; alive and progressing kept apart.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;

use gx_run::live_http::Server;
use gx_run::live_query::parse;

fn doc(pid: u64, done: bool, since: u64) -> String {
    format!(
        "{{\"schema\":1,\"tool\":\"pair\",\"pid\":{pid},\"done\":{done},\"command\":[\"pair\"],\
\"games_done\":3,\"games_total\":9,\"workers\":[{{\"in_game\":true,\"seed\":42,\"rotation\":1,\"turn\":4,\
\"step\":\"main1\",\"decisions\":80,\"cap\":5000,\"since_transition_ms\":{since},\
\"seat_time\":[{{\"seat\":0,\"think_ms\":900,\"engine_ms\":100,\"decisions\":40,\"longest_ms\":2000}}]}}]}}"
    )
}

fn get(srv: &Server, req: &str) -> (String, String) {
    let mut s = TcpStream::connect(srv.addr).expect("connect");
    s.write_all(req.as_bytes()).expect("write");
    let mut out = String::new();
    s.read_to_string(&mut out).expect("read");
    let (h, b) = out.split_once("\r\n\r\n").expect("response");
    (h.lines().next().unwrap_or("").to_owned(), b.to_owned())
}

fn fixture(name: &str) -> PathBuf {
    let dir = PathBuf::from(format!("target/live-http-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let me = u64::from(std::process::id());
    std::fs::write(dir.join("ok.live.json"), doc(me, false, 500)).expect("ok");
    std::fs::write(dir.join("stuck.live.json"), doc(me, false, 600_000)).expect("stuck");
    std::fs::write(dir.join("dead.live.json"), doc(4_000_000_000, false, 600_000)).expect("dead");
    dir
}

#[test]
fn a_stuck_run_is_alive_but_not_progressing_and_healthz_stays_ok() {
    let dir = fixture("runs");
    let srv = Server::start(dir.clone(), "127.0.0.1:0").expect("bind");
    assert!(srv.addr.ip().is_loopback());
    let (status, body) = get(&srv, "GET /runs HTTP/1.1\r\n\r\n");
    assert!(status.contains("200"), "{status}");
    let j = parse(&body).expect("json");
    let gx_run::live_query::J::Arr(items) = j else { panic!("array") };
    assert_eq!(items.len(), 3);
    // Slowest first: stuck and dead (600s), then ok.
    let flags: Vec<(bool, bool)> = items
        .iter()
        .map(|i| {
            let t = format!("{i:?}");
            (t.contains("\"alive\", Bool(true)"), t.contains("\"progressing\", Bool(true)"))
        })
        .collect();
    assert_eq!(flags.iter().filter(|f| **f == (true, false)).count(), 1, "stuck: {flags:?}");
    assert_eq!(flags.iter().filter(|f| **f == (false, false)).count(), 1, "dead: {flags:?}");
    assert_eq!(flags.iter().filter(|f| **f == (true, true)).count(), 1, "ok: {flags:?}");
    // A stuck run does not fail the probe: report, never restart.
    let (status, body) = get(&srv, "GET /healthz HTTP/1.1\r\n\r\n");
    assert!(status.contains("200"), "{status}");
    assert!(body.contains("alive=2 progressing=1 dead=1"), "{body}");
    drop(srv);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn metrics_are_prometheus_text_and_other_requests_are_refused() {
    let dir = fixture("metrics");
    let srv = Server::start(dir.clone(), "127.0.0.1:0").expect("bind");
    let (status, body) = get(&srv, "GET /metrics HTTP/1.1\r\n\r\n");
    assert!(status.contains("200"), "{status}");
    assert!(body.contains("# TYPE gx_run_progressing gauge"), "{body}");
    assert!(body.contains("gx_run_since_transition_seconds{") && body.contains("} 600"), "{body}");
    assert!(get(&srv, "GET /nope HTTP/1.1\r\n\r\n").0.contains("404"));
    assert!(get(&srv, "POST /runs HTTP/1.1\r\n\r\n").0.contains("405"));
    drop(srv);
    std::fs::remove_dir_all(&dir).ok();
}
