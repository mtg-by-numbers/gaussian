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

impl Optim for Sgd {
    fn step(&mut self, lv: Level, p: &mut Params, g: &Params) -> Result<(), Error> {
        finite("gradient", &g.data)?;
        if p.data.len() != g.data.len() {
            return Err(Error::Input("weights and a gradient of other lengths"));
        }
        self.v.resize(g.data.len(), 0.0);
        k::scale(lv, self.momentum, &mut self.v);
        k::axpy(lv, 1.0, &g.data, &mut self.v)?;
        k::axpy(lv, -self.lr, &self.v, &mut p.data)?;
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
    /// Steps taken.
    pub t: u64,
    pow1: f32,
    pow2: f32,
    m: Vec<f32>,
    v: Vec<f32>,
    sq: Vec<f32>,
}

impl Adam {
    /// Adam at `lr`, `b1` 0.9, `b2` 0.999, `eps` 1e-8.
    pub fn new(lr: f32) -> Adam {
        Adam {
            lr,
            b1: 0.9,
            b2: 0.999,
            eps: 1e-8,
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
        finite("gradient", &g.data)?;
        let n = g.data.len();
        if p.data.len() != n {
            return Err(Error::Input("weights and a gradient of other lengths"));
        }
        self.m.resize(n, 0.0);
        self.v.resize(n, 0.0);
        self.sq.clear();
        self.sq.extend(g.data.iter().map(|g| g * g));
        k::scale(lv, self.b1, &mut self.m);
        k::axpy(lv, 1.0 - self.b1, &g.data, &mut self.m)?;
        k::scale(lv, self.b2, &mut self.v);
        k::axpy(lv, 1.0 - self.b2, &self.sq, &mut self.v)?;
        self.t += 1;
        self.pow1 *= self.b1;
        self.pow2 *= self.b2;
        let (c1, c2) = (1.0 - self.pow1, 1.0 - self.pow2);
        for ((p, m), v) in p.data.iter_mut().zip(&self.m).zip(&self.v) {
            *p -= self.lr * (m / c1) / ((v / c2).sqrt() + self.eps);
        }
        Ok(())
    }
}
