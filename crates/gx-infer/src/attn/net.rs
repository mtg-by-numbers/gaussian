//! `attn/1` in a `gxnet/2` file: [`AttnArch`], [`write_net`], and seeded test
//! nets ([`test_net`], [`test_net_cfg`]).

use gx_encode::Schema;
use gx_encode::rows::ROWS_2;
use gx_simd::Level;

use crate::attn::model::{Attn, Layers};
use crate::attn::{
    Cfg, ENCODER, FRONT, FRONT_CARDLIB, FRONT_NO_FACTS, KIND_CONFIG, KIND_DENSE, KIND_LATENTS,
    KIND_LAYERNORM, LAYER_COUNT, LN_Q8, LayerNorm, MAJOR, NAME,
};
use crate::file::{Arch, Layer, LoadError, Loaded, NetFile, Spec, write};
use crate::mlp::Dense;
use crate::model::{HeadSpec, ModelInfo, Norm, Shape, Unit, most};

/// `attn/1`, its models run at `level`.
pub struct AttnArch {
    /// The kernels' SIMD level.
    pub level: Level,
}

fn heads(info: &ModelInfo, s: &Schema) -> Result<(usize, Option<usize>), LoadError> {
    let (mut value, mut policy) = (None, None);
    for (i, h) in info.heads.iter().enumerate() {
        let k = (h.shape, h.unit, h.norm);
        match h.name.as_str() {
            "value" if k == (Shape::Seat, Unit::Pot, Norm::Shares) && h.len <= 8 => value = Some(i),
            "policy"
                if k == (Shape::Option, Unit::Logit, Norm::None)
                    && h.len == most(s.options.rows) =>
            {
                policy = Some(i)
            }
            _ => return Err(LoadError::Head(h.name.clone())),
        }
    }
    Ok((
        value.ok_or_else(|| LoadError::Head("value".to_owned()))?,
        policy,
    ))
}

fn read_latents(b: &[u8], k: usize, d: usize) -> Result<Vec<i8>, &'static str> {
    if b.len() != k * d {
        return Err("attn/1 latents length is not k * d");
    }
    let mut out = Vec::with_capacity(b.len());
    for &byte in b {
        let v = byte as i8;
        if v == i8::MIN {
            return Err("attn/1 latent value -128 out of -127..=127");
        }
        out.push(v);
    }
    Ok(out)
}

/// Refuses another encoder than `rows/2`, or a front end `attn/1` has not.
fn check_front(i: &ModelInfo, s: &Schema) -> Result<(), LoadError> {
    let known = [FRONT, FRONT_NO_FACTS, FRONT_CARDLIB].contains(&i.front);
    if known && s.name == ENCODER && s.hash() == ROWS_2.hash() {
        return Ok(());
    }
    Err(LoadError::Front {
        front: i.front,
        encoder: i.encoder.clone(),
    })
}

impl Arch for AttnArch {
    fn name(&self) -> &'static str {
        NAME
    }

    fn major(&self) -> u16 {
        MAJOR
    }

    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        let i = &net.info;
        check_front(i, s)?;
        let (value, policy) = heads(i, s)?;
        if net.layers.len() != LAYER_COUNT {
            return Err(LoadError::Shape("attn/1 requires 18 layers"));
        }
        let l0 = &net.layers[0];
        if (l0.kind, l0.k, l0.n) != (KIND_CONFIG, 0, 8) {
            return Err(LoadError::Shape("attn/1 layer 0 must be config (0, 0, 8)"));
        }
        let cfg = Cfg::from_bytes(net.data(l0)).map_err(LoadError::Shape)?;
        let expected = cfg.shapes_for_front(i.front);
        let shape = |l: &Layer| (l.kind, l.k, l.n);
        if net.layers.iter().map(shape).ne(expected) {
            return Err(LoadError::Shape(
                "attn/1 layer table does not match config shapes",
            ));
        }

        let data = |idx: usize| net.data(&net.layers[idx]);
        let dense = |idx: usize| {
            let (_, ki, n) = expected[idx];
            Dense::read(data(idx), ki as usize, n as usize).map_err(LoadError::Shape)
        };
        let ln = |idx: usize| {
            let (_, _, dim) = expected[idx];
            LayerNorm::read(data(idx), dim as usize).map_err(LoadError::Shape)
        };

        let latents =
            read_latents(data(2), cfg.k_latents, cfg.d_model).map_err(LoadError::Shape)?;

        let l = Layers {
            cfg,
            obj_in: dense(1)?,
            latents,
            k_proj: dense(3)?,
            v_proj: dense(4)?,
            o_proj: dense(5)?,
            ln_attn: ln(6)?,
            ffn1: dense(7)?,
            ffn2: dense(8)?,
            ln_ffn: ln(9)?,
            seat_enc: dense(10)?,
            trunk1: dense(11)?,
            ln_trunk: ln(12)?,
            trunk2: dense(13)?,
            val_head: dense(14)?,
            opt_in: dense(15)?,
            pol1: dense(16)?,
            pol2: dense(17)?,
        };

        if [
            &l.obj_in,
            &l.k_proj,
            &l.v_proj,
            &l.o_proj,
            &l.ffn1,
            &l.ffn2,
            &l.seat_enc,
            &l.trunk1,
            &l.trunk2,
            &l.opt_in,
            &l.pol1,
        ]
        .iter()
        .any(|d| d.shift == 0)
        {
            return Err(LoadError::Shape("a requant shift of 0"));
        }
        if l.val_head.shift > 24 {
            return Err(LoadError::Shape("a softmax shift past 24"));
        }
        if l.pol2.shift > 24 {
            return Err(LoadError::Shape("a policy shift past 24"));
        }

        Ok(Box::new(Attn::new(net.info, l, value, policy, self.level)))
    }
}

/// Writes an `attn/1` `gxnet/2` file from `info`, `cfg`, and the 17 weight
/// payloads (layers `1..18` in `LAYR` order).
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

/// Builds a seeded `attn/1` test net with default [`Cfg::DEFAULT`].
pub fn test_net(seed: u64, seats: u8, gold: Option<[u64; 2]>) -> Vec<u8> {
    test_net_cfg(seed, seats, Cfg::DEFAULT, gold)
}

/// Builds a seeded `attn/1` test net with an explicit [`Cfg`] at [`FRONT`].
pub fn test_net_cfg(seed: u64, seats: u8, cfg: Cfg, gold: Option<[u64; 2]>) -> Vec<u8> {
    test_net_cfg_front(seed, seats, cfg, FRONT, gold)
}

/// Builds a seeded `attn/1` test net with an explicit [`Cfg`] and `front` version.
pub fn test_net_cfg_front(
    seed: u64,
    seats: u8,
    cfg: Cfg,
    front: u32,
    gold: Option<[u64; 2]>,
) -> Vec<u8> {
    let mut x = seed;
    let mut draw = move || {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let head = |name: &str, shape, len, unit, norm| HeadSpec {
        name: name.to_owned(),
        shape,
        len,
        unit,
        norm,
    };
    let info = ModelInfo {
        name: format!("attn-test-{seed}"),
        arch: NAME.to_owned(),
        major: MAJOR,
        front,
        digest: 0,
        encoder: ENCODER.to_owned(),
        encoder_hash: ROWS_2.hash(),
        vocab: None,
        heads: vec![
            head("value", Shape::Seat, seats.into(), Unit::Pot, Norm::Shares),
            head(
                "policy",
                Shape::Option,
                most(ROWS_2.options.rows),
                Unit::Logit,
                Norm::None,
            ),
        ],
        exact: true,
        scratch: 0,
        scratch_bytes: 0,
        gold,
    };
    let shapes = cfg.shapes_for_front(front);
    let mut payloads: Vec<Vec<u8>> = Vec::with_capacity(LAYER_COUNT - 1);
    for (idx, &(kind, k, n)) in shapes[1..].iter().enumerate() {
        let layer_idx = idx + 1;
        let body = match kind {
            KIND_DENSE => {
                let w: Vec<i8> = (0..k * n).map(|_| (draw() % 127) as i8 - 63).collect();
                let b: Vec<i32> = (0..n).map(|_| (draw() % 256) as i32 - 128).collect();
                let (mult, shift) = match layer_idx {
                    14 => (1, 11), // val_head
                    17 => (1, 0),  // pol2
                    _ => (1, 8),
                };
                Dense::bytes(&w, &b, mult, shift)
            }
            KIND_LATENTS => (0..k * n)
                .map(|_| ((draw() % 127) as i8 - 63) as u8)
                .collect(),
            KIND_LAYERNORM => {
                let gamma: Vec<i32> = (0..n)
                    .map(|_| (20 * LN_Q8) as i32 + ((draw() % 128) as i32 - 64))
                    .collect();
                let beta: Vec<i32> = (0..n)
                    .map(|_| (64 * LN_Q8) as i32 + ((draw() % 256) as i32 - 128))
                    .collect();
                LayerNorm::bytes(&gamma, &beta)
            }
            _ => unreachable!("unexpected layer kind"),
        };
        payloads.push(body);
    }
    let payloads: [Vec<u8>; LAYER_COUNT - 1] = payloads.try_into().expect("17 payloads");
    write_net(&info, &cfg, &payloads)
}
