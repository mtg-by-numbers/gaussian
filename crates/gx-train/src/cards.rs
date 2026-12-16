//! The card tables of `mlp/2` in training: which row each object and option
//! of a sample has, the rows added to a layer's sums, and their gradients.
//!
//! Design: the net contract's `mlp/2` row; module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The rows are `gx_infer::mlp::dims`'s own, so training and inference hash
//! one way. A table starts at zero and a row moves only when a sample names
//! it: a row never trained on is zero in the exported net, and adds nothing.
//!
//! A table is most of a net's parameters and a sample touches a few dozen of
//! its rows, so a shard clears and reduces only the rows its samples name
//! ([`Touched`]). An untouched row's gradient is zero either way: the sums
//! are the same bits as over the whole vector.

use crate::Error;
use crate::input::Input;
use crate::param::Params;
use gx_infer::mlp::Dims;
use gx_infer::mlp::dims::{card_row, option_row};
use gx_simd::Level;
use gx_simd::f32 as k;
use std::ops::Range;

/// The objects' table, by its place after the dense layers.
pub const CARDS: usize = 0;
/// The options' table.
pub const OPTS: usize = 1;

/// The row of table `t` each object ([`CARDS`]) or option ([`OPTS`]) of `x`
/// has, in order; nothing for a net without that table.
pub fn rows<'a>(d: &Dims, t: usize, x: &'a Input) -> impl Iterator<Item = Option<usize>> + 'a {
    let (n, _) = d.tables()[t];
    let (cards, opts): (&[i32], &[(i32, _)]) = match (t, n) {
        (_, 0) => (&[], &[]),
        (CARDS, _) => (&x.keys, &[]),
        _ => (&[], &x.opt_keys),
    };
    let cards = cards.iter().map(move |&key| card_row(key, n));
    cards.chain(
        opts.iter()
            .map(move |&(key, verb)| option_row(key, verb, n)),
    )
}

/// Adds each object's or option's row of table `t` of `p` to its row of the
/// sums `y`.
pub fn add(lv: Level, p: &Params, t: usize, x: &Input, y: &mut [f32]) -> Result<(), Error> {
    let w = p.dims.tables()[t].1;
    for (row, y) in rows(&p.dims, t, x).zip(y.chunks_exact_mut(w)) {
        if let Some(r) = row {
            k::axpy(lv, 1.0, &p.table(t)[r * w..][..w], y)?;
        }
    }
    Ok(())
}

/// [`add`]'s backward pass: each row's gradient of the sums, `dy`, into its
/// table row's gradient.
pub fn back(lv: Level, g: &mut Params, t: usize, x: &Input, dy: &[f32]) -> Result<(), Error> {
    let (d, w) = (g.dims, g.dims.tables()[t].1);
    for (row, dy) in rows(&d, t, x).zip(dy.chunks_exact(w)) {
        if let Some(r) = row {
            k::axpy(lv, 1.0, dy, &mut g.table_mut(t)[r * w..][..w])?;
        }
    }
    Ok(())
}

/// The table rows a gradient may be non-zero in, as ranges of its vector.
#[derive(Clone, Debug, Default)]
pub struct Touched(Vec<Range<usize>>);

impl Touched {
    /// Clears `g`: the dense layers and the rows noted, which it forgets.
    pub fn clear(&mut self, g: &mut Params) {
        let dense = g.dense_len();
        g.data[..dense].fill(0.0);
        self.clear_tables(g);
    }

    /// Clears only the table rows noted, forgetting them.
    pub fn clear_tables(&mut self, g: &mut Params) {
        for r in self.0.drain(..) {
            g.data[r].fill(0.0);
        }
    }

    /// The sorted, deduplicated touched table ranges.
    pub fn ranges(&self) -> &[Range<usize>] {
        &self.0
    }

    /// Notes the rows of `inputs`.
    pub fn note<'a>(&mut self, p: &Params, inputs: impl Iterator<Item = &'a Input>) {
        if !p.dims.keyed() {
            return;
        }
        for x in inputs {
            for t in [CARDS, OPTS] {
                let (at, w) = (p.table_at(t), p.dims.tables()[t].1);
                let here = rows(&p.dims, t, x).flatten();
                self.0.extend(here.map(|r| at + r * w..at + (r + 1) * w));
            }
        }
        self.0.sort_unstable_by_key(|r| r.start);
        self.0.dedup();
    }

    /// Adds `g` to `sum`: the dense layers and the rows noted.
    pub fn reduce(&self, lv: Level, g: &Params, sum: &mut Params) -> Result<(), Error> {
        let dense = 0..g.dense_len();
        for r in core::iter::once(&dense).chain(&self.0) {
            k::axpy(lv, 1.0, &g.data[r.clone()], &mut sum.data[r.clone()])?;
        }
        Ok(())
    }
}
