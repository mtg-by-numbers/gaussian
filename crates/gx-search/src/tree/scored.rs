//! `gx-search::tree::scored`: what one net read at a wide decision gives, kept
//! for the prior and the leaf ([`CandOrder::Net`](crate::sim::CandOrder)).
//!
//! The read that picks the candidates scores every listed code. It is the
//! only net `eval` of the point: the candidates' logits become their shares
//! ([`Held::scores`]), and, where the searching seat decides and the leaf
//! reads the net, the value heads come from the same `eval` ([`Held::heads`]).
//! The read is made only when there are more distinct moves than the limit
//! ([`wider`]): a list made long by mana abilities or by codes of one key has
//! nothing to cut.
//!
//! Design: [candidate order](../../../../docs/search-bot.md).

use crate::determinise::St;
use crate::eval::NETS;
use crate::sim::{MAX_CANDIDATES, SEATS};

use super::key::{Cand, EdgeKey, key, unsearched};
use super::pay::Ask;

/// The net's value heads at a point, by relative seat.
pub type Heads = [[i64; SEATS]; NETS];

/// The policy logit of each candidate's code, held from the read that chose
/// the candidates, by code index (a candidate dropped or drawn after the read
/// is looked up, never read by place).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    n: u8,
    code: [u16; MAX_CANDIDATES],
    logit: [i32; MAX_CANDIDATES],
    /// The value heads of the same `eval`, when the leaf may read them.
    pub heads: Option<Heads>,
}

impl Held {
    /// The logits of `cands` taken from `logits` (one per listed code);
    /// `None` when a candidate's code has no row.
    pub fn of(cands: &[Cand], logits: &[i32], heads: Option<Heads>) -> Option<Held> {
        let mut h = Held {
            n: 0,
            code: [0; MAX_CANDIDATES],
            logit: [0; MAX_CANDIDATES],
            heads,
        };
        for (c, slot) in cands.iter().zip(0..MAX_CANDIDATES) {
            h.code[slot] = c.code;
            h.logit[slot] = *logits.get(usize::from(c.code))?;
            h.n += 1;
        }
        Some(h)
    }

    /// The logit of each of `cands`, in order; `None` when one was not scored.
    pub fn scores(&self, cands: &[Cand]) -> Option<[i32; MAX_CANDIDATES]> {
        let mut logit = [0; MAX_CANDIDATES];
        for (l, c) in logit.iter_mut().zip(cands) {
            let at = self.code[..usize::from(self.n)]
                .iter()
                .position(|&x| x == c.code)?;
            *l = self.logit[at];
        }
        Some(logit)
    }
}

/// Whether the list of `ask` holds more distinct moves than its cap: more
/// distinct keys, mana abilities not counted, than candidates. At most `cap`
/// and the order of the other candidates cannot change which are kept.
pub fn wider(g: &St, ask: &Ask<'_>) -> bool {
    let cap = ask.cap.clamp(1, MAX_CANDIDATES);
    let mut seen = [EdgeKey(0); MAX_CANDIDATES];
    let mut n = 0;
    for &c in ask.codes.iter().filter(|&&c| !unsearched(c)) {
        let k = key(g, ask.dec, ask.searching, c, ask.edge_state).0;
        if !seen[..n].contains(&k) {
            if n == cap {
                return true;
            }
            seen[n] = k;
            n += 1;
        }
    }
    false
}
