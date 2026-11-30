//! A table keeps only the stream frames some open stream still needs: with
//! no stream open the frames held stay within one slice of the bots' play
//! however long the game runs, and a stream opened mid-game still starts
//! from its primer and then follows. Every table is `--demo`'s invented
//! cards: no card release needed.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use gx_front::json::{self, Value};
use gx_scenario::run::engine::ScenarioProgram;
use gx_server::session::Session;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{Config, Table};

const TOKEN: &str = "frames-token-0";

fn table(seed: u64) -> Table<ScenarioProgram> {
    let (prog, names, setup) = gx_web::demo::game(seed, true).unwrap_or_else(|e| panic!("{e}"));
    let session = Session::new(prog, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let cfg = Config {
        id: "g1".into(),
        human: 0,
        token: TOKEN.into(),
        policy: "random".into(),
        seed,
        bot_seed: seed ^ 0x5eed,
        autopay: true,
    };
    Table::new(session, cfg).unwrap_or_else(|e| panic!("{e}"))
}

/// Answers the human seat's pending decision with option 0 and lets the
/// bots play to the next one, as the intent route does. `false` once the
/// game is over.
fn step(sh: &Arc<Shared<ScenarioProgram>>) -> bool {
    let seq = {
        let hub = sh.lock();
        let Some(p) = hub.table().pending().map(str::to_owned) else {
            return false;
        };
        let v = json::parse(p.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
        v.get("seq").and_then(Value::int).unwrap_or(0)
    };
    sh.lock()
        .table_mut()
        .answer(seq, 0, &[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    serve::bots(sh, "g1");
    true
}

/// With no stream open the table holds no frame once the bots' slice is
/// done, while the count of frames made keeps growing.
#[test]
fn frames_held_stay_bounded_with_no_stream_open() {
    let sh = Shared::new(table(9), None, Limits::default());
    assert_eq!(sh.lock().table().frames_held(), 0, "the first frames too");
    let mut rounds = 0;
    while rounds < 5000 && step(&sh) {
        rounds += 1;
        assert_eq!(sh.lock().table().frames_held(), 0, "round {rounds}");
    }
    let made = sh.lock().table().frame_count();
    assert!(
        rounds > 1000 && made > 10_000,
        "{rounds} rounds, {made} frames"
    );
}

fn connect(addr: SocketAddr) -> TcpStream {
    let s = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    s
}

/// Reads a stream until `want` has been seen.
fn read_until(s: &mut TcpStream, want: &str) -> String {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    while !String::from_utf8_lossy(&out).contains(want) {
        let n = s.read(&mut buf).unwrap_or_else(|e| panic!("{e}"));
        assert!(n > 0, "closed before {want}");
        out.extend_from_slice(buf.get(..n).unwrap_or_default());
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A stream opened after many frames were dropped starts from its primer,
/// then follows; the table keeps frames only from that stream's cursor on,
/// and drops them again when the stream is gone.
#[test]
fn a_stream_opened_mid_game_gets_its_primer_then_follows() {
    let lim = Limits {
        ping: Duration::from_millis(20),
        unfocused_pings: u32::MAX,
        idle_pings: u32::MAX,
        ..Limits::default()
    };
    let sh = Shared::new(table(9), None, lim);
    for _ in 0..200 {
        assert!(step(&sh));
    }
    let before = sh.lock().table().frame_count();
    assert!(before > 500, "{before}");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s2 = Arc::clone(&sh);
    std::thread::spawn(move || serve::serve(listener, s2));

    let mut s = connect(addr);
    let req = format!("GET /api/stream?token={TOKEN} HTTP/1.1\r\nHost: t\r\n\r\n");
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let hello = read_until(&mut s, "event: hello");
    let session = hello
        .split("\"session\":\"")
        .nth(1)
        .and_then(|x| x.split('"').next())
        .unwrap_or_else(|| panic!("{hello}"))
        .to_owned();
    let body = format!(r#"{{"session":"{session}","table":"g1","mode":"focus"}}"#);
    let mut sub = connect(addr);
    let req = format!(
        "POST /api/subscribe HTTP/1.1\r\nHost: t\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    sub.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = read_until(&mut sub, "{}");
    let first = read_until(&mut s, "event: snapshot");
    assert!(first.contains("event: match_start"), "{first:.200}");

    // The stream holds the table's frames from its cursor on, and gets them.
    assert!(step(&sh));
    let more = read_until(&mut s, "event: decision");
    assert!(more.contains("event: event"), "{more:.200}");
    {
        let hub = sh.lock();
        let t = hub.table();
        assert!(t.frames_held() <= t.frame_count() - before);
    }

    // Once it is gone the next slice drops them again.
    drop((s, sub));
    let (_tx, rx) = std::sync::mpsc::channel::<()>();
    for _ in 0..1000 {
        if sh.streams() == 0 {
            break;
        }
        let _ = rx.recv_timeout(Duration::from_millis(10));
    }
    assert!(step(&sh));
    assert_eq!(sh.lock().table().frames_held(), 0);
}
