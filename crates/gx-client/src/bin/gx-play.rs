//! `gx-play`: plays one seat of a hosted game from the terminal (17).
//!
//! ```text
//! gx-play --connect 127.0.0.1:7341 --game g1 --seat 0 --token <token>
//! ```
//!
//! The board and the numbered options are printed at each decision; type
//! a number (several, separated by spaces, for a declaration), `r` to
//! redraw from a full resync, or `q` to leave.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::ExitCode;

use gx_client::term::Client;
use gx_server::wire;

fn args() -> Result<(String, String, u8, String), String> {
    let (mut addr, mut game, mut seat, mut token) = (
        "127.0.0.1:7341".to_string(),
        "g1".to_string(),
        0u8,
        String::new(),
    );
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let v = it.next().ok_or(format!("{k} needs a value"))?;
        match k.as_str() {
            "--connect" => addr = v,
            "--game" => game = v,
            "--seat" => seat = v.parse().map_err(|e| format!("--seat: {e}"))?,
            "--token" => token = v,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok((addr, game, seat, token))
}

/// Prompts until the person gives an answer, `r` or `q`; the line to send.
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
            "r" => return Ok(Some(wire::bare("resync"))),
            t => match c.read_answer(t) {
                Ok(a) => return Ok(Some(wire::answer(&a))),
                Err(e) => println!("{e}"),
            },
        }
    }
}

fn run() -> Result<(), String> {
    let (addr, game, seat, token) = args()?;
    let mut w = TcpStream::connect(&addr).map_err(|e| format!("connect {addr}: {e}"))?;
    let _ = w.set_nodelay(true);
    let r = BufReader::new(w.try_clone().map_err(|e| e.to_string())?);
    writeln!(w, "{}", wire::hello(&game, seat, &token)).map_err(|e| e.to_string())?;
    let mut c = Client::new(seat);
    for line in r.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let v = wire::read(&line)?;
        match wire::kind(&v) {
            "welcome" => println!("joined game {game} as seat {seat}"),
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
                    Some(out) => writeln!(w, "{out}").map_err(|e| e.to_string())?,
                    None => {
                        let _ = writeln!(w, "{}", wire::bare("bye"));
                        return Ok(());
                    }
                }
            }
            "refused" => {
                println!(
                    "refused: {}",
                    v.get("reason").and_then(wire::Value::str).unwrap_or("?")
                );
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
