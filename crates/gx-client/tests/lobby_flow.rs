//! The terminal client's table flow against a lobby server (18, phase 1;
//! 17 "Client messages"): `create_line` makes a table, `deck_line` of a
//! deck list is checked and taken, the game starts, and the concede key's
//! line makes the seat leave (CR 104.3a): it is asked nothing after, and a
//! second concession is refused. A bad seat kind or deck line is caught
//! before anything is sent. Skips, saying so, without the card release.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use gx_client::term;
use gx_server::host::{Caps, Host};
use gx_server::net::{self, Shared};
use gx_server::wire::{self, Value};

struct Conn {
    w: TcpStream,
    r: BufReader<TcpStream>,
}

impl Conn {
    fn open(addr: std::net::SocketAddr) -> Self {
        let w = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
        let _ = w.set_read_timeout(Some(Duration::from_secs(20)));
        let r = BufReader::new(w.try_clone().unwrap_or_else(|e| panic!("{e}")));
        Self { w, r }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.w, "{line}").unwrap_or_else(|e| panic!("{e}"));
    }

    fn until(&mut self, t: &str) -> Value {
        loop {
            let mut s = String::new();
            let n = self.r.read_line(&mut s).unwrap_or(0);
            assert!(n > 0, "closed before {t}");
            let v = wire::read(s.trim_end()).unwrap_or_else(|e| panic!("{e}: {s}"));
            assert_ne!(wire::kind(&v), "refused", "{s}");
            if wire::kind(&v) == t {
                return v;
            }
        }
    }
}

#[test]
fn create_a_table_send_a_deck_play_and_concede() {
    assert!(term::create_line(0, "human,robot,fixed,fixed", false).is_err());
    assert!(term::deck_line("0 Some Card").is_err());
    let Some(r) = gx_server::real::program().unwrap_or_else(|e| panic!("{e}")) else {
        println!("lobby_flow: SKIP: the card release is absent");
        return;
    };
    let lobby = gx_server::real::lobby(r, None, false);
    let names = lobby.names.clone();
    let deck: Vec<u16> = lobby.bot_decks.first().cloned().unwrap_or_default();
    let shared = Shared::new(Host::with_lobby(lobby, Caps::DEFAULT));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    std::thread::spawn(move || net::serve(listener, shared));

    let mut c = Conn::open(addr);
    c.send(
        &term::create_line(2, "human, fixed, fixed, fixed", true).unwrap_or_else(|e| panic!("{e}")),
    );
    let created = c.until("created");
    let game = created
        .get("game")
        .and_then(Value::str)
        .unwrap_or("")
        .to_owned();
    let token = created
        .get("tokens")
        .and_then(Value::arr)
        .and_then(|t| t.first())
        .and_then(Value::str)
        .unwrap_or("")
        .to_owned();

    // The deck list as a person writes it: `N name` lines, a comment.
    let mut list = String::from("# the bench's first deck\n");
    let mut counts: Vec<(u16, u32)> = Vec::new();
    for &id in &deck {
        match counts.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.1 += 1,
            None => counts.push((id, 1)),
        }
    }
    for (id, n) in counts {
        let name = names.get(usize::from(id) - 1).cloned().unwrap_or_default();
        list.push_str(&format!("{n} {name}\n"));
    }
    let mut a = Conn::open(addr);
    a.send(&wire::hello(&game, 0, &token));
    let t = a.until("table");
    assert!(
        term::table_text(&t).starts_with("table, format 2: 0: human"),
        "{}",
        term::table_text(&t)
    );
    a.send(&term::deck_line(&list).unwrap_or_else(|e| panic!("{e}")));
    let d = a.until("decision");
    assert_eq!(wire::int(&d, "answerer"), Some(0));
    a.send(&wire::bare("concede"));
    a.send(&wire::bare("concede"));
    loop {
        let mut s = String::new();
        assert!(a.r.read_line(&mut s).unwrap_or(0) > 0, "closed");
        let v = wire::read(s.trim_end()).unwrap_or_else(|e| panic!("{e}"));
        if wire::kind(&v) == "decision" {
            assert_ne!(wire::int(&v, "answerer"), Some(0), "a left seat is asked");
        }
        if wire::kind(&v) == "refused" {
            let why = v.get("reason").and_then(Value::str).unwrap_or("");
            assert!(why.contains("left") || why.contains("over"), "{why}");
            break;
        }
    }
}
