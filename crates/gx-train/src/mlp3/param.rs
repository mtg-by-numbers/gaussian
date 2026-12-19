//! Flat `f32` parameter storage, layout, untrained-column masking, and
//! checkpoints for `mlp/3`.

use crate::Error;
use crate::attn::param::{DenseSpan, LnSpan, Span};
use crate::mlp3::export::front_for_obj_dim;
use crate::param::POLICY_INIT;
use gx_encode::rows::v3::{GAME3_DIM, OBJ3_CARDLIB_DIM, OBJ3_DIM, OPT3_DIM};
use gx_infer::mlp3::{Cfg, FRONT_CARDLIB, FRONT_KEYED_CARDLIB};

const CKPT_MAGIC_V1: &[u8; 8] = b"gxm3\x01\x00\x00\x00";
const CKPT_MAGIC_V2: &[u8; 8] = b"gxm3\x02\x00\x00\x00";
const CKPT_V1_HDR: usize = 48;
const CKPT_V2_HDR: usize = 65;

/// Metadata stored in a `.gxm3` v2 float checkpoint header to prevent silent
/// front / feature / CardLib mismatches on `--init` warm-starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mlp3CkptMeta {
    pub front: u32,
    pub obj_dim: u32,
    pub without_facts: bool,
    pub cardlib_hash: u64,
}

/// Exact parameter layout for an [`Mlp3Params`] vector of configuration `cfg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mlp3Layout {
    pub cfg: Cfg,
    pub obj_in: DenseSpan,
    pub seat_enc: DenseSpan,
    pub trunk: DenseSpan,
    pub ln_trunk: LnSpan,
    pub val_head: DenseSpan,
    pub opt_enc: DenseSpan,
    pub pol1: DenseSpan,
    pub pol_priority: DenseSpan,
    pub pol_target: DenseSpan,
    pub pol_binary: DenseSpan,
    /// Parameter count preceding the optional `rows/4` tables.
    pub dense_len: usize,
    pub card_table: Span,
    pub opt_table: Span,
    /// Total learnable parameter count (matches `cfg.param_count()`).
    pub total_len: usize,
}

fn take_span(cur: &mut usize, len: usize) -> Span {
    let s = Span { off: *cur, len };
    *cur += len;
    s
}

fn take_dense(cur: &mut usize, k: usize, n: usize) -> DenseSpan {
    let w = take_span(cur, n * k);
    let b = take_span(cur, n);
    DenseSpan { k, n, w, b }
}

impl Mlp3Layout {
    /// Validates `cfg` and computes its flat parameter layout at object input width `obj_dim`
    /// (`OBJ3_DIM = 72` or `OBJ3_CARDLIB_DIM = 136`).
    pub fn new_with_obj_dim(cfg: Cfg, obj_dim: usize) -> Result<Self, Error> {
        cfg.validate().map_err(Error::Input)?;
        if obj_dim != OBJ3_DIM && obj_dim != OBJ3_CARDLIB_DIM {
            return Err(Error::Input("mlp/3 obj_dim must be 72 or 136"));
        }
        let mut cur = 0usize;
        let obj_in = take_dense(&mut cur, obj_dim, cfg.d_obj);
        let seat_enc = take_dense(&mut cur, cfg.seat_in(), cfg.d_hid);
        let trunk = take_dense(&mut cur, cfg.trunk_in(), cfg.d_hid);
        let ln_trunk = LnSpan {
            dim: cfg.d_hid,
            gamma: take_span(&mut cur, cfg.d_hid),
            beta: take_span(&mut cur, cfg.d_hid),
        };
        let val_head = take_dense(&mut cur, cfg.d_hid, 1);
        let opt_enc = take_dense(&mut cur, cfg.opt_in(), cfg.d_opt);
        let pol1 = take_dense(&mut cur, cfg.pol1_in(), cfg.d_pol);
        let pol_priority = take_dense(&mut cur, cfg.d_pol, 1);
        let pol_target = take_dense(&mut cur, cfg.d_pol, 1);
        let pol_binary = take_dense(&mut cur, cfg.d_pol, 1);
        let dense_len = cur;
        let card_table = take_span(&mut cur, cfg.cards as usize * cfg.d_obj);
        let opt_table = take_span(&mut cur, cfg.opts as usize * cfg.d_opt);
        let total_len = cur;
        let check_front = if obj_dim == OBJ3_CARDLIB_DIM {
            if cfg.keyed() {
                FRONT_KEYED_CARDLIB
            } else {
                FRONT_CARDLIB
            }
        } else {
            cfg.default_front()
        };
        debug_assert_eq!(total_len, cfg.param_count_for_front(check_front));
        Ok(Mlp3Layout {
            cfg,
            obj_in,
            seat_enc,
            trunk,
            ln_trunk,
            val_head,
            opt_enc,
            pol1,
            pol_priority,
            pol_target,
            pol_binary,
            dense_len,
            card_table,
            opt_table,
            total_len,
        })
    }

    /// Validates `cfg` and computes its flat parameter layout (default `72`-wide `obj_in`).
    pub fn new(cfg: Cfg) -> Result<Self, Error> {
        Self::new_with_obj_dim(cfg, OBJ3_DIM)
    }

    /// Object input width (`72` or `136`).
    #[inline]
    pub const fn obj_dim(&self) -> usize {
        self.obj_in.k
    }
}

fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn unit(x: &mut u64) -> f32 {
    (splitmix(x) >> 40) as f32 * (1.0 / 16_777_216.0)
}

fn init_dense(data: &mut [f32], s: DenseSpan, open_bias: bool, cap: Option<f64>, x: &mut u64) {
    let mut a = (6.0 / (s.k + s.n) as f64).sqrt();
    if let Some(c) = cap {
        a = a.min(c);
    }
    let a = a as f32;
    for v in &mut data[s.w.off..s.w.off + s.w.len] {
        *v = (unit(x) * 2.0 - 1.0) * a;
    }
    for v in &mut data[s.b.off..s.b.off + s.b.len] {
        *v = if open_bias { unit(x) * 0.05 } else { 0.0 };
    }
}

/// Flat `f32` parameter vector (weights or gradients) for `mlp/3`.
#[derive(Clone, Debug, PartialEq)]
pub struct Mlp3Params {
    pub layout: Mlp3Layout,
    pub data: Vec<f32>,
}

impl Mlp3Params {
    /// All-zero parameter or gradient buffer for `cfg` at object input width `obj_dim`.
    pub fn zeros_with_obj_dim(cfg: Cfg, obj_dim: usize) -> Result<Self, Error> {
        let layout = Mlp3Layout::new_with_obj_dim(cfg, obj_dim)?;
        Ok(Mlp3Params {
            data: vec![0.0; layout.total_len],
            layout,
        })
    }

    /// All-zero parameter or gradient buffer for `cfg` (default `72`-wide `obj_in`).
    pub fn zeros(cfg: Cfg) -> Result<Self, Error> {
        Self::zeros_with_obj_dim(cfg, OBJ3_DIM)
    }

    /// Seeded Glorot initialization at object input width `obj_dim` (tables start at zero).
    pub fn init_with_obj_dim(cfg: Cfg, obj_dim: usize, seed: u64) -> Result<Self, Error> {
        let mut p = Self::zeros_with_obj_dim(cfg, obj_dim)?;
        let (l, mut x) = (p.layout, seed);
        for (s, open, cap) in [
            (l.obj_in, true, None),
            (l.seat_enc, true, None),
            (l.trunk, true, None),
            (l.val_head, false, None),
            (l.opt_enc, true, None),
            (l.pol1, true, None),
            (l.pol_priority, false, Some(POLICY_INIT)),
            (l.pol_target, false, Some(POLICY_INIT)),
            (l.pol_binary, false, Some(POLICY_INIT)),
        ] {
            init_dense(&mut p.data, s, open, cap, &mut x);
        }
        p.slice_mut(l.ln_trunk.gamma).fill(0.25);
        p.slice_mut(l.ln_trunk.beta).fill(0.5);
        Ok(p)
    }

    /// Seeded Glorot initialization (default `72`-wide `obj_in`; tables start at zero).
    pub fn init(cfg: Cfg, seed: u64) -> Result<Self, Error> {
        Self::init_with_obj_dim(cfg, OBJ3_DIM, seed)
    }

    /// Object input width (`72` or `136`).
    #[inline]
    pub const fn obj_dim(&self) -> usize {
        self.layout.obj_dim()
    }

    #[inline]
    pub fn slice(&self, s: Span) -> &[f32] {
        &self.data[s.off..s.off + s.len]
    }

    #[inline]
    pub fn slice_mut(&mut self, s: Span) -> &mut [f32] {
        &mut self.data[s.off..s.off + s.len]
    }

    #[inline]
    pub fn dense(&self, s: DenseSpan) -> (&[f32], &[f32]) {
        (self.slice(s.w), self.slice(s.b))
    }

    #[inline]
    pub fn dense_mut(&mut self, s: DenseSpan) -> (&mut [f32], &mut [f32]) {
        self.data[s.w.off..s.b.off + s.b.len].split_at_mut(s.w.len)
    }

    #[inline]
    pub fn ln(&self, s: LnSpan) -> (&[f32], &[f32]) {
        (self.slice(s.gamma), self.slice(s.beta))
    }

    #[inline]
    pub fn ln_mut(&mut self, s: LnSpan) -> (&mut [f32], &mut [f32]) {
        self.data[s.gamma.off..s.beta.off + s.beta.len].split_at_mut(s.gamma.len)
    }

    /// Zeros weight columns for features always `0` in recorded `rows/2`/`rows/4`
    /// corpora (`commander_casts`, `posing_obj`, and `CardFacts` when
    /// `without_facts` or `FRONT_KEYED` (`72`-wide keyed)), preventing untrained
    /// weights from firing in live `gx-search`.
    pub fn zero_rows2_untrained(&mut self, without_facts: bool) {
        let l = self.layout;
        let is_cardlib = l.obj_dim() == OBJ3_CARDLIB_DIM;
        let (d_obj, mask_facts) = (l.cfg.d_obj, without_facts || (l.cfg.keyed() && !is_cardlib));
        if mask_facts {
            for row in self.dense_mut(l.obj_in).0.chunks_exact_mut(l.obj_in.k) {
                row[48..66].fill(0.0);
            }
        }
        for row in self.dense_mut(l.seat_enc).0.chunks_exact_mut(l.seat_enc.k) {
            row[GAME3_DIM + 20] = 0.0;
        }
        for row in self.dense_mut(l.opt_enc).0.chunks_exact_mut(l.opt_enc.k) {
            if mask_facts {
                for c in [23usize, 26, 27, 28, 29] {
                    row[c] = 0.0;
                }
            }
            row[OPT3_DIM + 3 * d_obj..OPT3_DIM + 4 * d_obj].fill(0.0);
        }
    }

    /// FNV-1a 64 over every parameter's IEEE 754 bits.
    pub fn digest(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in self.data.iter().flat_map(|v| v.to_bits().to_le_bytes()) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    /// Serialises this `mlp/3` float checkpoint in v2 format (`gxm3\x02` magic +
    /// 40-byte `Cfg` + `front` + `obj_dim` + `without_facts` + `cardlib_hash` + LE `f32`s).
    pub fn save_checkpoint_v2(&self, meta: Mlp3CkptMeta) -> Vec<u8> {
        let mut out = Vec::with_capacity(CKPT_V2_HDR + self.data.len() * 4);
        out.extend_from_slice(CKPT_MAGIC_V2);
        out.extend_from_slice(&self.layout.cfg.to_bytes());
        out.extend_from_slice(&meta.front.to_le_bytes());
        out.extend_from_slice(&meta.obj_dim.to_le_bytes());
        out.push(u8::from(meta.without_facts));
        out.extend_from_slice(&meta.cardlib_hash.to_le_bytes());
        out.extend(self.data.iter().flat_map(|v| v.to_le_bytes()));
        out
    }

    /// Serialises this `mlp/3` float checkpoint with default metadata inferred
    /// from its layout (`without_facts = false`, `cardlib_hash = 0`).
    pub fn save_checkpoint(&self) -> Vec<u8> {
        let obj_dim = self.obj_dim();
        self.save_checkpoint_v2(Mlp3CkptMeta {
            front: front_for_obj_dim(&self.layout.cfg, false, obj_dim),
            obj_dim: obj_dim as u32,
            without_facts: false,
            cardlib_hash: 0,
        })
    }

    /// Loads an `mlp/3` float checkpoint (v2 with [`Mlp3CkptMeta`] or legacy v1).
    pub fn load_checkpoint_with_meta(bytes: &[u8]) -> Result<(Self, Option<Mlp3CkptMeta>), Error> {
        if bytes.len() < CKPT_V1_HDR {
            return Err(Error::Input("invalid mlp/3 checkpoint header"));
        }
        let magic = &bytes[..8];
        let (cfg, layout, meta, payload) = if magic == CKPT_MAGIC_V2 {
            if bytes.len() < CKPT_V2_HDR {
                return Err(Error::Input("truncated mlp/3 v2 checkpoint header"));
            }
            let cfg = Cfg::from_bytes(&bytes[8..48]).map_err(Error::Input)?;
            let front = u32::from_le_bytes(bytes[48..52].try_into().unwrap());
            let obj_dim = u32::from_le_bytes(bytes[52..56].try_into().unwrap());
            let wf = match bytes[56] {
                0 => false,
                1 => true,
                _ => {
                    return Err(Error::Input(
                        "invalid mlp/3 v2 checkpoint without_facts flag",
                    ));
                }
            };
            let cardlib_hash = u64::from_le_bytes(bytes[57..65].try_into().unwrap());
            let dim = obj_dim as usize;
            if dim != OBJ3_DIM && dim != OBJ3_CARDLIB_DIM {
                return Err(Error::Input("invalid mlp/3 v2 checkpoint obj_dim"));
            }
            if front != front_for_obj_dim(&cfg, wf, dim) {
                return Err(Error::Input("mlp/3 v2 checkpoint front mismatches config"));
            }
            let layout = Mlp3Layout::new_with_obj_dim(cfg, dim)?;
            let meta = Mlp3CkptMeta {
                front,
                obj_dim,
                without_facts: wf,
                cardlib_hash,
            };
            (cfg, layout, Some(meta), &bytes[CKPT_V2_HDR..])
        } else if magic == CKPT_MAGIC_V1 {
            let cfg = Cfg::from_bytes(&bytes[8..48]).map_err(Error::Input)?;
            let payload = &bytes[CKPT_V1_HDR..];
            let l72 = Mlp3Layout::new_with_obj_dim(cfg, OBJ3_DIM)?;
            let l136 = Mlp3Layout::new_with_obj_dim(cfg, OBJ3_CARDLIB_DIM)?;
            let layout = if payload.len() == l72.total_len * 4 {
                l72
            } else if payload.len() == l136.total_len * 4 {
                l136
            } else {
                return Err(Error::Input("mlp/3 checkpoint length mismatches config"));
            };
            (cfg, layout, None, payload)
        } else {
            return Err(Error::Input("invalid mlp/3 checkpoint header"));
        };
        let _ = cfg;
        if payload.len() != layout.total_len * 4 {
            return Err(Error::Input("mlp/3 checkpoint length mismatches config"));
        }
        let data: Vec<f32> = payload
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        crate::finite("weights", &data)?;
        Ok((Mlp3Params { layout, data }, meta))
    }

    /// Loads an `mlp/3` float checkpoint produced by [`Self::save_checkpoint`].
    pub fn load_checkpoint(bytes: &[u8]) -> Result<Self, Error> {
        Self::load_checkpoint_with_meta(bytes).map(|(p, _)| p)
    }
}
