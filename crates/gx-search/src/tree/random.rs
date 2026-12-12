//! `gx-search::tree::random`: one root candidate drawn from the moves the
//! limit cuts (`Config::cand_random`, design: docs/search-bot.md).
//!
//! A root with more distinct moves than `limit` keeps the first `limit` by
//! the candidate order, so a move the cut leaves out is never tried and a
//! net trained on the games never sees it searched. With the key on, the last
//! slot holds one move drawn uniformly from those the cut left out, by key (a
//! move that many codes share counts once). The base answer is the first
//! candidate and stays; a root that fits in `limit` is left alone.
//!
//! The draw is a function of the decision seed and the root's codes alone,
//! made once in the root's point before any simulation, so every simulation
//! and world searches the same candidates.

use gx_policy::seed::{self, tag};

use crate::sim::CODES;

use super::key::{Cands, EdgeKey, key, unsearched};
use super::pay::Ask;

/// Replaces the last of `rc`'s candidates, when the cap kept `cap` of them
/// and the cut left out moves, by one of those moves drawn from `seed`.
/// `skip` names the code indices that may not be drawn (moves the repeat
/// guard bans). Returns the replaced slot, `None` when nothing changed.
pub fn draw(
    g: &crate::determinise::St,
    ask: &Ask<'_>,
    rc: &mut Cands,
    seed: u64,
    skip: impl Fn(u16) -> bool,
) -> Option<u8> {
    let last = usize::from(rc.n).checked_sub(1)?;
    if last == 0 || last + 1 != ask.cap || rc.as_slice().iter().any(|c| c.variant.is_some()) {
        return None;
    }
    let (dec, searching, edge_state) = (ask.dec, ask.searching, ask.edge_state);
    // The distinct left-out keys, each with the first code that has it.
    let mut seen = [(EdgeKey(0), 0u16); CODES];
    let mut n = 0;
    for (i, &c) in ask.codes.iter().enumerate().take(CODES) {
        if unsearched(c) || skip(i as u16) {
            continue;
        }
        let k = key(g, dec, searching, c, edge_state).0;
        if rc.keys().any(|x| x == k) || seen[..n].iter().any(|e| e.0 == k) {
            continue;
        }
        seen[n] = (k, i as u16);
        n += 1;
    }
    if n == 0 {
        return None;
    }
    let h = seed::child(seed, tag::CAND_RANDOM);
    let (k, code) = seen[((u64::from((h >> 32) as u32) * n as u64) >> 32) as usize];
    rc.c[last].key = k;
    rc.c[last].code = code;
    Some(last as u8)
}
