//! Pool peaks of a run (`[run] peaks = true`): after every answered decision
//! each store pool, `derived` region and the control stack is read, and the
//! highest use is kept with the order, seed and decision it came from. The
//! peak is "at a decision", not inside a transition: Scratch rows (solver
//! arcs, the enters projection, walk-made entries) live only inside one and
//! are not read here. Printed as one table on stderr.

use std::fmt::Write as _;

use gx_bench::transition::n4::RealWorld;
use gx_state::store::n4::Store;
use gx_view::derive::Buffer;
use gx_view::{ce, chars, repl_index, trig_index};

use super::pools::pools;

/// One pool's size and highest use, and where the highest use came from.
struct Peak {
    name: &'static str,
    size: usize,
    peak: usize,
    at: (usize, u64, u64),
}

/// Pool peaks over every game of a run.
#[derive(Default)]
pub struct Peaks {
    rows: Vec<Peak>,
    games: u32,
    /// The order and seed of the game being played.
    game: (usize, u64),
}

/// The 32-byte (or `row`-byte) rows of `region` up to the last non-zero one.
fn high(region: &[u8], row: usize) -> (usize, usize) {
    let used = region
        .chunks(row)
        .rposition(|c| c.iter().any(|&b| b != 0))
        .map_or(0, |i| i + 1);
    (used, region.len() / row)
}

/// Every pool as `(name, size, in use)`: the store's, then `derived`'s and the control stack.
fn read(w: &RealWorld) -> Vec<(&'static str, usize, usize)> {
    let g: &Store = w.store();
    let (_, d) = w.position();
    let mut v: Vec<_> = pools(g).iter().map(|p| (p.name, p.size, p.live)).collect();
    let pool = &g.lki_spill_pool;
    v.push((
        "lki spill entries",
        g.lki_spill.len(),
        usize::from(pool.used),
    ));
    v.push((
        "lki spill (high mark)",
        g.lki_spill.len(),
        usize::from(pool.high),
    ));
    if let Ok(t) = trig_index::read(d) {
        v.push((
            "trigger index entries",
            t.capacity(),
            t.live().iter().map(|w| w.count_ones() as usize).sum(),
        ));
    }
    v.push((
        "replacement index entries",
        repl_index::read(d).map_or(0, |r| r.capacity()),
        repl_index::live_entries(d) as usize,
    ));
    v.push((
        "chars spill (high mark)",
        d.chars_spill.len() / 16,
        usize::from(chars::granted_high_water(&d.chars_spill)),
    ));
    v.push(("ce entries", d.ce_entries.len() / 32, ce::count(&d.view())));
    let (used, size) = high(&d.ce_members, 32);
    v.push(("ce member sets (high mark)", size, used));
    let (used, size) = high(&d.cast_cand, 32);
    v.push(("cast candidates (high mark)", size, used));
    let c = &g.control;
    v.push(("control depth", g.frames.len() / 6, c.depth as usize));
    v.push(("control bytes", g.frames.len(), c.used as usize));
    v
}

impl Peaks {
    /// The next game is `order`'s at `seed`.
    pub fn game(&mut self, order: usize, seed: u64) {
        self.game = (order, seed);
    }

    /// The game ended.
    pub fn end(&mut self) {
        self.games += 1;
    }

    /// After a decision was answered in `w`.
    pub fn sample(&mut self, w: &RealWorld) {
        let at = (self.game.0, self.game.1, w.stats.decisions);
        for (i, (name, size, now)) in read(w).into_iter().enumerate() {
            match self.rows.get_mut(i) {
                Some(p) if now > p.peak => {
                    p.peak = now;
                    p.at = at;
                }
                Some(_) => {}
                None => self.rows.push(Peak {
                    name,
                    size,
                    peak: now,
                    at,
                }),
            }
        }
    }

    /// The table: pool, size, peak, percent of size, and the order, seed and decision of the peak.
    pub fn table(&self) -> String {
        let mut o = format!(
            "pool peaks over {} games, read after each answered decision (not inside a transition)\n\
             pool\tsize\tpeak\tpercent\torder\tseed\tdecision\n",
            self.games
        );
        for p in &self.rows {
            let pct = 100.0 * p.peak as f64 / p.size.max(1) as f64;
            let _ = writeln!(
                o,
                "{}\t{}\t{}\t{pct:.1}\t{}\t{}\t{}",
                p.name, p.size, p.peak, p.at.0, p.at.1, p.at.2
            );
        }
        o
    }
}
