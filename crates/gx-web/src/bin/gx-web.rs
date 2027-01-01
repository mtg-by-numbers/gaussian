//! `gx-web`: one four-seat Commander game of real cards, seat 0 played
//! from the reference engine's browser client and the other seats by bots
//! (17, "Adapter to the reference web client"). The decks are
//! `gx-bench::real_cmdr`'s four, one commander each, at 40 life (CR 903.6,
//! 903.7); `POST /api/table` starts a new game, optionally with the
//! person's own deck for seat 0.
//!
//! ```text
//! gx-web --web DIR [--listen 127.0.0.1:7342] [--seed N] [--bots fixed]
//!        [--no-autopay] [--game g1] [--demo | --classic]
//!        [--data DIR] [--tables N] [--art DIR] [--host NAME]...
//! ```
//!
//! The Commander server also runs the lobby at `/` (21-web-client.md):
//! decks from the card release, card facts from the card data set named by
//! `GX_CARDDB` (none when unset: the lobby says so), saved decks kept under
//! `--data DIR` or `GX_DATA` (not kept when neither is given), at most
//! `--tables N` lobby tables (8 by default) besides the pre-made one, and
//! art only from a local directory the operator names with `--art DIR`.
//! A state-changing request is taken when its `Host` is `localhost`, a
//! loopback or private-network address, or a name given with the repeatable
//! `--host NAME` (the name a gateway serves, without a port; compared
//! ignoring case): `gx-web --host play.example --host www.play.example`.
//!
//! Without `--seed` the game's seed is drawn from the system's random
//! source (W6-4), and the bot seats' seed from a second draw; the game's
//! seed is printed for the host and sent to the client only once the game
//! is over. A table made later by `POST /api/table` draws its own seeds.
//!
//! `--classic` seats the 20-life bench decks without commanders (the
//! table the bench compares against).
//!
//! `--demo` seats the invented-card table of `gx_web::demo` instead of the
//! real cards (counters, an Aura, X, ordered triggers); it needs no card
//! release.
//!
//! `DIR` holds the client's built files (its `index.html` and `assets/`);
//! they are served as they are and never kept in this repository. The join
//! URL, with the seat's token, is printed once.

use std::io::Read;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;

use gx_server::session::Session;
use gx_view::ce::part::Program;
use gx_web::carddb::CardDb;
use gx_web::http::Limits;
use gx_web::lobby::Lobby;
use gx_web::pool::Pool;
use gx_web::serve::Creator;
use gx_web::serve::{self, Maker, Shared};
use gx_web::table::{Config, Seeds, Table};

struct Args {
    listen: String,
    web: Option<PathBuf>,
    seed: Option<u64>,
    bots: String,
    autopay: bool,
    game: String,
    demo: bool,
    classic: bool,
    data: Option<PathBuf>,
    tables: usize,
    art: Option<PathBuf>,
    hosts: Vec<String>,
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
        classic: false,
        data: std::env::var_os("GX_DATA").map(PathBuf::from),
        tables: serve::TABLES,
        art: None,
        hosts: Vec::new(),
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
            "--classic" => a.classic = true,
            "--data" => a.data = Some(PathBuf::from(val()?)),
            "--tables" => {
                a.tables = val()?.parse().map_err(|e| format!("--tables: {e}"))?;
            }
            "--art" => a.art = Some(PathBuf::from(val()?)),
            "--host" => a.hosts.push(val()?),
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
    let seeds = Seeds::draw(a.seed, gx_server::real::fresh_seed)?;
    let absent =
        || "the card release is absent: put it in .cards/oracle-grammar/ at the workspace root";
    if a.demo {
        let (prog, names, mut setup) = gx_web::demo::game(seeds.game, a.autopay)?;
        setup.mask = seeds.mask;
        return seat(&a, seeds, Session::new(prog, names, setup)?, None, |_| {});
    }
    if a.classic {
        let bench = gx_server::real::bench_game(seeds.game, a.autopay)?;
        let Some((book, names, mut setup)) = bench else {
            return Err(absent().into());
        };
        setup.mask = seeds.mask;
        return seat(&a, seeds, Session::new(book, names, setup)?, None, |_| {});
    }
    let Some(r) = gx_server::real::commander()? else {
        return Err(absent().into());
    };
    let tok = token()?;
    let session = gx_web::table::commander_session(r, seeds, a.autopay, None)?;
    let maker =
        gx_web::table::commander_maker(r, config(&a, seeds, &tok), gx_server::real::fresh_seed);
    let db = CardDb::from_env();
    if db.is_none() {
        println!("gx-web: card details unavailable (GX_CARDDB unset or without public/cards)");
    }
    if a.data.is_none() {
        println!("gx-web: saved decks are not kept (no --data or GX_DATA)");
    }
    let lobby = Lobby::open(db, a.data.clone(), a.art.clone());
    let lobby = match Pool::get()? {
        Some(pool) => {
            let make = gx_web::table::lobby_creator(
                pool,
                config(&a, seeds, &tok),
                gx_server::real::fresh_seed,
                gx_server::table::random_hex,
            );
            Some((lobby, make, a.tables))
        }
        None => None,
    };
    serve_on(
        &a,
        seeds,
        session,
        Some(maker),
        tok,
        lobby,
        Shared::enable_past,
    )
}

fn config(a: &Args, seeds: Seeds, token: &str) -> Config {
    Config {
        id: a.game.clone(),
        human: 0,
        token: token.to_owned(),
        policy: a.bots.clone(),
        seed: seeds.game,
        bot_seed: seeds.bots,
        autopay: a.autopay,
    }
}

/// Seats `session` and serves it until the process ends.
fn seat<P: Program + Send + 'static>(
    a: &Args,
    seeds: Seeds,
    session: Session<P>,
    maker: Option<Maker<P>>,
    past: fn(&Shared<P>),
) -> Result<(), String> {
    serve_on(a, seeds, session, maker, token()?, None, past)
}

fn serve_on<P: Program + Send + 'static>(
    a: &Args,
    seeds: Seeds,
    session: Session<P>,
    maker: Option<Maker<P>>,
    tok: String,
    lobby: Option<(Lobby, Creator<P>, usize)>,
    past: fn(&Shared<P>),
) -> Result<(), String> {
    let has_lobby = lobby.is_some();
    let cfg = config(a, seeds, &tok);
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
    if has_lobby {
        println!("lobby: http://{addr}/");
    }
    // The names live as long as the process: set once, read by every request.
    let hosts: &'static [String] = Box::leak(a.hosts.clone().into_boxed_slice());
    let limits = Limits {
        hosts,
        ..Limits::default()
    };
    let shared = Shared::with_lobby(table, a.web.clone(), limits, maker, lobby);
    past(&shared);
    serve::serve(listener, shared);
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
