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
    sq: Vec<f32>,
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
            sq: Vec::new(),
        }
    }
}

impl Optim for Adam {
    fn step(&mut self, lv: Level, p: &mut Params, g: &Params) -> Result<(), Error> {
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
        finite("gradient", &g.data)?;
        let n = g.data.len();
        if p.data.len() != n {
            return Err(Error::Input("weights and a gradient of other lengths"));
        }
        self.sq.clear();
        self.sq.extend(g.data.iter().map(|g| g * g));
        finite("gradient squared", &self.sq)?;
        self.m.resize(n, 0.0);
        self.v.resize(n, 0.0);
        k::scale(lv, self.b1, &mut self.m);
        k::axpy(lv, 1.0 - self.b1, &g.data, &mut self.m)?;
        k::scale(lv, self.b2, &mut self.v);
        k::axpy(lv, 1.0 - self.b2, &self.sq, &mut self.v)?;
        self.t += 1;
        self.pow1 *= self.b1;
        self.pow2 *= self.b2;
        let (c1, c2) = (1.0 - self.pow1, 1.0 - self.pow2);
        let wd = self.weight_decay;
        for ((p, m), v) in p.data.iter_mut().zip(&self.m).zip(&self.v) {
            if wd > 0.0 {
                *p -= self.lr * wd * *p;
            }
            *p -= self.lr * (m / c1) / ((v / c2).sqrt() + self.eps);
        }
        finite("weights", &p.data)?;
        Ok(())
    }
}
