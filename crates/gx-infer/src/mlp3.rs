//! `gx-infer::mlp3`: `mlp/3`, the exact-integer 4-seat Commander-native pooled
//! MLP (`#5346`): `rows/3` 72/28/32 features, 1-hop `EdgesV3` + `seat_incoming`,
//! trunk integer `LayerNorm`, `opt_mean`/`opt_max` + `posing_obj`, 3 routed
//! policy heads, and optional `rows/4` hashed card/option tables.
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract),
//! [22-encoders.md](../../../docs/hld/22-encoders.md),
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Wire spec (`gxnet/2`, `ARCH = "mlp"`, `major = 3`):
//! - Unkeyed (`cards == 0 && opts == 0`): `ROWS_2`, `front = 3` ([`FRONT`], with
//!   `CardFacts`), `5` ([`FRONT_NO_FACTS`]), or `6` ([`FRONT_CARDLIB`], `CardFacts`
//!   + 64D frozen `GXCL` v1 `CardLib`, `obj_in` width `136`).
//! - Keyed (`cards > 0 || opts > 0`): `ROWS_4`, `front = 4` ([`FRONT_KEYED`],
//!   `rows/3` features without `FaceFacts` + `rows/4` card/option keys) or `7`
//!   ([`FRONT_KEYED_CARDLIB`], `CardFacts` + 64D `CardLib` + `rows/4` tables,
//!   `obj_in` width `136`).
//! - `LAYR` (`13` entries): `0` config (`10` LE `u32`s: `d_obj`, `d_hid`,
//!   `d_opt`, `d_pol`, `pool_shift`, `edge_shift`, `ctx_shift`, `opt_shift`,
//!   `cards`, `opts`), `1` `obj_in`, `2` `seat_enc`, `3` `trunk`, `4` `ln_trunk`,
//!   `5` `val_head`, `6` `opt_enc`, `7` `pol1`, `8..=10` `pol_{priority,target,binary}`,
//!   `11` `card_table`, `12` `opt_table` (`0` bytes when `cards`/`opts == 0`).

pub(crate) mod cache;
#[cfg(test)]
mod cardlib_tests;
pub mod eval;
#[cfg(test)]
mod tests;

pub use eval::{Mlp3, Mlp3Arch};

use gx_encode::Schema;
use gx_encode::rows::v3::{
    FRONT_V3, GAME3_DIM, GROUPS3, OBJ3_CARDLIB_DIM, OBJ3_DIM, OPT3_DIM, PLACES3, SEAT3_DIM, SEATS3,
};
use gx_encode::rows::{ROWS_2, ROWS_4};

use crate::attn::{LN_Q8, LayerNorm};
use crate::file::{Layer, LoadError, NetFile, Spec, write};
use crate::mlp::dims::MAX_ROWS;
use crate::mlp::{Dense, Table};
use crate::model::{ModelInfo, Norm, Shape, Uniform, Unit, most};

/// Architecture registry name.
pub const NAME: &str = "mlp";
/// Architecture major version.
pub const MAJOR: u16 = 3;
/// Unkeyed front end (`rows/3` with `CardFacts` over `rows/2`).
pub const FRONT: u32 = FRONT_V3;
/// Keyed front end (`rows/3` without `FaceFacts` + `rows/4` keys over `rows/4`).
pub const FRONT_KEYED: u32 = crate::mlp::dims::FRONT_KEYED;
/// Unkeyed front end trained without `CardFacts` over `rows/2`.
pub const FRONT_NO_FACTS: u32 = crate::attn::FRONT_NO_FACTS;
/// Unkeyed front end with `CardFacts` + frozen 64D `GXCL` v1 `CardLib` over `rows/2` (`obj_in` width `136`).
pub const FRONT_CARDLIB: u32 = crate::attn::FRONT_CARDLIB;
/// Keyed front end with `CardFacts` + frozen 64D `GXCL` v1 `CardLib` + `rows/4` tables over `rows/4` (`obj_in` width `136`).
pub const FRONT_KEYED_CARDLIB: u32 = 7;
/// `edge_shift` sentinel skipping `EdgesV3` pooling and zeroing `seat_incoming`.
pub const EDGE_DISABLED: u8 = 255;

/// `LAYR` kind: 10-word hyperparameter config (`40` bytes).
pub const KIND_CONFIG: u8 = 0;
/// `LAYR` kind: `Dense` (`Dense::bytes`).
pub const KIND_DENSE: u8 = 1;
/// `LAYR` kind: integer [`LayerNorm`] (`LayerNorm::bytes`).
pub const KIND_LAYERNORM: u8 = 3;
/// `LAYR` kind: hashed `i8` [`Table`] (`Table::bytes`, empty when `rows == 0`).
pub const KIND_TABLE: u8 = 4;
/// Number of `LAYR` entries in an `mlp/3` `gxnet/2` file.
pub const LAYER_COUNT: usize = 13;

const MAX_SEATS: usize = SEATS3;
const MAX_OBJS: usize = ROWS_2.blocks[2].rows.max();
const MAX_OPTS: usize = ROWS_2.options.rows.max();

/// Which of the 3 specialized `mlp/3` policy heads scores a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PolicyHead {
    /// Priority, combat declarations, mana payment, and trigger ordering.
    Priority = 0,
    /// Choosing a target, hand card, permanent, or library card.
    Target = 1,
    /// Mulligan, yes/no, announce/mode, replacement, and state-based choices.
    Binary = 2,
}

/// Deterministically routes a decision from `opt0_u7[15]` (decision kind) and
/// `opt0_u7[22]` (topic).
#[inline]
pub const fn route_policy_head(opt0_u7: &[u8]) -> PolicyHead {
    match (opt0_u7[15], opt0_u7[22]) {
        (80, _) | (16, 42 | 84 | 98 | 112) => PolicyHead::Binary,
        (16, 28 | 56 | 70 | 126) => PolicyHead::Target,
        _ => PolicyHead::Priority,
    }
}

/// Dimensions, shifts, and optional `rows/4` table sizes of an `mlp/3` model (layer 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cfg {
    /// Object width (`4..=256`, multiple of 4, default `64`).
    pub d_obj: usize,
    /// Seat / trunk hidden width (`4..=256`, multiple of 4, default `128`).
    pub d_hid: usize,
    /// Option encoder width (`4..=256`, multiple of 4, default `64`).
    pub d_opt: usize,
    /// Policy hidden width (`4..=256`, multiple of 4, default `64`).
    pub d_pol: usize,
    /// `narrow` shift for board pools and `seat_incoming` (`0..=24`, default `3`).
    pub pool_shift: u8,
    /// `0` = exact degree-normalized neighbor mean; `1..=24` = additive `narrow`;
    /// [`EDGE_DISABLED`] (`255`) = skip `EdgesV3` pooling & zero `seat_incoming`.
    pub edge_shift: u8,
    /// `narrow` shift for seat context sum (`0..=24`, default `2`).
    pub ctx_shift: u8,
    /// `0` = exact integer mean over options; `1..=24` = `narrow(opt_sum, opt_shift)`.
    pub opt_shift: u8,
    /// Objects' hashed card table rows (`0` or power of two `<= 2^20`).
    pub cards: u32,
    /// Options' hashed card/verb table rows (`0` or power of two `<= 2^20`).
    pub opts: u32,
}

impl Cfg {
    /// Default 4-seat Commander configuration (`64/128/64/64`, edges on, no tables).
    pub const DEFAULT: Cfg = Cfg {
        d_obj: 64,
        d_hid: 128,
        d_opt: 64,
        d_pol: 64,
        pool_shift: 3,
        edge_shift: 0,
        ctx_shift: 2,
        opt_shift: 0,
        cards: 0,
        opts: 0,
    };

    /// Validates all widths, shifts, and table row counts.
    pub fn validate(&self) -> Result<(), &'static str> {
        let wide = |w: usize| (4..=256).contains(&w) && w.is_multiple_of(4);
        if !wide(self.d_obj) || !wide(self.d_hid) || !wide(self.d_opt) || !wide(self.d_pol) {
            return Err("mlp/3 widths must be multiples of 4 in 4..=256");
        }
        if self.pool_shift > 24 || self.ctx_shift > 24 || self.opt_shift > 24 {
            return Err("mlp/3 shift past 24");
        }
        if self.edge_shift > 24 && self.edge_shift != EDGE_DISABLED {
            return Err("mlp/3 edge_shift must be in 0..=24 or 255");
        }
        let ok = |n: u32| n == 0 || (n.is_power_of_two() && (n as usize) <= MAX_ROWS);
        if !ok(self.cards) || !ok(self.opts) {
            return Err("mlp/3 table rows must be 0 or a power of two up to 2^20");
        }
        Ok(())
    }

    /// Whether `rows/4` card or option tables are enabled.
    #[inline]
    pub const fn keyed(&self) -> bool {
        self.cards > 0 || self.opts > 0
    }

    /// Whether 1-hop `EdgesV3` relation pooling and `seat_incoming` are active.
    #[inline]
    pub const fn edges_enabled(&self) -> bool {
        self.edge_shift != EDGE_DISABLED
    }

    /// Pinned encoder schema (`ROWS_4` when keyed, else `ROWS_2`).
    #[inline]
    pub const fn schema(&self) -> &'static Schema {
        if self.keyed() { &ROWS_4 } else { &ROWS_2 }
    }

    /// Default front-end version (`FRONT_KEYED` when keyed, else `FRONT`).
    #[inline]
    pub const fn default_front(&self) -> u32 {
        if self.keyed() { FRONT_KEYED } else { FRONT }
    }

    /// Seat encoder input width (`36 + 7 * d_obj`).
    #[inline]
    pub const fn seat_in(&self) -> usize {
        GAME3_DIM + SEAT3_DIM + (2 * PLACES3 + 1) * self.d_obj
    }

    /// Trunk input width (`2 * d_hid`).
    #[inline]
    pub const fn trunk_in(&self) -> usize {
        2 * self.d_hid
    }

    /// Option encoder input width (`32 + 4 * d_obj`).
    #[inline]
    pub const fn opt_in(&self) -> usize {
        OPT3_DIM + 4 * self.d_obj
    }

    /// Policy hidden input width (`3 * d_opt + 2 * d_hid`).
    #[inline]
    pub const fn pol1_in(&self) -> usize {
        3 * self.d_opt + 2 * self.d_hid
    }

    /// Serialises layer 0's 40-byte payload (10 LE `u32`s).
    pub fn to_bytes(&self) -> Vec<u8> {
        [
            self.d_obj as u32,
            self.d_hid as u32,
            self.d_opt as u32,
            self.d_pol as u32,
            u32::from(self.pool_shift),
            u32::from(self.edge_shift),
            u32::from(self.ctx_shift),
            u32::from(self.opt_shift),
            self.cards,
            self.opts,
        ]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect()
    }

    /// Parses and validates layer 0's 40-byte payload.
    pub fn from_bytes(b: &[u8]) -> Result<Cfg, &'static str> {
        if b.len() != 40 {
            return Err("mlp/3 config layer must be 40 bytes");
        }
        let w: Vec<u32> = b
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        let u = |v: u32| u8::try_from(v).map_err(|_| "mlp/3 shift out of range");
        let cfg = Cfg {
            d_obj: w[0] as usize,
            d_hid: w[1] as usize,
            d_opt: w[2] as usize,
            d_pol: w[3] as usize,
            pool_shift: u(w[4])?,
            edge_shift: u(w[5])?,
            ctx_shift: u(w[6])?,
            opt_shift: u(w[7])?,
            cards: w[8],
            opts: w[9],
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Object feature width for `front`: [`OBJ3_CARDLIB_DIM`] (`136`) for
    /// [`FRONT_CARDLIB`] / [`FRONT_KEYED_CARDLIB`], else [`OBJ3_DIM`] (`72`).
    #[inline]
    pub const fn obj_dim_for_front(front: u32) -> usize {
        if front == FRONT_CARDLIB || front == FRONT_KEYED_CARDLIB {
            OBJ3_CARDLIB_DIM
        } else {
            OBJ3_DIM
        }
    }

    /// Expected `(kind, k, n)` for all [`LAYER_COUNT`] `LAYR` entries at `front`.
    pub fn shapes_for_front(&self, front: u32) -> [(u8, u32, u32); LAYER_COUNT] {
        let (o, h, p, q) = (
            self.d_obj as u32,
            self.d_hid as u32,
            self.d_opt as u32,
            self.d_pol as u32,
        );
        [
            (KIND_CONFIG, 0, 10),
            (KIND_DENSE, Self::obj_dim_for_front(front) as u32, o),
            (KIND_DENSE, self.seat_in() as u32, h),
            (KIND_DENSE, self.trunk_in() as u32, h),
            (KIND_LAYERNORM, h, h),
            (KIND_DENSE, h, 1),
            (KIND_DENSE, self.opt_in() as u32, p),
            (KIND_DENSE, self.pol1_in() as u32, q),
            (KIND_DENSE, q, 1),
            (KIND_DENSE, q, 1),
            (KIND_DENSE, q, 1),
            (KIND_TABLE, self.cards, o),
            (KIND_TABLE, self.opts, p),
        ]
    }

    /// Expected `(kind, k, n)` for all [`LAYER_COUNT`] `LAYR` entries (default 72B `obj_in`).
    pub fn shapes(&self) -> [(u8, u32, u32); LAYER_COUNT] {
        self.shapes_for_front(self.default_front())
    }

    /// Total learnable parameter count at `front` (dense weights/biases + LayerNorm + tables).
    pub fn param_count_for_front(&self, front: u32) -> usize {
        self.shapes_for_front(front)
            .into_iter()
            .map(|(kind, k, n)| match kind {
                KIND_DENSE => (k as usize) * (n as usize) + (n as usize),
                KIND_LAYERNORM => 2 * (n as usize),
                KIND_TABLE => (k as usize) * (n as usize),
                _ => 0,
            })
            .sum()
    }

    /// Total learnable parameter count at default 72B width.
    pub fn param_count(&self) -> usize {
        self.param_count_for_front(self.default_front())
    }
}

/// Weight layers and optional `rows/4` hashed tables of an `mlp/3` model.
#[derive(Clone, Debug)]
pub struct Layers {
    /// Model dimensions, shifts, and table sizes.
    pub cfg: Cfg,
    /// Object projection (`72 -> d_obj`, `u7`).
    pub obj_in: Dense,
    /// Optional objects' hashed card table (`cards x d_obj`).
    pub card_table: Table,
    /// Seat encoder (`36 + 7*d_obj -> d_hid`, `u7`).
    pub seat_enc: Dense,
    /// Trunk (`2*d_hid -> d_hid`, `u7`).
    pub trunk: Dense,
    /// Trunk integer LayerNorm (`d_hid`).
    pub ln_trunk: LayerNorm,
    /// Per-seat value head (`d_hid -> 1`).
    pub val_head: Dense,
    /// Option encoder (`32 + 4*d_obj -> d_opt`, `u7`).
    pub opt_enc: Dense,
    /// Optional options' hashed card/verb table (`opts x d_opt`).
    pub opt_table: Table,
    /// Option-set policy hidden (`3*d_opt + 2*d_hid -> d_pol`, `u7`).
    pub pol1: Dense,
    /// Priority / combat / mana / trigger-order policy head (`d_pol -> 1`).
    pub pol_priority: Dense,
    /// Target / hand / permanent / library policy head (`d_pol -> 1`).
    pub pol_target: Dense,
    /// Mulligan / yes-no / announce / replacement / SBA policy head (`d_pol -> 1`).
    pub pol_binary: Dense,
}

/// `i32` scratch cell count required by an `mlp/3` evaluation for `c`.
pub fn scratch_cells(c: &Cfg) -> usize {
    let acc = (MAX_OBJS * c.d_obj)
        .max(MAX_SEATS * c.d_hid)
        .max(MAX_OPTS * c.d_opt.max(c.d_pol));
    let tmp = (PLACES3 * c.d_obj)
        .max(MAX_SEATS * c.d_obj)
        .max(2 * c.d_hid + MAX_SEATS)
        .max(c.d_opt);
    acc + GROUPS3 * c.d_obj + PLACES3 * c.d_obj + MAX_OBJS + tmp
}

/// `u8` scratch byte count required by an `mlp/3` evaluation for `c` at object width `obj_w`.
pub fn scratch_bytes_for(c: &Cfg, obj_w: usize) -> usize {
    let seat_t = MAX_SEATS * (c.seat_in() + c.d_hid + c.trunk_in()) + c.d_hid;
    let pol_t = MAX_OPTS * (c.opt_in() + c.d_opt + 1 + c.pol1_in() + c.d_pol) + 2 * c.d_opt;
    MAX_SEATS * SEAT3_DIM
        + MAX_OBJS * obj_w
        + MAX_OBJS
        + MAX_OPTS * OPT3_DIM
        + 2 * MAX_OBJS * c.d_obj
        + MAX_SEATS * c.d_obj
        + MAX_SEATS * c.d_hid
        + seat_t.max(pol_t)
}

/// `u8` scratch byte count required by an `mlp/3` evaluation for `c` (default 72B width).
pub fn scratch_bytes(c: &Cfg) -> usize {
    scratch_bytes_for(c, OBJ3_DIM)
}

fn check_heads(info: &ModelInfo, s: &Schema) -> Result<(usize, Option<usize>), LoadError> {
    let (mut val, mut pol) = (None, None);
    for (i, h) in info.heads.iter().enumerate() {
        let k = (h.shape, h.unit, h.norm);
        match h.name.as_str() {
            "value" if k == (Shape::Seat, Unit::Pot, Norm::Shares) && h.len <= 8 => val = Some(i),
            "policy"
                if k == (Shape::Option, Unit::Logit, Norm::None)
                    && h.len == most(s.options.rows) =>
            {
                pol = Some(i)
            }
            _ => return Err(LoadError::Head(h.name.clone())),
        }
    }
    Ok((val.ok_or_else(|| LoadError::Head("value".into()))?, pol))
}

fn read_table(b: &[u8], rows: usize, w: usize, feeds: &Dense) -> Result<Table, LoadError> {
    if rows == 0 {
        return if b.is_empty() {
            Ok(Table::default())
        } else {
            Err(LoadError::Shape("empty mlp/3 table must be 0 bytes"))
        };
    }
    let t = Table::read(b, rows, w).map_err(LoadError::Shape)?;
    t.fits(feeds.k, feeds.bias()).map_err(LoadError::Shape)?;
    Ok(t)
}

/// Validates and reads an `mlp/3` [`NetFile`] into `(Layers, value_head, policy_head)`.
pub fn read_layers(
    net: &NetFile<'_>,
    s: &Schema,
) -> Result<(Layers, usize, Option<usize>), LoadError> {
    if net.layers.len() != LAYER_COUNT {
        return Err(LoadError::Shape("mlp/3 requires 13 layers"));
    }
    let l0 = &net.layers[0];
    if (l0.kind, l0.k, l0.n) != (KIND_CONFIG, 0, 10) {
        return Err(LoadError::Shape("mlp/3 layer 0 must be config (0, 0, 10)"));
    }
    let cfg = Cfg::from_bytes(net.data(l0)).map_err(LoadError::Shape)?;
    let want_s = cfg.schema();
    let front_ok = s.name == want_s.name
        && s.hash() == want_s.hash()
        && if cfg.keyed() {
            net.info.front == FRONT_KEYED || net.info.front == FRONT_KEYED_CARDLIB
        } else {
            net.info.front == FRONT
                || net.info.front == FRONT_NO_FACTS
                || net.info.front == FRONT_CARDLIB
        };
    if !front_ok {
        return Err(LoadError::Front {
            front: net.info.front,
            encoder: net.info.encoder.clone(),
        });
    }
    let (value, policy) = check_heads(&net.info, s)?;
    let exp = cfg.shapes_for_front(net.info.front);
    let shape = |l: &Layer| (l.kind, l.k, l.n);
    if net.layers.iter().map(shape).ne(exp) {
        return Err(LoadError::Shape("mlp/3 layer table mismatches config"));
    }
    let data = |i: usize| net.data(&net.layers[i]);
    let dense = |i: usize| {
        Dense::read(data(i), exp[i].1 as usize, exp[i].2 as usize).map_err(LoadError::Shape)
    };
    let (obj_in, opt_enc) = (dense(1)?, dense(6)?);
    let l = Layers {
        cfg,
        card_table: read_table(data(11), cfg.cards as usize, cfg.d_obj, &obj_in)?,
        opt_table: read_table(data(12), cfg.opts as usize, cfg.d_opt, &opt_enc)?,
        obj_in,
        seat_enc: dense(2)?,
        trunk: dense(3)?,
        ln_trunk: LayerNorm::read(data(4), cfg.d_hid).map_err(LoadError::Shape)?,
        val_head: dense(5)?,
        opt_enc,
        pol1: dense(7)?,
        pol_priority: dense(8)?,
        pol_target: dense(9)?,
        pol_binary: dense(10)?,
    };
    let hid_zero = [
        l.obj_in.shift,
        l.seat_enc.shift,
        l.trunk.shift,
        l.opt_enc.shift,
        l.pol1.shift,
    ];
    if hid_zero.contains(&0) {
        return Err(LoadError::Shape("a requant shift of 0"));
    }
    let log_sh = [
        l.val_head.shift,
        l.pol_priority.shift,
        l.pol_target.shift,
        l.pol_binary.shift,
    ];
    if log_sh.into_iter().any(|s| s > 24) {
        return Err(LoadError::Shape("a logit shift past 24"));
    }
    Ok((l, value, policy))
}

/// Writes an `mlp/3` `gxnet/2` file from `info`, `cfg`, and the 12 weight/table payloads.
pub fn write_net(info: &ModelInfo, cfg: &Cfg, payloads: &[Vec<u8>; LAYER_COUNT - 1]) -> Vec<u8> {
    let cfg_bytes = cfg.to_bytes();
    let shapes = cfg.shapes_for_front(info.front);
    let mut layers: Vec<(u8, u32, u32, &[u8])> = Vec::with_capacity(LAYER_COUNT);
    layers.push((shapes[0].0, shapes[0].1, shapes[0].2, &cfg_bytes));
    for (idx, body) in payloads.iter().enumerate() {
        let (kind, k, n) = shapes[idx + 1];
        layers.push((kind, k, n, body.as_slice()));
    }
    write(&Spec {
        info,
        layers: &layers,
        extra: &[],
    })
}

/// Builds a seeded `mlp/3` test net with an explicit [`Cfg`] and `front` version.
pub fn test_net_front(
    seed: u64,
    cfg: Cfg,
    front: u32,
    seats: u8,
    gold: Option<[u64; 2]>,
) -> Vec<u8> {
    let mut x = seed;
    let mut draw = move || {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let s = cfg.schema();
    let info = ModelInfo {
        name: format!("mlp3-test-{seed}"),
        arch: NAME.into(),
        major: MAJOR,
        front,
        digest: 0,
        encoder: s.name.into(),
        encoder_hash: s.hash(),
        vocab: None,
        heads: Uniform::heads(seats, s),
        exact: true,
        scratch: 0,
        scratch_bytes: 0,
        gold,
    };
    let shapes = cfg.shapes_for_front(front);
    let mut ps: Vec<Vec<u8>> = Vec::with_capacity(LAYER_COUNT - 1);
    for (i, &(kind, k, n)) in shapes[1..].iter().enumerate() {
        let mut draw_i8 =
            |len: u32| -> Vec<i8> { (0..len).map(|_| (draw() % 127) as i8 - 63).collect() };
        let body = match kind {
            KIND_DENSE => {
                let w = draw_i8(k * n);
                let b: Vec<i32> = (0..n).map(|_| (draw() % 256) as i32 - 128).collect();
                let sh = match i + 1 {
                    1 => 8,
                    5 => 11,
                    8..=10 => 0,
                    _ => 9,
                };
                Dense::bytes(&w, &b, 1, sh)
            }
            KIND_LAYERNORM => {
                let g: Vec<i32> = (0..n)
                    .map(|_| (20 * LN_Q8) as i32 + (draw() % 128) as i32 - 64)
                    .collect();
                let b: Vec<i32> = (0..n)
                    .map(|_| (64 * LN_Q8) as i32 + (draw() % 256) as i32 - 128)
                    .collect();
                LayerNorm::bytes(&g, &b)
            }
            KIND_TABLE if k == 0 => Vec::new(),
            KIND_TABLE => Table::bytes(&draw_i8(k * n), 64),
            _ => unreachable!("unexpected layer kind"),
        };
        ps.push(body);
    }
    write_net(&info, &cfg, &ps.try_into().expect("12 payloads"))
}

/// Builds a seeded `mlp/3` test net with an explicit [`Cfg`] and default `front`.
pub fn test_net(seed: u64, cfg: Cfg, seats: u8, gold: Option<[u64; 2]>) -> Vec<u8> {
    test_net_front(seed, cfg, cfg.default_front(), seats, gold)
}

/// Builds a seeded `mlp/3` test net with [`Cfg::DEFAULT`].
pub fn test_net_default(seed: u64, seats: u8, gold: Option<[u64; 2]>) -> Vec<u8> {
    test_net(seed, Cfg::DEFAULT, seats, gold)
}
