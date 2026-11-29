//! `gx-web`: one four-seat game of the bench's real cards, seat 0 played
//! from the reference engine's browser client and the other seats by bots
//! (17, "Adapter to the reference web client").
//!
//! ```text
//! gx-web --web DIR [--listen 127.0.0.1:7342] [--seed N] [--bots fixed]
//!        [--no-autopay] [--game g1] [--demo]
//! ```
//!
//! Without `--seed` the game's seed is drawn from the system's random
//! source (W6-4), and the bot seats' seed from a second draw; the game's
//! seed is printed for the host and sent to the client only once the game
//! is over.
//!
//! `--demo` seats the invented-card table of `gx_web::demo` instead of the
//! real cards (counters, an Aura, X, ordered triggers); it needs no card
//! release.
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
use gx_view::ce::part::Program;
use gx_web::http::Limits;
use gx_web::serve::{self, Shared};
use gx_web::table::{Config, Seeds, Table};

struct Args {
    listen: String,
    web: Option<PathBuf>,
    seed: Option<u64>,
    bots: String,
    autopay: bool,
    game: String,
    demo: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        listen: "127.0.0.1:7342".into(),
        web: None,
        seed: None,
        bots: "fixed".into(),
        autopay: true,
        game: "g1".into(),
        demo: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut val = || it.next().ok_or(format!("{k} needs a value"));
        match k.as_str() {
            "--listen" => a.listen = val()?,
            "--web" => a.web = Some(PathBuf::from(val()?)),
            "--seed" => a.seed = Some(val()?.parse().map_err(|e| format!("--seed: {e}"))?),
            "--bots" => a.bots = val()?,
            "--game" => a.game = val()?,
            "--no-autopay" => a.autopay = false,
            "--demo" => a.demo = true,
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
    let seeds = gx_web::table::Seeds::draw(a.seed, gx_server::real::fresh_seed)?;
    if a.demo {
        let (prog, names, setup) = gx_web::demo::game(seeds.game, a.autopay)?;
        return seat(&a, seeds, Session::new(prog, names, setup)?);
    }
    let Some((book, names, setup)) = gx_server::real::bench_game(seeds.game, a.autopay)? else {
        return Err(
            "the card release is absent: put it in .cards/oracle-grammar/ at the workspace root"
                .into(),
        );
    };
    seat(&a, seeds, Session::new(book, names, setup)?)
}

/// Seats `session` and serves it until the process ends.
fn seat<P: Program + Send + 'static>(
    a: &Args,
    seeds: Seeds,
    session: Session<P>,
) -> Result<(), String> {
    let cfg = Config {
        id: a.game.clone(),
        human: 0,
        token: token()?,
        policy: a.bots.clone(),
        seed: seeds.game,
        bot_seed: seeds.bots,
        autopay: a.autopay,
    };
    let join = format!("/t/{}?seat=0&token={}", a.game, cfg.token);
    let table = Table::new(session, cfg)?;
    let listener = TcpListener::bind(&a.listen).map_err(|e| format!("bind {}: {e}", a.listen))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    // The seed is the host's to know (a dispute, a replay); no client is
    // sent it before the game is over.
    println!(
        "gx-web: listening on {addr}, game {}, seed {}",
        a.game, seeds.game
    );
    println!("seat 0: http://{addr}{join}");
    serve::serve(
        listener,
        Shared::new(table, a.web.clone(), Limits::default()),
    );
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
