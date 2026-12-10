//! `gx-infer::kit`: the conformance kit every model passes.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("Model
//! kit"), [blog 24](../../../docs/blog/24-one-interface-for-nets.md) ("The
//! contract"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Test support, public so a downstream crate runs it over its own models
//! and nets: hand [`check`] a [`Model`], the schema of the encoder it reads
//! and any observations of its own (real games' rows, say). The kit adds
//! its two [`fixed`] observations, asks for every head, and fails with a
//! named [`Check`]: the schema and [`Obs::check`]; no allocation, panic or
//! refusal (a clock shows as two calls that differ); nothing read past a
//! row count, nor from the output or scratch, cells or bytes (garbage
//! there, same cells);
//! [`Norm::Shares`] heads sum to [`POT`]; per-seat heads turn with the
//! `seats` block's rows (cell `r` is row `r`'s seat, in `rows/1` relative
//! seat `r`; turning the rows by `k` moves cell `(r + k) mod m` to `r`,
//! within 1 for a shares head); a batch, in order and reversed, equals its
//! rows alone; and a net's golden digests ([`ModelInfo::gold`], [`gold`])
//! match. The rows of 22 "Model kit" state each check exactly.

use std::format;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::string::String;
use std::vec;
use std::vec::Vec;

use gx_encode::{Rows, Schema};

use crate::file::fnv;
use crate::model::{Model, ModelInfo, Norm, Obs, Out, POT, Scratch, Shape};

/// Two garbage patterns: no model computes either by accident.
const FILL: [i32; 2] = [0x5a5a_5a5a, -0x2121_2122];

/// The check a model failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// The checking allocator is not installed in this binary.
    Allocator,
    /// The model reads another encoder or hash than the schema's.
    Schema,
    /// An observation does not fit the schema.
    Obs,
    /// A valid observation was refused.
    Refused,
    /// An `eval` or `eval_batch` panicked.
    Panic,
    /// An `eval` or `eval_batch` allocated.
    Alloc,
    /// Garbage past the row counts, or in the output or scratch, changed
    /// the output.
    PastRows,
    /// A shares head does not sum to the pot.
    Pot,
    /// A per-seat head did not turn with the seat rows.
    Rotation,
    /// A batch row differs from its observation alone.
    Batch,
    /// The fixed observations' outputs miss the net's golden digests.
    Gold,
}

/// Why a model failed the kit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The check.
    pub check: Check,
    /// The observation: 0 and 1 the [`fixed`] ones, then the caller's.
    pub obs: usize,
    /// What failed.
    pub what: String,
}

/// What one kit run saw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Observations checked.
    pub observations: u32,
    /// `eval` calls.
    pub evals: u32,
    /// `eval_batch` calls.
    pub batches: u32,
    /// Seat rotations checked.
    pub rotations: u32,
    /// Whether golden digests were carried and matched.
    pub gold: bool,
}

/// An observation the kit owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    /// The state cells.
    pub cells: Vec<i32>,
    /// The row count per block.
    pub rows: Vec<u16>,
    /// The option rows.
    pub options: Vec<i32>,
    /// The option count.
    pub n: u16,
}

impl Owned {
    /// A copy of `x`.
    pub fn new(x: &Obs<'_>) -> Owned {
        Owned {
            cells: x.cells.to_vec(),
            rows: x.rows.to_vec(),
            options: x.options.to_vec(),
            n: x.n,
        }
    }

    /// It, borrowed.
    pub fn obs(&self) -> Obs<'_> {
        Obs {
            cells: &self.cells,
            rows: &self.rows,
            options: &self.options,
            n: self.n,
        }
    }

    /// It with every cell past a row count and every option row past `n`
    /// (to the option bound) set to `fill`.
    fn dirty(&self, s: &Schema, fill: i32) -> Owned {
        let mut d = self.clone();
        for (i, (b, &r)) in s.blocks.iter().zip(&self.rows).enumerate() {
            let used = s.offset(i) + usize::from(r) * b.width();
            let end = s.offset(i) + b.cells();
            d.cells
                .get_mut(used..end)
                .into_iter()
                .flatten()
                .for_each(|c| *c = fill);
        }
        let used = s.option_cells(usize::from(self.n));
        d.options.truncate(used);
        d.options
            .resize(s.option_cells(s.options.rows.max()).max(used), fill);
        d
    }
}

/// Fixed observation `k` (0 or 1) of schema `s`, the same on every machine
/// and in every language: a fixed block holds its count, a bounded one
/// `bound.div_ceil(2)` rows for 0 and `bound.div_ceil(4)` for 1, options
/// likewise. Its cells, block by block and row by row, then the option
/// rows, are drawn from the 64-bit LCG `x = x * 6364136223846793005 +
/// 1442695040888963407` (wrapping) seeded `0x9E3779B97F4A7C15 * (k + 1)`,
/// stepped before each cell, the cell `((x >> 33) % 17) - 1` (-1 to 15).
/// Cells past a count are 0, as an encoder writes them.
pub fn fixed(s: &Schema, k: u8) -> Owned {
    let div = if k == 0 { 2 } else { 4 };
    let count = |r: Rows| match r {
        Rows::Fixed(n) => n,
        Rows::Max(n) => n.div_ceil(div),
    };
    let mut x = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(u64::from(k) + 1);
    let mut draw = || {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((x >> 33) % 17) as i32 - 1
    };
    let rows: Vec<u16> = s.blocks.iter().map(|b| count(b.rows)).collect();
    let mut cells = vec![0; s.cells()];
    for (i, (b, &r)) in s.blocks.iter().zip(&rows).enumerate() {
        let at = s.offset(i);
        let used = cells.get_mut(at..at + usize::from(r) * b.width());
        used.into_iter().flatten().for_each(|c| *c = draw());
    }
    let n = count(s.options.rows);
    let options = (0..s.option_cells(usize::from(n)))
        .map(|_| draw())
        .collect();
    Owned {
        cells,
        rows,
        options,
        n,
    }
}

/// Head `h`'s own cells for `n` options.
fn len(info: &ModelInfo, h: usize, n: u16) -> usize {
    let spec = &info.heads[h];
    usize::from(match spec.shape {
        Shape::Option => spec.len.min(n),
        Shape::Seat | Shape::Fixed => spec.len,
    })
}

/// Head `h`'s own cells of output `out` for `n` options.
fn head<'o>(info: &ModelInfo, h: usize, n: u16, out: &'o [i32]) -> &'o [i32] {
    let at = info.offset(h);
    out.get(at..at + len(info, h, n)).unwrap_or(&[])
}

/// Every head's own cells of `out`, in manifest order.
fn own(info: &ModelInfo, n: u16, out: &[i32]) -> Vec<i32> {
    (0..info.heads.len())
        .flat_map(|h| head(info, h, n, out).iter().copied())
        .collect()
}

/// FNV-1a 64 over the little-endian bytes of `cells`.
fn digest(cells: &[i32]) -> u64 {
    let b: Vec<u8> = cells.iter().flat_map(|c| c.to_le_bytes()).collect();
    fnv(&b)
}

struct Run<'m> {
    m: &'m dyn Model,
    s: &'m Schema,
    scratch: Scratch,
    rep: Report,
}

fn fail(check: Check, obs: usize, what: String) -> Failure {
    Failure { check, obs, what }
}

impl Run<'_> {
    /// One armed, caught call; `outs`' garbage and the scratch's are `fill`.
    fn call(
        &mut self,
        xs: &[Obs<'_>],
        fill: i32,
        obs: usize,
        batch: bool,
    ) -> Result<Vec<Vec<i32>>, Failure> {
        let (m, info) = (self.m, self.m.info());
        let mut outs = vec![vec![fill; info.out_cells()]; xs.len()];
        let mut os: Vec<Out<'_>> = outs.iter_mut().map(|c| Out { cells: c }).collect();
        let (cells, bytes) = self.scratch.parts();
        cells.iter_mut().for_each(|c| *c = fill);
        bytes.iter_mut().for_each(|c| *c = fill as u8);
        let s = &mut self.scratch;
        let (want, armed) = (info.all(), gx_alloc::check::arm());
        let r = catch_unwind(AssertUnwindSafe(|| match (batch, xs.first()) {
            (false, Some(x)) => m.eval(x, want, s, &mut os[0]),
            _ => m.eval_batch(xs, want, s, &mut os),
        }));
        let allocs = armed.disarm();
        drop(os);
        let call = if batch { "eval_batch" } else { "eval" };
        match r {
            Err(_) => return Err(fail(Check::Panic, obs, format!("{call} panicked"))),
            Ok(Err(e)) => return Err(fail(Check::Refused, obs, format!("{call}: {e:?}"))),
            Ok(Ok(())) if allocs != 0 => {
                return Err(fail(
                    Check::Alloc,
                    obs,
                    format!("{allocs} allocation(s) in {call}"),
                ));
            }
            Ok(Ok(())) => {}
        }
        if batch {
            self.rep.batches += 1;
        } else {
            self.rep.evals += 1;
        }
        Ok(xs
            .iter()
            .zip(outs)
            .map(|(x, o)| own(info, x.n, &o))
            .collect())
    }

    fn eval(&mut self, x: &Owned, fill: i32, obs: usize) -> Result<Vec<i32>, Failure> {
        let mut v = self.call(&[x.obs()], fill, obs, false)?;
        Ok(v.pop().unwrap_or_default())
    }

    fn pot(&self, x: &Owned, cells: &[i32], obs: usize) -> Result<(), Failure> {
        let info = self.m.info();
        let mut at = 0;
        for (h, spec) in info.heads.iter().enumerate() {
            let len = len(info, h, x.n);
            let own = cells.get(at..at + len).unwrap_or(&[]);
            at += len;
            let sum: i64 = own.iter().map(|&c| i64::from(c)).sum();
            if spec.norm == Norm::Shares && len > 0 && sum != i64::from(POT) {
                let what = format!("head {} sums to {sum}, not {POT}", spec.name);
                return Err(fail(Check::Pot, obs, what));
            }
        }
        Ok(())
    }

    fn rotations(&mut self, x: &Owned, base: &[i32], obs: usize) -> Result<(), Failure> {
        let (s, info) = (self.s, self.m.info());
        let Some(b) = s.block("seats") else {
            return Ok(());
        };
        let (m, w, at) = (usize::from(x.rows[b]), s.blocks[b].width(), s.offset(b));
        for k in 1..m {
            let mut y = x.clone();
            for r in 0..m {
                let from = at + (r + k) % m * w;
                y.cells[at + r * w..at + (r + 1) * w].copy_from_slice(&x.cells[from..from + w]);
            }
            let got = self.eval(&y, 0, obs)?;
            self.rep.rotations += 1;
            let mut off = 0;
            for (h, spec) in info.heads.iter().enumerate() {
                let len = len(info, h, x.n);
                let (a, g) = (&base[off..off + len], &got[off..off + len]);
                off += len;
                if spec.shape != Shape::Seat || m > len {
                    continue;
                }
                let tol = i32::from(spec.norm == Norm::Shares);
                if let Some(r) = (0..m).find(|&r| (g[r] - a[(r + k) % m]).abs() > tol) {
                    let what = format!(
                        "head {}: seat rows turned by {k}, cell {r} is {}, not cell {}'s {}",
                        spec.name,
                        g[r],
                        (r + k) % m,
                        a[(r + k) % m]
                    );
                    return Err(fail(Check::Rotation, obs, what));
                }
            }
        }
        Ok(())
    }

    fn batches(&mut self, xs: &[Owned], alone: &[Vec<i32>]) -> Result<(), Failure> {
        let dirty: Vec<Owned> = xs.iter().map(|x| x.dirty(self.s, FILL[1])).collect();
        for rev in [false, true] {
            let mut order: Vec<usize> = (0..xs.len()).collect();
            if rev {
                order.reverse();
            }
            let obs: Vec<Obs<'_>> = order.iter().map(|&i| dirty[i].obs()).collect();
            let got = self.call(&obs, FILL[0], 0, true)?;
            if let Some((&i, _)) = order.iter().zip(&got).find(|(i, g)| **g != alone[**i]) {
                let what = format!("row of observation {i} in a batch of {}", xs.len());
                return Err(fail(Check::Batch, i, what + " differs from it alone"));
            }
        }
        Ok(())
    }
}

/// Fails unless this test binary installed the checking allocator: one
/// allocation on an armed thread must be counted.
fn allocator_installed() -> Result<(), Failure> {
    let armed = gx_alloc::check::arm();
    drop(core::hint::black_box(std::boxed::Box::new(0u64)));
    match armed.disarm() {
        1 => Ok(()),
        k => Err(fail(
            Check::Allocator,
            0,
            format!("{k} counted for one allocation: install it (gx_alloc::install!(root))"),
        )),
    }
}

/// The digests of `m`'s outputs for the two [`fixed`] observations of `s`
/// (every head, its own cells, FNV-1a 64 over their little-endian bytes):
/// what a net's `GOLD` section carries.
pub fn gold(m: &dyn Model, s: &Schema) -> Result<[u64; 2], Failure> {
    allocator_installed()?;
    let mut run = Run {
        m,
        s,
        scratch: Scratch::new(m.info()),
        rep: Report::default(),
    };
    let a = run.eval(&fixed(s, 0), 0, 0)?;
    let b = run.eval(&fixed(s, 1), 0, 1)?;
    Ok([digest(&a), digest(&b)])
}

/// Checks model `m`, reading schema `s`'s encoder, over the [`fixed`]
/// observations and `more` (module doc).
pub fn check(m: &dyn Model, s: &Schema, more: &[Obs<'_>]) -> Result<Report, Failure> {
    allocator_installed()?;
    let info = m.info();
    if info.encoder != s.name || info.encoder_hash != s.hash() {
        let what = format!("model reads {} {:#x}", info.encoder, info.encoder_hash);
        return Err(fail(
            Check::Schema,
            0,
            what + &format!(", schema is {}", s.name),
        ));
    }
    let mut xs = vec![fixed(s, 0), fixed(s, 1)];
    xs.extend(more.iter().map(Owned::new));
    let mut run = Run {
        m,
        s,
        scratch: Scratch::new(info),
        rep: Report::default(),
    };
    let mut alone = Vec::with_capacity(xs.len());
    for (i, x) in xs.iter().enumerate() {
        x.obs()
            .check(s)
            .map_err(|e| fail(Check::Obs, i, format!("{e:?}")))?;
        let base = run.eval(x, 0, i)?;
        for fill in FILL {
            if run.eval(&x.dirty(s, fill), fill, i)? != base {
                let what = format!("garbage {fill:#x} past the row counts changed the output");
                return Err(fail(Check::PastRows, i, what));
            }
        }
        run.pot(x, &base, i)?;
        run.rotations(x, &base, i)?;
        alone.push(base);
        run.rep.observations += 1;
    }
    run.batches(&xs, &alone)?;
    if let Some(want) = info.gold {
        let have = [digest(&alone[0]), digest(&alone[1])];
        if have != want {
            let what = format!("golden digests {want:x?}, outputs {have:x?}");
            return Err(fail(Check::Gold, 0, what));
        }
        run.rep.gold = true;
    }
    Ok(run.rep)
}
