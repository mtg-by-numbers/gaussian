//! `gx-play`: plays one seat of a hosted game from the terminal (17).
//!
//! ```text
//! gx-play --connect 127.0.0.1:7341 --game g1 --seat 0 --token <token>
//! gx-play --connect 127.0.0.1:7341 --create human,random,random,random
//!         [--format 0] [--autopay] --deck my-deck.txt
//! ```
//!
//! `--create` asks a lobby server (`gx-server --lobby`) for a new table,
//! prints its id and every seat's token, and joins its first human seat.
//! `--deck FILE` sends the seat's deck while the table waits for decks (one
//! card per line, `N name` or `name`; `commander: name`); the server
//! checks it and names the first failure.
//!
//! The board and the numbered options are printed at each decision; type
//! a number (several, separated by spaces, for a declaration), `r` to
//! redraw from a full resync, `c` to concede (CR 104.3a: the seat leaves
//! the game, which goes on without it), or `q` to disconnect.

gx_alloc::install!(root);

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::ExitCode;

use gx_client::term::{self, Client};
use gx_server::wire;

/// The command line.
#[derive(Default)]
struct Args {
    addr: String,
    game: String,
    seat: u8,
    token: String,
    create: Option<String>,
    format: u8,
    autopay: bool,
    deck: Option<String>,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        addr: "127.0.0.1:7341".into(),
        game: "g1".into(),
        ..Args::default()
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        if k == "--autopay" {
            a.autopay = true;
            continue;
        }
        let v = it.next().ok_or(format!("{k} needs a value"))?;
        match k.as_str() {
            "--connect" => a.addr = v,
            "--game" => a.game = v,
            "--seat" => a.seat = v.parse().map_err(|e| format!("--seat: {e}"))?,
            "--token" => a.token = v,
            "--create" => a.create = Some(v),
            "--format" => a.format = v.parse().map_err(|e| format!("--format: {e}"))?,
            "--deck" => {
                let text = std::fs::read_to_string(&v).map_err(|e| format!("--deck {v}: {e}"))?;
                a.deck = Some(term::deck_line(&text)?);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(a)
}

/// Creates a table on a lobby server; sets the game and the first human
/// seat with its token.
fn create(a: &mut Args, seats: &str) -> Result<(), String> {
    let line = term::create_line(a.format, seats, a.autopay)?;
    let mut w = TcpStream::connect(&a.addr).map_err(|e| format!("connect {}: {e}", a.addr))?;
    writeln!(w, "{line}").map_err(|e| e.to_string())?;
    let mut back = String::new();
    BufReader::new(w)
        .read_line(&mut back)
        .map_err(|e| e.to_string())?;
    let v = wire::read(back.trim_end())?;
    if wire::kind(&v) != "created" {
        let why = v.get("reason").and_then(wire::Value::str).unwrap_or("?");
        return Err(format!("create refused: {why}"));
    }
    a.game = v
        .get("game")
        .and_then(wire::Value::str)
        .unwrap_or("")
        .into();
    println!("created game {}", a.game);
    let tokens = v
        .get("tokens")
        .and_then(wire::Value::arr)
        .unwrap_or_default();
    let mut mine = None;
    for (i, t) in tokens.iter().enumerate() {
        let t = t.str().unwrap_or("");
        if !t.is_empty() {
            println!("seat {i}: token {t}");
            mine = mine.or(u8::try_from(i).ok().map(|i| (i, t.to_owned())));
        }
    }
    let (seat, token) = mine.ok_or("the table has no human seat")?;
    (a.seat, a.token) = (seat, token);
    Ok(())
}

/// Prompts until the person gives an answer, `r`, `c` or `q`; the line to
/// send.
fn prompt(c: &Client) -> Result<Option<String>, String> {
    let stdin = std::io::stdin();
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut s = String::new();
        if stdin.lock().read_line(&mut s).map_err(|e| e.to_string())? == 0 {
            return Ok(None);
        }
        match s.trim() {
            "q" => return Ok(None),
            "c" => return Ok(Some(wire::bare("concede"))),
            "r" => return Ok(Some(wire::bare("resync"))),
            t => match c.read_answer(t) {
                Ok(a) => return Ok(Some(wire::answer(&a))),
                Err(e) => println!("{e}"),
            },
        }
    }
}

fn run() -> Result<(), String> {
    let mut a = args()?;
    if let Some(seats) = a.create.clone() {
        create(&mut a, &seats)?;
    }
    let (addr, game, seat, token) = (&a.addr, &a.game, a.seat, &a.token);
    let mut deck = a.deck.clone();
    let mut w = TcpStream::connect(addr).map_err(|e| format!("connect {addr}: {e}"))?;
    let _ = w.set_nodelay(true);
    let r = BufReader::new(w.try_clone().map_err(|e| e.to_string())?);
    writeln!(w, "{}", wire::hello(game, seat, token)).map_err(|e| e.to_string())?;
    let mut c = Client::new(seat);
    for line in r.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let v = wire::read(&line)?;
        match wire::kind(&v) {
            "welcome" => println!("joined game {game} as seat {seat}"),
            "table" => {
                println!("{}", term::table_text(&v));
                let mine = v
                    .get("seats")
                    .and_then(wire::Value::arr)
                    .and_then(|s| s.get(usize::from(seat)))
                    .and_then(|s| s.get("deck"));
                if mine != Some(&wire::Value::Bool(true)) {
                    match deck.take() {
                        Some(d) => writeln!(w, "{d}").map_err(|e| e.to_string())?,
                        None => println!("the table waits for this seat's deck: give --deck FILE"),
                    }
                }
            }
            "update" => c.take_update(&v),
            "view" => {
                c.learn(&v);
                if let Some(view) = v.get("view") {
                    c.board(view).iter().for_each(|l| println!("{l}"));
                }
            }
            "decision" => {
                c.learn(&v);
                if let Some(view) = v.get("view") {
                    println!();
                    c.board(view).iter().for_each(|l| println!("{l}"));
                }
                c.options(&v).iter().for_each(|l| println!("{l}"));
                c.ask = Some(v);
                match prompt(&c)? {
                    Some(out) if out.contains("\"concede\"") => {
                        writeln!(w, "{out}").map_err(|e| e.to_string())?;
                        println!("seat {seat} conceded");
                        let _ = writeln!(w, "{}", wire::bare("bye"));
                        return Ok(());
                    }
                    Some(out) => writeln!(w, "{out}").map_err(|e| e.to_string())?,
                    None => {
                        let _ = writeln!(w, "{}", wire::bare("bye"));
                        return Ok(());
                    }
                }
            }
            "refused" => {
                let why = v.get("reason").and_then(wire::Value::str).unwrap_or("?");
                if c.ask.is_none() {
                    // A hello or a deck refused before the game: nothing to answer.
                    return Err(format!("refused: {why}"));
                }
                println!("refused: {why}");
                if let Some(ask) = c.ask.clone() {
                    c.options(&ask).iter().for_each(|l| println!("{l}"));
                    if let Some(out) = prompt(&c)? {
                        writeln!(w, "{out}").map_err(|e| e.to_string())?;
                    }
                }
            }
            "over" => {
                println!(
                    "game over after {} turns: winners {:#06b}, life {:?}",
                    wire::int(&v, "turns").unwrap_or(0),
                    wire::int(&v, "winners").unwrap_or(0),
                    v.get("life")
                        .and_then(wire::Value::arr)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(wire::Value::int)
                        .collect::<Vec<_>>()
                );
                let _ = writeln!(w, "{}", wire::bare("bye"));
                return Ok(());
            }
            _ => {}
        }
    }
    Err("the server closed the connection".into())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gx-play: {e}");
            ExitCode::FAILURE
        }
    }
}
