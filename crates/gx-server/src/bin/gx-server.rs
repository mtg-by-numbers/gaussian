//! `gx-server`: hosts one four-seat game of the bench's real cards over TCP
//! (17). Seats are `human`, `fixed` or `random`; each human seat's token is
//! printed once, with the client command that joins it.
//!
//! ```text
//! gx-server [--listen 127.0.0.1:7341] [--seats human,fixed,fixed,random]
//!           [--seed N] [--autopay] [--game g1]
//! ```
//!
//! Without `--seed` the seed is drawn from the system's random source and
//! printed; the export after the game carries it.
//!
//! The process exits when the game is over and no person is connected.

gx_alloc::install!();

use std::io::Read;
use std::net::TcpListener;
use std::process::ExitCode;
use std::sync::Arc;

use gx_server::bot::Policy;
use gx_server::host::Host;
use gx_server::net::{self, Shared};
use gx_server::session::{N, Session, State};

struct Args {
    listen: String,
    seats: Vec<String>,
    seed: Option<u64>,
    autopay: bool,
    game: String,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        listen: "127.0.0.1:7341".into(),
        seats: "human,fixed,fixed,fixed"
            .split(',')
            .map(String::from)
            .collect(),
        seed: None,
        autopay: false,
        game: "g1".into(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut val = || it.next().ok_or(format!("{k} needs a value"));
        match k.as_str() {
            "--listen" => a.listen = val()?,
            "--seats" => a.seats = val()?.split(',').map(String::from).collect(),
            "--seed" => a.seed = Some(val()?.parse().map_err(|e| format!("--seed: {e}"))?),
            "--game" => a.game = val()?,
            "--autopay" => a.autopay = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if a.seats.len() != N {
        return Err(format!("--seats names {N} seats"));
    }
    Ok(a)
}

/// A seat token: 16 bytes from the system's random source, as hex. Tokens
/// authenticate a connection; they never reach the game, so its
/// determinism is untouched.
fn token() -> Result<String, String> {
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|e| format!("token: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn run() -> Result<(), String> {
    let a = args()?;
    let seed = match a.seed {
        Some(s) => s,
        None => gx_server::real::fresh_seed()?,
    };
    let Some((book, names, setup)) = gx_server::real::bench_game(seed, a.autopay)? else {
        return Err(gx_front_absent());
    };
    let session = Session::new(book, names, setup)?;
    let tokens: [String; N] = [token()?, token()?, token()?, token()?];
    let listener = TcpListener::bind(&a.listen).map_err(|e| format!("bind {}: {e}", a.listen))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let mut host = Host::default();
    let gi = host.add(&a.game, session, tokens.clone());
    let shared = Shared::new(host);
    println!(
        "gx-server: listening on {addr}, game {}, seed {seed}",
        a.game
    );
    let mut humans = Vec::new();
    for (s, kind) in a.seats.iter().enumerate() {
        let seat = s as u8;
        if kind == "human" {
            println!(
                "seat {s}: gx-play --connect {addr} --game {} --seat {s} --token {}",
                a.game, tokens[s]
            );
            humans.push(seat);
        } else {
            let p =
                Policy::named(kind, seed, seat).ok_or(format!("seat {s}: unknown kind {kind}"))?;
            net::spawn_bot(&shared, gi, seat, p);
        }
    }
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve(listener, s));
    let mut h = shared.lock();
    loop {
        let g = h.games.get(gi);
        let idle = g.is_none_or(|g| humans.iter().all(|&x| !g.joined[usize::from(x)]));
        let over = g.is_none_or(|g| !matches!(g.session.state(), State::Posed(_)));
        if over && idle {
            println!("gx-server: game over");
            return Ok(());
        }
        h = shared.wait(h);
    }
}

fn gx_front_absent() -> String {
    "the card release is absent: put it in .cards/oracle-grammar/ at the workspace root".into()
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gx-server: {e}");
            ExitCode::FAILURE
        }
    }
}
