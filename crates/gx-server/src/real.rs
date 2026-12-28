//! `gx-server::real`: the bench's real-card games as session setups: the
//! program and four decks `gx-bench::real` builds from the pinned release,
//! at 20 life, format row 0, the driver's seed (the classic table); and the
//! four Commander decks of `gx-bench::real_cmdr`, one commander per seat, at
//! the Commander row's starting life (CR 903.6, 903.7).
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use gx_bench::real::{self, Missing, Real};
use gx_bench::real_cmdr;

/// The real-card program and the Commander decks, for callers that reach
/// them through the server (the web site).
pub use gx_bench::real::RealBook;
pub use gx_bench::real_cmdr::RealCmdr;

use crate::record::Pins;
use crate::session::{N, Setup};
use crate::table::{self, Lobby};

/// The bench driver's seed (`gx-bench::real_game`).
pub const SEED: u64 = 3;

/// A game seed from the system's random source, drawn once when a game is
/// created (W5-13): a constant default would let any client replay the deal
/// and every shuffle offline. The seed is in the setup, so the export (sent
/// only after the game) still replays the game exactly.
pub fn fresh_seed() -> Result<u64, String> {
    use std::io::Read;
    let mut b = [0u8; 8];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|e| format!("seed: {e}"))?;
    Ok(u64::from_le_bytes(b))
}

/// The real-card program, its card names and the bench game's setup;
/// `Ok(None)` when the release is absent.
pub fn bench_game(
    seed: u64,
    autopay: bool,
) -> Result<Option<(RealBook, Vec<String>, Setup)>, String> {
    let r = match real::load() {
        Ok(r) => r,
        Err(Missing::Absent) => return Ok(None),
        Err(Missing::Broken(e)) => return Err(e),
    };
    let setup = Setup {
        decks: r.decks.to_vec(),
        commanders: vec![Vec::new(); 4],
        life: 20,
        format: 0,
        seed,
        autopay,
        ..Default::default()
    };
    Ok(Some((r.book, r.names, setup)))
}

/// The real-card program, loaded once per process and kept for its life
/// (every session of the process reads it); `Ok(None)` when the release is
/// absent.
pub fn program() -> Result<Option<&'static Real>, String> {
    static ONCE: OnceLock<&'static Real> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(r) = ONCE.get() {
        return Ok(Some(r));
    }
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = ONCE.get() {
        return Ok(Some(r));
    }
    let r = match real::load() {
        Ok(r) => r,
        Err(Missing::Absent) => return Ok(None),
        Err(Missing::Broken(e)) => return Err(e),
    };
    Ok(Some(ONCE.get_or_init(|| Box::leak(Box::new(r)))))
}

/// The bench game's setup over `r`: its four decks, 20 life, format row 0.
pub fn setup(r: &Real, seed: u64, autopay: bool) -> Setup {
    Setup {
        decks: r.decks.to_vec(),
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay,
        ..Default::default()
    }
}

/// A lobby over `r`: its program, names and deck facts; the bench decks
/// for bot seats; seeds and tokens from the system's random source.
pub fn lobby(r: &'static Real, records: Option<PathBuf>, sync: bool) -> Lobby<&'static RealBook> {
    Lobby {
        make: Box::new(move || &r.book),
        names: r.names.clone(),
        ids: Lobby::<&RealBook>::index(&r.names),
        facts: r.facts.clone(),
        bot_decks: r.decks.to_vec(),
        bot_commanders: Vec::new(),
        records,
        sync,
        pins: Pins::current(&r.names),
        seed: Box::new(fresh_seed),
        token: Box::new(table::random_hex),
    }
}

/// The four Commander decks and their program, loaded once per process and
/// kept for its life; `Ok(None)` when the release is absent.
pub fn commander() -> Result<Option<&'static RealCmdr>, String> {
    static ONCE: OnceLock<&'static RealCmdr> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(r) = ONCE.get() {
        return Ok(Some(r));
    }
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = ONCE.get() {
        return Ok(Some(r));
    }
    let r = match real_cmdr::load() {
        Ok(r) => r,
        Err(Missing::Absent) => return Ok(None),
        Err(Missing::Broken(e)) => return Err(e),
    };
    Ok(Some(ONCE.get_or_init(|| Box::leak(Box::new(r)))))
}

/// A Commander game over `r` (CR 903): its four decks (the 99 each), one
/// commander per seat, life from `commander::starting_life(0, N)` (40, CR
/// 903.7), format row 0 (Commander), automatic payment on.
pub fn commander_setup(r: &RealCmdr, seed: u64) -> Setup {
    Setup {
        decks: r.decks.to_vec(),
        commanders: r.commanders.iter().map(|&c| vec![c]).collect(),
        life: gx_core::control::commander::starting_life(0, N).unwrap_or(40),
        format: 0,
        seed,
        autopay: true,
        ..Default::default()
    }
}

/// A lobby over the Commander program `r`: its names and deck facts, and
/// the Commander decks for bot seats.
pub fn commander_lobby(
    r: &'static RealCmdr,
    records: Option<PathBuf>,
    sync: bool,
) -> Lobby<&'static RealBook> {
    Lobby {
        make: Box::new(move || &r.book),
        names: r.names.clone(),
        ids: Lobby::<&RealBook>::index(&r.names),
        facts: r.facts.clone(),
        bot_decks: r.decks.to_vec(),
        bot_commanders: r.commanders.iter().map(|&c| vec![c]).collect(),
        records,
        sync,
        pins: Pins::current(&r.names),
        seed: Box::new(fresh_seed),
        token: Box::new(table::random_hex),
    }
}
