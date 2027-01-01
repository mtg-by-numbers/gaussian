//! `gx-server`: hosts four-seat games of the real-card program over TCP
//! (17, 18 phase 1). Seats are `human`, `fixed` or `random`; each human
//! seat's token is printed once, with the client command that joins it.
//!
//! ```text
//! gx-server [--listen 127.0.0.1:7341] [--seats human,fixed,fixed,random]
//!           [--seed N] [--autopay] [--game g1]
//!           [--lobby] [--records DIR] [--no-sync] [--games N] [--commander]
//! ```
//!
//! Without `--seed` the seed is drawn from the system's random source and
//! printed; the export after the game carries it.
//!
//! `--lobby`: no game is made at start; clients create tables (`create`)
//! and submit decks, and the process runs until it is stopped. `--records
//! DIR`: every table's game is recorded there (setup, answers, leaves) and
//! an unfinished game is resumed by replay at start or at its next `hello`.
//! Without `--lobby` the process exits when its game is over and no person
//! is connected.
//!
//! `--commander`: the four Commander decks of `gx-bench::real_cmdr`, one
//! commander each, at 40 life (CR 903.6, 903.7), instead of the 20-life
//! bench decks. A lobby's bot seats still hold their decks without a
//! commander (the lobby seats bots in `host`).

gx_alloc::install!(root);

use std::net::TcpListener;
use std::process::ExitCode;
use std::sync::Arc;

use gx_server::bot::Policy;
use gx_server::host::{Caps, Host};
use gx_server::net::{self, Shared};
use gx_server::session::{N, Session};

struct Args {
    listen: String,
    seats: Vec<String>,
    seed: Option<u64>,
    autopay: bool,
    game: String,
    lobby: bool,
    commander: bool,
    records: Option<std::path::PathBuf>,
    sync: bool,
    games: usize,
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
        lobby: false,
        commander: false,
        records: None,
        sync: true,
        games: gx_server::host::Caps::DEFAULT.games,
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
            "--lobby" => a.lobby = true,
            "--commander" => a.commander = true,
            "--records" => a.records = Some(val()?.into()),
            "--no-sync" => a.sync = false,
            "--games" => a.games = val()?.parse().map_err(|e| format!("--games: {e}"))?,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if a.seats.len() != N {
        return Err(format!("--seats names {N} seats"));
    }
    for (s, kind) in a.seats.iter().enumerate() {
        if let Some(why) = gx_server::table::refusal(kind) {
            return Err(format!("seat {s}: {why}"));
        }
    }
    gx_server::table::check_autopay(&a.seats, a.autopay)?;
    Ok(a)
}

fn token() -> Result<String, String> {
    gx_server::table::random_hex()
}

fn run() -> Result<(), String> {
    let a = args()?;
    let fresh = gx_server::real::fresh_seed;
    let (seed, mask) = match a.seed {
        Some(s) => (s, 0),
        None => (fresh()?, fresh()?),
    };
    let (book, names, lobby, mut setup) = if a.commander {
        let Some(r) = gx_server::real::commander()? else {
            return Err(gx_front_absent());
        };
        let mut setup = gx_server::real::commander_setup(r, seed);
        setup.autopay = a.autopay;
        let lobby = gx_server::real::commander_lobby(r, a.records.clone(), a.sync);
        (&r.book, r.names.clone(), lobby, setup)
    } else {
        let Some(real) = gx_server::real::program()? else {
            return Err(gx_front_absent());
        };
        let setup = gx_server::real::setup(real, seed, a.autopay);
        let lobby = gx_server::real::lobby(real, a.records.clone(), a.sync);
        (&real.book, real.names.clone(), lobby, setup)
    };
    setup.mask = mask;
    let caps = Caps {
        games: a.games,
        ..Caps::DEFAULT
    };
    let mut host = Host::with_lobby(lobby, caps);
    if let Some(dir) = &a.records {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for id in gx_server::record::unfinished(dir)? {
            match host.resume(&id) {
                Ok(_) => println!("gx-server: resumed game {id}"),
                Err(e) => println!("gx-server: game {id} held: {e}"),
            }
        }
    }
    let listener = TcpListener::bind(&a.listen).map_err(|e| format!("bind {}: {e}", a.listen))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    if a.lobby {
        let shared = Shared::new(host);
        net::start_bots(&shared);
        println!("gx-server: listening on {addr}, lobby");
        net::serve(listener, shared);
        return Ok(());
    }
    let session = Session::new(book, names, setup)?;
    let tokens: [String; N] = [token()?, token()?, token()?, token()?];
    let gi = host.add(&a.game, session, tokens.clone());
    let shared = Shared::new(host);
    net::start_bots(&shared);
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
        let g = h.games.get(&gi);
        let idle = g.is_none_or(|g| humans.iter().all(|&x| !g.joined[usize::from(x)]));
        let over = g.is_none_or(|g| g.over());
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
