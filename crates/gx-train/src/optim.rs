//! The optimisers: SGD with momentum and Adam, each a fixed sequence of
//! element-wise steps over the parameter vector.
//!
//! Design: the nets plan's trainer section; module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A step refuses a gradient that is not finite before it changes anything
//! (the weights and the moments stay as they were). Adam's bias corrections
//! keep `b1^t` and `b2^t` as running products (`powi` is the platform's), and
//! its square root is IEEE 754's, correctly rounded everywhere.

use crate::param::Params;
use crate::{Error, finite};
use gx_simd::Level;
use gx_simd::f32 as k;
use std::ops::Range;

/// One update of the weights from a gradient.
pub trait Optim {
    /// Moves `p` against `g`, or refuses `g` and changes nothing.
    fn step(&mut self, lv: Level, p: &mut Params, g: &Params) -> Result<(), Error>;
}

/// Stochastic gradient descent with momentum: `v = mu v + g`, `p = p - lr v`.
#[derive(Clone, Debug)]
pub struct Sgd {
    /// The learning rate.
    pub lr: f32,
    /// The momentum `mu` (0 for none).
    pub momentum: f32,
    v: Vec<f32>,
}

impl Sgd {
    /// SGD at `lr` with `momentum`.
    pub fn new(lr: f32, momentum: f32) -> Sgd {
        Sgd {
            lr,
            momentum,
            v: Vec::new(),
        }
    }
}

/// Clips `g` in-place so its global L2 norm is at most `max_norm` (when
/// `max_norm > 0.0`). Returns the pre-clip L2 norm; refuses non-finite
/// gradients or a negative / non-finite `max_norm`.
///
/// The squared norm is summed in `f64` in `Params::data` order, so it never
/// overflows for finite `f32` gradients and is bit-exact across SIMD levels.
pub fn clip_grad(g: &mut Params, max_norm: f32) -> Result<f32, Error> {
    if !max_norm.is_finite() || max_norm < 0.0 {
        return Err(Error::Input("invalid grad clip max_norm"));
    }
    finite("gradient", &g.data)?;
    let sq: f64 = g
        .data
        .iter()
        .map(|&v| {
            let d = f64::from(v);
            d * d
        })
        .sum();
    let norm = sq.sqrt();
    if max_norm > 0.0 && norm > f64::from(max_norm) {
        let s = (f64::from(max_norm) / norm) as f32;
        g.data.iter_mut().for_each(|v| *v *= s);
    }
    Ok(norm as f32)
}

impl Optim for Sgd {
    fn step(&mut self, lv: Level, p: &mut Params, g: &Params) -> Result<(), Error> {
        if !self.lr.is_finite()
            || self.lr <= 0.0
            || !self.momentum.is_finite()
            || !(0.0..1.0).contains(&self.momentum)
        {
            return Err(Error::Input("invalid SGD hyperparameters"));
        }
        finite("gradient", &g.data)?;
        if p.data.len() != g.data.len() {
            return Err(Error::Input("weights and a gradient of other lengths"));
        }
        self.v.resize(g.data.len(), 0.0);
        k::scale(lv, self.momentum, &mut self.v);
        k::axpy(lv, 1.0, &g.data, &mut self.v)?;
        k::axpy(lv, -self.lr, &self.v, &mut p.data)?;
        finite("weights", &p.data)?;
        Ok(())
    }
}

/// Adam: `m = b1 m + (1 - b1) g`, `v = b2 v + (1 - b2) g^2`, then `p = p -
/// lr (m / (1 - b1^t)) / (sqrt(v / (1 - b2^t)) + eps)`, element by element.
#[derive(Clone, Debug)]
pub struct Adam {
    /// The learning rate.
    pub lr: f32,
    /// The first moment's decay.
    pub b1: f32,
    /// The second moment's decay.
    pub b2: f32,
    /// Added to the root of the second moment.
    pub eps: f32,
    /// Decoupled weight decay (AdamW, 0.0 disables).
    pub weight_decay: f32,
    /// Steps taken.
    pub t: u64,
    pow1: f32,
    pow2: f32,
    m: Vec<f32>,
    v: Vec<f32>,
}

/// Fast single-pass finiteness check on `slice` and `slice * slice` with
/// index offset `base`.
fn check_grad_slice(slice: &[f32], base: usize) -> Result<(), Error> {
    let mut bad_g = false;
    let mut bad_sq = false;
    for &v in slice {
        bad_g |= !v.is_finite();
        bad_sq |= !(v * v).is_finite();
    }
    if bad_g && let Err(Error::NonFinite { what, index }) = finite("gradient", slice) {
        return Err(Error::NonFinite {
            what,
            index: base + index,
        });
    }
    if bad_sq {
        let index = slice
            .iter()
            .position(|&v| !(v * v).is_finite())
            .unwrap_or(0);
        return Err(Error::NonFinite {
            what: "gradient squared",
            index: base + index,
        });
    }
    Ok(())
}

impl Adam {
    /// Adam at `lr`, `b1` 0.9, `b2` 0.999, `eps` 1e-8, no weight decay.
    pub fn new(lr: f32) -> Adam {
        Adam {
            lr,
            b1: 0.9,
            b2: 0.999,
            eps: 1e-8,
            weight_decay: 0.0,
            t: 0,
            pow1: 1.0,
            pow2: 1.0,
            m: Vec::new(),
            v: Vec::new(),
        }
    }

    /// Validates Adam hyperparameters (without mutating state) and computes the
    /// next step's fused kernel config (`t + 1`).
    pub fn next_cfg(&self) -> Result<k::AdamCfg, Error> {
        if !self.lr.is_finite()
            || self.lr <= 0.0
            || !self.b1.is_finite()
            || !(0.0..1.0).contains(&self.b1)
            || !self.b2.is_finite()
            || !(0.0..1.0).contains(&self.b2)
            || !self.eps.is_finite()
            || self.eps <= 0.0
            || !self.weight_decay.is_finite()
            || self.weight_decay < 0.0
        {
            return Err(Error::Input("invalid Adam hyperparameters"));
        }
        let next_pow1 = self.pow1 * self.b1;
        let next_pow2 = self.pow2 * self.b2;
        Ok(k::AdamCfg {
            lr: self.lr,
            b1: self.b1,
            b2: self.b2,
            c1: 1.0 - next_pow1,
            c2: 1.0 - next_pow2,
            eps: self.eps,
            wd: self.weight_decay,
        })
    }

    /// Commits one completed parallel Adam step (`t += 1`, `pow1 *= b1`, `pow2 *= b2`).
    pub fn commit_step(&mut self) {
        self.t += 1;
        self.pow1 *= self.b1;
        self.pow2 *= self.b2;
    }

    /// Runs `adam_step` over `active` card-table ranges only (when dense params
    /// were already stepped in parallel across the worker pool), assuming
    /// `next_cfg` succeeded and `commit_step` is called by the caller.
    pub fn step_table_ranges(
        &mut self,
        lv: Level,
        p: &mut Params,
        g: &Params,
        active: &[Range<usize>],
        cfg: k::AdamCfg,
    ) -> Result<(), Error> {
        let n = g.data.len();
        self.m.resize(n, 0.0);
        self.v.resize(n, 0.0);
        for r in active {
            k::adam_step(
                lv,
                &mut p.data[r.clone()],
                &g.data[r.clone()],
                &mut self.m[r.clone()],
                &mut self.v[r.clone()],
                cfg,
            )?;
            if let Err(Error::NonFinite { what, index }) = finite("weights", &p.data[r.clone()]) {
                return Err(Error::NonFinite {
                    what,
                    index: r.start + index,
                });
            }
        }
        Ok(())
    }

    /// Validates hyperparameters and `g`, advances the step counters, ensures
    /// moment buffers, and returns the fused kernel configuration.
    pub fn prepare(&mut self, p: &Params, g: &Params) -> Result<k::AdamCfg, Error> {
        let cfg = self.next_cfg()?;
        let n = g.data.len();
        if p.data.len() != n {
            return Err(Error::Input("weights and a gradient of other lengths"));
        }
        check_grad_slice(&g.data, 0)?;
        self.m.resize(n, 0.0);
        self.v.resize(n, 0.0);
        self.commit_step();
        Ok(cfg)
    }

    /// Moment buffers `(m, v)` updated only over `0..dense_len` and `active`
    /// card-table ranges (exact because untouched rows have `p = g = m = v = 0`).
    pub fn step_ranges(
        &mut self,
        lv: Level,
        p: &mut Params,
        g: &Params,
        dense_len: usize,
        active: &[Range<usize>],
    ) -> Result<(), Error> {
        let cfg = self.next_cfg()?;
        let n = g.data.len();
        if p.data.len() != n {
            return Err(Error::Input("weights and a gradient of other lengths"));
        }
        check_grad_slice(&g.data[..dense_len], 0)?;
        for r in active {
            check_grad_slice(&g.data[r.clone()], r.start)?;
        }
        self.m.resize(n, 0.0);
        self.v.resize(n, 0.0);
        self.commit_step();
        k::adam_step(
            lv,
            &mut p.data[..dense_len],
            &g.data[..dense_len],
            &mut self.m[..dense_len],
            &mut self.v[..dense_len],
            cfg,
        )?;
        finite("weights", &p.data[..dense_len])?;
        self.step_table_ranges(lv, p, g, active, cfg)
    }
}

impl Optim for Adam {
    fn step(&mut self, lv: Level, p: &mut Params, g: &Params) -> Result<(), Error> {
        let cfg = self.prepare(p, g)?;
        k::adam_step(lv, &mut p.data, &g.data, &mut self.m, &mut self.v, cfg)?;
        finite("weights", &p.data)?;
        Ok(())
    }
}
