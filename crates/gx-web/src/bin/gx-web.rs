//! `gx-web`: one four-seat game of the bench's real cards, seat 0 played
//! from the reference engine's browser client and the other seats by bots
//! (17, "Adapter to the reference web client").
//!
//! ```text
//! gx-web --web DIR [--listen 127.0.0.1:7342] [--seed 3] [--bots fixed]
//!        [--no-autopay] [--game g1]
//! ```
//!
//! `DIR` holds the client's built files (its `index.html` and `assets/`);
//! they are served as they are and never kept in this repository. The join
//! URL, with the seat's token, is printed once.

gx_alloc::install!();

use std::io::Read;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;

use gx_server::session::Session;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{Config, Table};

struct Args {
    listen: String,
    web: Option<PathBuf>,
    seed: u64,
    bots: String,
    autopay: bool,
    game: String,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        listen: "127.0.0.1:7342".into(),
        web: None,
        seed: gx_server::real::SEED,
        bots: "fixed".into(),
        autopay: true,
        game: "g1".into(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut val = || it.next().ok_or(format!("{k} needs a value"));
        match k.as_str() {
            "--listen" => a.listen = val()?,
            "--web" => a.web = Some(PathBuf::from(val()?)),
            "--seed" => a.seed = val()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--bots" => a.bots = val()?,
            "--game" => a.game = val()?,
            "--no-autopay" => a.autopay = false,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(a)
}

/// The seat token: 16 bytes from the system's random source, as hex. It
/// never reaches game state.
fn token() -> Result<String, String> {
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|e| format!("token: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn run() -> Result<(), String> {
    let a = args()?;
    if let Some(w) = a.web.as_ref().filter(|w| !w.join("index.html").is_file()) {
        return Err(format!("--web {}: no index.html there", w.display()));
    }
    let Some((book, names, setup)) = gx_server::real::bench_game(a.seed, a.autopay)? else {
        return Err(
            "the card release is absent: put it in .cards/oracle-grammar/ at the workspace root"
                .into(),
        );
    };
    let session = Session::new(book, names, setup)?;
    let cfg = Config {
        id: a.game.clone(),
        human: 0,
        token: token()?,
        policy: a.bots.clone(),
        seed: a.seed,
        autopay: a.autopay,
    };
    let join = format!("/t/{}?seat=0&token={}", a.game, cfg.token);
    let table = Table::new(session, cfg)?;
    let listener = TcpListener::bind(&a.listen).map_err(|e| format!("bind {}: {e}", a.listen))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    println!("gx-web: listening on {addr}, game {}", a.game);
    println!("seat 0: http://{addr}{join}");
    serve::serve(listener, Shared::new(table, a.web, Limits::default()));
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gx-web: {e}");
            ExitCode::FAILURE
        }
    }
}
