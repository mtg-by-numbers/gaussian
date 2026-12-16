//! `gx-infer::mlp`: `mlp/1`, the exact integer pooled MLP over `rows/2`, and
//! `mlp/2`, the same graph at widths the file gives, with card tables ([`dims`]).
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract)
//! ("The contract", "The rules a model keeps inside a search"); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Activations are `u8` in `0..=127`, weights `i8`, sums `i32`, every kernel
//! `gx-simd`'s, so a [`gx_simd::Level`] changes speed and never a bit.
//!
//! 1. **Front end** ([`front`], version [`FRONT`] reads `rows/2` at its
//!    pinned hash): game, seat, object and option rows to `u7` features.
//! 2. **Object layer**: each listed object's 48 features to a 32-wide
//!    embedding (`OBJ`, `requant`), one `gemm` over every listed object.
//! 3. **Pools**: embeddings summed per (controller, place group), 27 pools of
//!    32 (`front::GROUPS`), then `narrow`ed by the net's pool shift; the
//!    sum over controllers gives three board pools. Order free.
//! 4. **Seat rows**: each seat row's input (`SEAT_IN` cells): its 20
//!    features, 4 zero, its own three pools (by its `seat` id), the game's 8
//!    features, the three board pools (`seat_inputs`).
//!
//! The trunk and heads are seat-shared: one function of a seat
//! row and of what every seat row sees alike, so turning the seat rows turns
//! the per-seat outputs.
//!
//! The numbers above are `mlp/1`'s. One code runs both: `mlp/1` is the graph
//! at [`Dims::V1`], and its files, outputs and golden digests are unchanged.

pub mod dims;
pub mod front;
pub mod model;
pub mod net;
mod view;

pub use dims::{Dims, Table};
pub use model::Mlp;
pub use net::{Mlp2Arch, MlpArch, test_net, test_net_dims};

use crate::mlp::front::{At, GROUPS, OBJECT, PLACES};
use crate::model::Obs;
use gx_simd::{
    Block, Dims as Gemm, Level, ShapeError, gemm, narrow, pack, packed_len, pool_sum, requant,
};

/// The front-end version this crate reads: 1, over `rows/2`.
pub const FRONT: u32 = 1;
/// The encoder front end [`FRONT`] reads.
pub const ENCODER: &str = "rows/2";
/// An object's embedding width.
pub const EMB: usize = 32;
/// An object row's features.
pub const OBJ: usize = OBJECT.len();
/// A seat row's input to the seat layer.
pub const SEAT_IN: usize = 224;
/// Where a seat row's input holds its own pools (after its features and 4
/// zeros), the game's features, and the board pools (to the end).
pub const OWN: usize = 24;
/// Where a seat row's input holds the game's features.
pub const GAME_AT: usize = OWN + PLACES * EMB;
/// Where a seat row's input holds the board pools.
pub const BOARD: usize = GAME_AT + front::GAME.len();

/// One dense layer: `k` inputs to `n` outputs, packed weights, `i32`
/// biases, and the `requant` that brings its sums back to `u7`.
#[derive(Clone, Debug)]
pub struct Dense {
    /// Inputs, a multiple of 4.
    pub k: usize,
    /// Outputs.
    pub n: usize,
    w: Vec<Block>,
    bias: Vec<i32>,
    /// The `requant` multiplier.
    pub mult: i32,
    /// The `requant` shift (a head's own use for a logit layer).
    pub shift: u8,
}

impl Dense {
    /// A layer's bytes in a net file: `n * k` weights (`i8`, output by
    /// input), `n` biases (`i32`), the multiplier (`i32`), the shift (`u32`),
    /// little-endian.
    pub fn bytes(w: &[i8], bias: &[i32], mult: i32, shift: u8) -> Vec<u8> {
        let mut b: Vec<u8> = w.iter().map(|&v| v as u8).collect();
        bias.iter()
            .for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b.extend_from_slice(&mult.to_le_bytes());
        b.extend_from_slice(&u32::from(shift).to_le_bytes());
        b
    }

    /// Reads a layer of `k` inputs and `n` outputs from its bytes
    /// ([`Dense::bytes`]), refusing a length, a shift past 62, or a bias that
    /// could leave `i32`.
    pub fn read(b: &[u8], k: usize, n: usize) -> Result<Dense, &'static str> {
        if !k.is_multiple_of(4) || b.len() != n * k + 4 * n + 8 {
            return Err("a dense layer's length is not its shape's");
        }
        let (w, rest) = b.split_at(n * k);
        let w: Vec<i8> = w.iter().map(|&v| v as i8).collect();

        let mut words = rest
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| i32::from_le_bytes(*c));
        let bias: Vec<i32> = words.by_ref().take(n).collect();
        let (mult, shift) = (words.next().unwrap_or(0), words.next().unwrap_or(-1));
        let shift = u8::try_from(shift)
            .ok()
            .filter(|&s| s <= 62)
            .ok_or("a shift past 62")?;
        let mut packed = vec![Block::ZERO; packed_len(n, k)];
        pack(&w, n, k, &mut packed).map_err(|_| "a dense layer that does not pack")?;
        let d = Dense {
            k,
            n,
            w: packed,
            bias,
            mult,
            shift,
        };
        d.acc(Level::SCALAR, &[], 0, &mut [])
            .map_err(|_| "a bias past the i32 bound")?;
        Ok(d)
    }

    /// Builds a layer directly from `w` (`n * k` weights) and `bias` (`n`
    /// values) without byte serialisation.
    pub fn from_parts(
        w: &[i8],
        bias: Vec<i32>,
        k: usize,
        n: usize,
        mult: i32,
        shift: u8,
    ) -> Result<Dense, &'static str> {
        if !k.is_multiple_of(4) || w.len() != n * k || bias.len() != n {
            return Err("a dense layer's length is not its shape's");
        }
        if shift > 62 {
            return Err("a shift past 62");
        }
        let mut packed = vec![Block::ZERO; packed_len(n, k)];
        pack(w, n, k, &mut packed).map_err(|_| "a dense layer that does not pack")?;
        let d = Dense {
            k,
            n,
            w: packed,
            bias,
            mult,
            shift,
        };
        d.acc(Level::SCALAR, &[], 0, &mut [])
            .map_err(|_| "a bias past the i32 bound")?;
        Ok(d)
    }

    /// Repacks weights, biases, multiplier and shift in place, reusing the
    /// existing packed buffers.
    pub fn update(
        &mut self,
        w: &[i8],
        bias: &[i32],
        mult: i32,
        shift: u8,
    ) -> Result<(), &'static str> {
        if w.len() != self.n * self.k || bias.len() != self.n {
            return Err("a dense layer's length is not its shape's");
        }
        if shift > 62 {
            return Err("a shift past 62");
        }
        pack(w, self.n, self.k, &mut self.w).map_err(|_| "a dense layer that does not pack")?;
        self.bias.copy_from_slice(bias);
        self.mult = mult;
        self.shift = shift;
        self.acc(Level::SCALAR, &[], 0, &mut [])
            .map_err(|_| "a bias past the i32 bound")?;
        Ok(())
    }

    /// The layer's `i32` biases.
    pub(crate) fn bias(&self) -> &[i32] {
        &self.bias
    }

    /// `out` (`m` rows of `n`) = the layer's sums over `x` (`m` rows of `k`).
    pub fn acc(&self, l: Level, x: &[u8], m: usize, out: &mut [i32]) -> Result<(), ShapeError> {
        let d = Gemm {
            m,
            k: self.k,
            n: self.n,
        };
        gemm(l, x, &self.w, &self.bias, d, out)
    }

    /// The layer's sums into `acc`, then `requant`ed into `out`.
    pub fn act(
        &self,
        l: Level,
        x: &[u8],
        m: usize,
        acc: &mut [i32],
        out: &mut [u8],
    ) -> Result<(), ShapeError> {
        self.acc(l, x, m, acc)?;
        requant(l, acc, self.mult, self.shift, out)
    }
}

/// The board stage's working memory for one observation (`emb`: the object
/// layer's outputs; `mlp/1`'s is [`EMB`]).
pub struct Board<'s> {
    /// Object features: [`OBJ`] per object.
    pub feats: &'s mut [u8],
    /// Each object's pool.
    pub groups: &'s mut [u8],
    /// The object layer's sums: `emb` per object.
    pub acc: &'s mut [i32],
    /// The pools' sums: [`GROUPS`] by `emb`.
    pub pools: &'s mut [i32],
    /// The board pools' sums: [`PLACES`] by `emb`.
    pub total: &'s mut [i32],
    /// Out: each listed object's embedding, `emb` each.
    pub emb: &'s mut [u8],
    /// Out: the first `m` seat rows' inputs, [`Dims::seat_in`] each.
    pub seat_in: &'s mut [u8],
}

/// The objects' embeddings: layer `obj` over `n` rows of `feats`, each
/// object's row of `cards` (by `key`) added to its sums.
pub(crate) fn embed(
    l: Level,
    (obj, cards): (&Dense, &Table),
    (feats, n): (&[u8], usize),
    key: impl Fn(usize) -> i32,
    acc: &mut [i32],
    emb: &mut [u8],
) -> Result<(), ShapeError> {
    obj.acc(l, feats, n, acc)?;
    let rows = cards.rows();
    if rows > 0 {
        for (i, a) in acc.chunks_exact_mut(obj.n).enumerate() {
            cards.add(l, dims::card_row(key(i), rows), a)?;
        }
    }
    requant(l, acc, obj.mult, obj.shift, emb)
}

/// The board stage of observation `x` into `w`: every listed object's
/// embedding (through layer `obj` and the card table `cards`), the pools, and
/// the first `m` seat rows' inputs. `shift` narrows a pool's sums.
pub fn seat_inputs(
    l: Level,
    x: &Obs<'_>,
    (obj, cards): (&Dense, &Table),
    shift: u8,
    m: usize,
    w: Board<'_>,
) -> Result<(), ShapeError> {
    let at = At::default();
    let n = x.rows.get(2).map_or(0, |&r| usize::from(r));
    let d = Dims {
        emb: obj.n,
        ..Dims::V1
    };
    let (game_at, board, width) = (d.game_at(), d.board(), PLACES * d.emb);
    let (feats, groups) = (&mut w.feats[..n * OBJ], &mut w.groups[..n]);
    front::objects(&at, x, n, feats, groups);
    let emb = &mut w.emb[..n * d.emb];
    let key = |i: usize| dims::object_key(&at, x, i);
    embed(
        l,
        (obj, cards),
        (feats, n),
        key,
        &mut w.acc[..n * d.emb],
        emb,
    )?;
    pool_sum(l, emb, d.emb, groups, &mut w.pools[..GROUPS * d.emb])?;
    total(w.pools, width, w.total);
    let mut game_u7 = [0u8; front::GAME.len()];
    front::game(&at, x, &mut game_u7);
    let mut board_u7 = [0u8; PLACES * dims::MAX_EMB];
    let board_u7 = &mut board_u7[..width];
    if m > 0 {
        narrow(l, w.total, shift, board_u7)?;
    }
    for (r, row) in w.seat_in.chunks_exact_mut(d.seat_in()).take(m).enumerate() {
        row.fill(0);
        front::seat(&at, x, r, &mut row[..front::SEAT.len()]);
        if let Some(id) = at.id(x, r) {
            let own = &w.pools[id * width..(id + 1) * width];
            narrow(l, own, shift, &mut row[OWN..game_at])?;
        }
        row[game_at..board].copy_from_slice(&game_u7);
        row[board..].copy_from_slice(board_u7);
    }
    Ok(())
}

/// The board pools: the sum over active controllers of their `width` pools' cells.
pub(crate) fn total(pools: &[i32], width: usize, out: &mut [i32]) {
    total_groups(pools, width, pools.len() / width, out);
}

/// The board pools summed over the first `n_ctrl` controller slices of `pools`.
#[inline]
pub(crate) fn total_groups(pools: &[i32], width: usize, n_ctrl: usize, out: &mut [i32]) {
    out.fill(0);
    for pool in pools.chunks_exact(width).take(n_ctrl) {
        out.iter_mut().zip(pool).for_each(|(t, p)| *t += p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_from_parts_and_update_match_read() {
        let (k, n) = (4, 2);
        let w1 = [1i8, -2, 3, -4, 5, -6, 7, -8];
        let b1 = [10i32, -20];
        let (m1, s1) = (321, 7u8);
        let raw1 = Dense::bytes(&w1, &b1, m1, s1);
        let from_read = Dense::read(&raw1, k, n).unwrap();
        let mut layer = Dense::from_parts(&w1, b1.to_vec(), k, n, m1, s1).unwrap();

        let x = [10u8, 20, 30, 40, 5, 15, 25, 35];
        let (mut a0, mut a1, mut y0, mut y1) = ([0i32; 4], [0i32; 4], [0u8; 4], [0u8; 4]);
        from_read
            .act(Level::SCALAR, &x, 2, &mut a0, &mut y0)
            .unwrap();
        layer.act(Level::SCALAR, &x, 2, &mut a1, &mut y1).unwrap();
        assert_eq!((a0, y0), (a1, y1));

        let w2 = [-3i8, 4, -5, 6, 2, -1, 0, 9];
        let b2 = [-100i32, 250];
        let (m2, s2) = (512, 9u8);
        let raw2 = Dense::bytes(&w2, &b2, m2, s2);
        let expect2 = Dense::read(&raw2, k, n).unwrap();
        let cap_before = layer.w.capacity();
        layer.update(&w2, &b2, m2, s2).unwrap();
        assert_eq!(layer.w.capacity(), cap_before);
        expect2.act(Level::SCALAR, &x, 2, &mut a0, &mut y0).unwrap();
        layer.act(Level::SCALAR, &x, 2, &mut a1, &mut y1).unwrap();
        assert_eq!((a0, y0), (a1, y1));

        assert!(Dense::from_parts(&w1, b1.to_vec(), 3, n, m1, s1).is_err());
        assert!(Dense::from_parts(&w1, b1.to_vec(), k, n, m1, 63).is_err());
        assert!(layer.update(&w2[..4], &b2, m2, s2).is_err());
        assert!(layer.update(&w2, &b2, m2, 63).is_err());
    }

    #[test]
    fn table_from_parts_and_update_match_read() {
        let w1 = [1i8, -2, 3, 4, -5, 6];
        let raw1 = Table::bytes(&w1, 17);
        let t_read = Table::read(&raw1, 2, 3).unwrap();
        let mut table = Table::from_parts(w1.to_vec(), 2, 3, 17).unwrap();
        let (mut a0, mut a1) = ([10i32, 20, 30], [10i32, 20, 30]);
        t_read.add(Level::SCALAR, Some(1), &mut a0).unwrap();
        table.add(Level::SCALAR, Some(1), &mut a1).unwrap();
        assert_eq!((a0, table.rows(), table.mult()), (a1, 2, 17));

        let w2 = [7i8, -8, 9, -1, 2, -3];
        let raw2 = Table::bytes(&w2, 42);
        let expect2 = Table::read(&raw2, 2, 3).unwrap();
        table.update(&w2, 2, 3, 42).unwrap();
        let (mut b0, mut b1) = ([0i32; 3], [0i32; 3]);
        expect2.add(Level::SCALAR, Some(0), &mut b0).unwrap();
        table.add(Level::SCALAR, Some(0), &mut b1).unwrap();
        assert_eq!((b0, table.mult()), (b1, 42));

        assert!(Table::from_parts(w1.to_vec(), 3, 3, 17).is_err());
        assert!(Table::from_parts(w1.to_vec(), 2, 3, 0).is_err());
        assert!(table.update(&w2, 2, 3, Table::MAX_MULT + 1).is_err());
    }
}
