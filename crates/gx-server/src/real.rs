//! `gx-server::real`: the bench's real-card game as a session setup: the
//! program and four decks `gx-bench::real` builds from the pinned release,
//! at 20 life, format row 0, the driver's seed.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_bench::real::{self, Missing, RealBook};

use crate::session::Setup;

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
    };
    Ok(Some((r.book, r.names, setup)))
}
