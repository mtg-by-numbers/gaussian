//! A four-seat game of the bench's real-card decks played to the end over
//! TCP by four bot clients, each reading only its own JSON lines, gives the
//! in-process driver's result: the same winners, life totals, decisions and
//! turns (17; `gx-bench::real_game`). Skips, saying so, when the card
//! release is absent.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use gx_server::bot::Policy;
use gx_server::host::Host;
use gx_server::net::{self, Shared};
use gx_server::session::{N, Session};
use gx_server::wire;

/// One bot client: joins, answers every decision with the fixed policy,
/// returns the `over` line and the bytes it received, or why it stopped.
fn client(addr: std::net::SocketAddr, seat: u8) -> Result<(String, usize), String> {
    let mut w = TcpStream::connect(addr).map_err(|e| format!("seat {seat}: {e}"))?;
    let _ = w.set_nodelay(true);
    let r = BufReader::new(w.try_clone().map_err(|e| format!("seat {seat}: {e}"))?);
    writeln!(w, "{}", wire::hello("g1", seat, &format!("token-{seat}")))
        .map_err(|e| format!("seat {seat}: {e}"))?;
    let mut bot = Policy::fixed();
    let mut bytes = 0;
    for line in r.lines() {
        let line = line.map_err(|e| format!("seat {seat}: {e}"))?;
        bytes += line.len() + 1;
        let v = wire::read(&line).map_err(|e| format!("seat {seat}: {e}"))?;
        match wire::kind(&v) {
            "decision" => {
                let ask = wire::read_ask(&v).map_err(|e| format!("seat {seat}: {e}"))?;
                writeln!(w, "{}", wire::answer(&bot.choose(&ask)))
                    .map_err(|e| format!("seat {seat}: {e}"))?;
            }
            "refused" => return Err(format!("seat {seat} refused: {line}")),
            "over" => {
                let _ = writeln!(w, "{}", wire::bare("bye"));
                return Ok((line, bytes));
            }
            _ => {}
        }
    }
    Err(format!(
        "seat {seat}: connection closed before the game ended"
    ))
}

#[test]
fn four_bot_clients_over_tcp_match_the_driver() {
    let Some((book, names, setup)) =
        gx_server::real::bench_game(gx_server::real::SEED, false).unwrap_or_else(|e| panic!("{e}"))
    else {
        println!("tcp_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let Some((want, _)) =
        gx_bench::transition::n4::real_play(10_000).unwrap_or_else(|e| panic!("{e:?}"))
    else {
        return;
    };
    let session = Session::new(book, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let mut host = Host::default();
    let tokens: [String; N] = core::array::from_fn(|i| format!("token-{i}"));
    let k = host.add("g1", session, tokens);
    let shared = Shared::new(host);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve(listener, s));
    let clients: Vec<_> = (0..N as u8)
        .map(|seat| std::thread::spawn(move || client(addr, seat)))
        .collect();
    let results: Vec<Result<(String, usize), String>> = clients
        .into_iter()
        .map(|c| {
            c.join()
                .unwrap_or_else(|e| Err(format!("a client thread panicked: {e:?}")))
        })
        .collect();
    if let Some(e) = results.iter().find_map(|r| r.as_ref().err()) {
        // The server's own reason, so the next flake carries its evidence.
        let (why, over, joined) = {
            let h = shared.lock();
            let g = h.games.get(&k);
            (
                h.closed(k).cloned(),
                g.is_some_and(gx_server::host::Game::over),
                g.map(|g| g.joined),
            )
        };
        panic!("{e}; the server's reason is {why:?} (game over: {over}, joined: {joined:?})");
    }
    let results: Vec<(String, usize)> = results.into_iter().filter_map(Result::ok).collect();
    let over = wire::read(&results[0].0).unwrap_or_else(|e| panic!("{e}"));
    let life: Vec<i64> = over
        .get("life")
        .and_then(wire::Value::arr)
        .unwrap_or_default()
        .iter()
        .filter_map(wire::Value::int)
        .collect();
    println!(
        "tcp_game: winners={:?} life={life:?} turns={:?} bytes_per_seat={:?}",
        wire::int(&over, "winners"),
        wire::int(&over, "turns"),
        results.iter().map(|r| r.1).collect::<Vec<_>>()
    );
    assert!(want.over, "the driver's game ends");
    // The number of the message is each seat's own (17-wire-protocol.md); all else is the same.
    let result = |line: &str| {
        let n = wire::read(line).ok().and_then(|v| wire::int(&v, "seq"));
        line.replacen(&format!("\"seq\":{},", n.unwrap_or(-1)), "", 1)
    };
    assert!(
        !result(&results[0].0).contains("\"seq\""),
        "the number is taken off"
    );
    assert!(
        results.iter().all(|r| result(&r.0) == result(&results[0].0)),
        "every seat is sent the same result"
    );
    assert_eq!(wire::int(&over, "winners"), Some(i64::from(want.winners)));
    assert_eq!(
        life,
        want.life.iter().map(|&l| i64::from(l)).collect::<Vec<_>>()
    );
    assert_eq!(wire::int(&over, "decisions"), None, "nobody is told how many were asked");
    assert_eq!(wire::int(&over, "turns"), Some(i64::from(want.turns)));
}
