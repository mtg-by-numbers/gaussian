//! The fit: a corpus's records split by game, each sample's targets, a
//! seeded shuffle each epoch, float epochs then quantisation-aware ones,
//! and the export with its held-out report.
//!
//! Design: the nets plan's trainer section ("`gx-train fit`: one commit,
//! corpus and seed give one weight digest"); module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **One digest.** Every choice here is a function of the corpus and
//! [`Settings`] alone: the split hashes each game's seed and rotation, the
//! shuffle is a splitmix64 stream from the seed and the epoch, the weights
//! start at `Params::init(seed)` (or, warm, at the init [`fit_from`] is
//! given: a float checkpoint or a net file, `crate::init`), and every step is `batch::step`, the same
//! bits at any thread count and level. Neither the threads nor the level is
//! a setting that can change a weight.
//!
//! **Targets.** A sample's input is its record's observation through
//! `Input::new`, the only entry point. Its policy target is selected by
//! [`Policy`]: `visits` (the default), each option's share of the root visits;
//! `completed-q`, the Gumbel completed-Q improvement over the recorded prior
//! and option Q values; or `none` (value-only training). Its value target
//! is a share per seat row, read from the absolute seat the row's relative
//! seat names, by [`Value`]: `outcome` (the default), the game's final shares;
//! `root`, the search's root value per seat (negative parts as 0); `mix`, a
//! blend of the two; or `td`, truncated `TD(lambda, K)` over future decisions'
//! root values anchored to terminal shares. Each is normalised to sum to 1
//! over the rows; a sample with nothing to normalise (a stalled game's zero
//! shares, or a leaf/gated sample's zero visits) skips that head.

pub mod best;
mod sat;
mod target;
pub use sat::{CLAMPED_NAMES, Saturation};
pub use target::{
    COMPLETED_Q_SCALE, COMPLETED_Q_VISIT, Policy, TD_HORIZON, TD_LAMBDA, Value, outcome_target,
    policy_mask, policy_target, project_seats, td_game_targets, unleaf, value_target,
};
use target::{active_count, first_max_masked};

use crate::batch::{self, BatchWork, Sample};
use crate::corpus::{self, Corpus, CorpusMeta, Record};
use crate::export::{self, Agreement};
use crate::input::Input;
use crate::net::{self, Config, Target, Work};
use crate::optim::{self, Adam, Optim};
use crate::param::Params;
use crate::quant::Quant;
use crate::{Error, finite};
use gx_encode::rows::ROWS_2;
use gx_infer::kit::Owned;
use gx_infer::mlp::Dims;
use gx_infer::model::Obs;
use gx_infer::{Out, Scratch};
use gx_simd::Level;
use std::path::PathBuf;

/// Learning-rate schedule over the fit's epochs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LrDecay {
    /// Constant learning rate (`Settings::lr`).
    #[default]
    None,
    /// Cosine decay from `Settings::lr` at epoch 0 down to `0.01 * lr` at the
    /// final epoch.
    Cosine,
}

impl LrDecay {
    /// `none` or `cosine`.
    pub fn parse(s: &str) -> Option<LrDecay> {
        match s {
            "none" => Some(LrDecay::None),
            "cosine" => Some(LrDecay::Cosine),
            _ => None,
        }
    }

    /// The learning rate for 0-based `epoch` of `epochs`.
    pub fn lr(self, base: f32, epoch: u32, epochs: u32) -> f32 {
        match self {
            LrDecay::None => base,
            LrDecay::Cosine => {
                if epochs <= 1 {
                    return base;
                }
                let frac = f64::from(epoch) / f64::from(epochs - 1);
                let factor = 0.01 + 0.99 * 0.5 * (1.0 + (core::f64::consts::PI * frac).cos());
                (f64::from(base) * factor) as f32
            }
        }
    }
}

impl core::fmt::Display for LrDecay {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LrDecay::None => write!(f, "none"),
            LrDecay::Cosine => write!(f, "cosine"),
        }
    }
}

/// Every rule number of a fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The initial weights' and the shuffle's seed.
    pub seed: u64,
    /// Passes over the training samples.
    pub epochs: u32,
    /// The first epochs train the float pass; the rest train through the
    /// integer net (`Config::quant`), the net that is exported.
    pub float_epochs: u32,
    /// Samples a step; the last step of an epoch takes what is left.
    pub batch: usize,
    /// Adam's learning rate.
    pub lr: f32,
    /// Learning-rate decay schedule across epochs.
    pub lr_decay: LrDecay,
    /// Global-norm gradient clip (`0.0` disables clipping).
    pub grad_clip: f32,
    /// Decoupled AdamW weight decay (`0.0` disables).
    pub weight_decay: f32,
    /// The fraction of seeds held out (all rotations of a seed together), never trained.
    pub holdout: f64,
    /// Threads a step's shards run on: changes the time, never a weight.
    pub threads: usize,
    /// The value target.
    pub value: Value,
    /// The weight of the net leaf that scored the recorded searches: root
    /// values go back through that leaf's softmax ([`unleaf`]); 0 keeps them.
    pub root_leaf_weight: f32,
    /// The policy target.
    pub policy: Policy,
    /// Take the policy softmax over each record's marked root candidates only
    /// (unmarked records use all option rows).
    pub cand_mask: bool,
    /// The net's widths and card tables.
    pub dims: Dims,
    /// The net's shifts and the losses' weights (`quant` is the schedule's).
    pub net: Config,
    /// Held-out samples the post-fit report reads, at most.
    pub agree: usize,
    /// Held-out checks a pass ([`best`]; 0: the last step's weights).
    pub checks: u32,
}

impl Default for Settings {
    /// Seed 1; 8 epochs, the first 4 float; 256 samples a step; Adam at
    /// 1e-3; no lr decay or grad clip; a tenth of the games held out; one
    /// thread; the outcome target; `Config::default()`; 1,000 held-out
    /// samples reported.
    fn default() -> Settings {
        Settings {
            seed: 1,
            epochs: 8,
            float_epochs: 4,
            batch: 256,
            lr: 1e-3,
            lr_decay: LrDecay::None,
            grad_clip: 0.0,
            weight_decay: 0.0,
            holdout: 0.1,
            threads: 1,
            value: Value::Outcome,
            root_leaf_weight: 0.0,
            policy: Policy::Visits,
            cand_mask: true,
            dims: Dims::V1,
            net: Config::default(),
            agree: 1_000,
            checks: 0,
        }
    }
}

/// The next splitmix64 draw.
fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Whether `seed` (all of its rotations together) is held out at `fraction`:
/// a hash of `seed` alone, so a sample's side never depends on the files'
/// order, the fit's seed, or rotation (preventing cross-rotation leakage
/// between rotated games of the same initial deal).
pub fn held_out(seed: u64, fraction: f64) -> bool {
    let mut x = seed ^ 0x6865_6c64_6f75_7421;
    let u = (splitmix(&mut x) >> 11) as f64 / (1u64 << 53) as f64;
    u < fraction
}

/// `order` shuffled for `epoch` (Fisher-Yates over a splitmix64 stream from
/// `seed` and `epoch`, each draw scaled to its range by a 128-bit product).
pub fn shuffle(order: &mut [usize], seed: u64, epoch: u32) {
    let mut x = seed ^ u64::from(epoch).wrapping_mul(0xd1b5_4a32_d192_ed03);
    for i in (1..order.len()).rev() {
        let j = ((u128::from(splitmix(&mut x)) * (i as u128 + 1)) >> 64) as usize;
        order.swap(i, j);
    }
}

/// `r`'s value and policy targets over `x`'s seat and option rows, under
/// `value` and `policy` (`seats` seats a game, `one` pot units).
pub fn targets_with(
    r: &Record,
    x: &Input,
    seats: usize,
    one: u64,
    value: Value,
    policy: Policy,
) -> (Vec<f32>, Vec<f32>) {
    let v = value_target(r, x.seats, value, |row| {
        (usize::from(r.seat) + x.ids[row].unwrap_or(row)) % seats.max(1)
    });
    let p = policy_target(r, one, policy);
    (v.unwrap_or_default(), p.unwrap_or_default())
}

/// `r`'s value and visit-share policy targets over `x`'s seat and option rows.
pub fn targets(r: &Record, x: &Input, seats: usize, value: Value) -> (Vec<f32>, Vec<f32>) {
    targets_with(r, x, seats, 1, value, Policy::Visits)
}

/// `r`'s observation `x` through the front end, with its card keys when the
/// net has a card table; a record without keys is then refused.
fn input(s: &Settings, r: &Record, x: &Obs<'_>, seats: usize) -> Result<Input, Error> {
    match (s.dims.keyed(), r.keyed) {
        (false, _) => Input::new(x, seats),
        (true, true) => Input::keyed(x, seats),
        (true, false) => Err(Error::Input(
            "a card table needs card keys: record with --train-encoder rows/4",
        )),
    }
}

/// A corpus made ready: each record's input and targets, and its side.
#[derive(Clone, Debug)]
pub struct Data {
    /// Seat count of the corpus.
    pub seats: u8,
    /// Each record's input.
    pub inputs: Vec<Input>,
    /// Each record's value target (empty: none).
    pub value: Vec<Vec<f32>>,
    /// Each record's policy target (empty: none).
    pub policy: Vec<Vec<f32>>,
    /// Each record's candidate mask for the policy softmax (empty: all rows).
    pub policy_mask: Vec<Vec<bool>>,
    /// Indexes of the training records, in corpus order.
    pub train: Vec<usize>,
    /// Indexes of the held-out records, in corpus order.
    pub held: Vec<usize>,
    /// Each held-out record's game result a seat row (empty: none), in `held`
    /// order: what [`best`] reads, whatever the value target.
    pub results: Vec<Vec<f32>>,
    /// Samples from capped games recorded with an explicit no-winner outcome.
    pub no_winner: usize,
    /// Held-out observations, policy targets and candidate masks saved for
    /// [`report_data`] (at most `s.agree`), so the raw [`Corpus`] can be
    /// dropped before fit.
    agree_obs: Vec<(Owned, Vec<f32>, Vec<bool>)>,
}

impl Data {
    fn empty(seats: u8, cap: usize, agree: usize) -> Data {
        Data {
            seats,
            inputs: Vec::with_capacity(cap),
            value: Vec::with_capacity(cap),
            policy: Vec::with_capacity(cap),
            policy_mask: Vec::with_capacity(cap),
            train: Vec::new(),
            held: Vec::new(),
            results: Vec::new(),
            no_winner: 0,
            agree_obs: Vec::with_capacity(agree),
        }
    }

    fn push_one(
        &mut self,
        (r, td_abs): (&Record, Option<&[f64]>),
        x: Input,
        one: u64,
        s: &Settings,
        make_owned: impl FnOnce() -> Owned,
    ) {
        let i = self.inputs.len();
        let seats = usize::from(self.seats);
        let (mut v, p) = if matches!(s.value, Value::Td { .. }) {
            let v = td_abs
                .and_then(|abs| {
                    project_seats(abs, x.seats, |row| {
                        (usize::from(r.seat) + x.ids[row].unwrap_or(row)) % seats.max(1)
                    })
                })
                .unwrap_or_default();
            (v, policy_target(r, one, s.policy).unwrap_or_default())
        } else {
            targets_with(r, &x, seats, one, s.value, s.policy)
        };
        if s.root_leaf_weight > 0.0 && !matches!(s.value, Value::Td { .. }) {
            let plain = unleaf(r, one, s.root_leaf_weight);
            v = targets_with(&plain, &x, seats, one, s.value, Policy::None).0;
        }
        let held = held_out(r.seed, s.holdout);
        if held {
            let t = targets_with(r, &x, seats, one, Value::Outcome, Policy::None);
            self.results.push(t.0);
        }
        let pm = policy_mask(r, p.len(), s.cand_mask);
        self.no_winner += usize::from(r.is_no_winner());
        self.inputs.push(x);
        self.value.push(v);
        self.policy.push(p);
        self.policy_mask.push(pm);
        if held {
            if self.agree_obs.len() < s.agree {
                self.agree_obs.push((
                    make_owned(),
                    self.policy[i].clone(),
                    self.policy_mask[i].clone(),
                ));
            }
            self.held.push(i);
        } else {
            self.train.push(i);
        }
    }

    fn push_game(
        &mut self,
        game: &[Record],
        one: u64,
        s: &Settings,
        cells: &mut [i32],
    ) -> Result<(), Error> {
        let seats = usize::from(self.seats);
        let td = match s.value {
            Value::Td { lambda, horizon } => Some(td_game_targets(
                game,
                seats,
                one,
                s.root_leaf_weight,
                (lambda, horizon),
            )),
            _ => None,
        };
        for (pos, r) in game.iter().enumerate() {
            r.write_cells(cells);
            let obs = Obs {
                cells,
                rows: &r.rows,
                options: &r.options,
                n: r.n,
            };
            let x = input(s, r, &obs, seats)?;
            let td_abs = td.as_ref().and_then(|v| v[pos].as_deref());
            self.push_one((r, td_abs), x, one, s, || Owned {
                cells: cells.to_vec(),
                rows: r.rows.clone(),
                options: r.options.clone(),
                n: r.n,
            });
        }
        Ok(())
    }

    /// Share of records from capped games with an explicit no-winner outcome.
    pub fn no_winner_share(&self) -> f64 {
        let total = self.inputs.len();
        if total == 0 {
            0.0
        } else {
            self.no_winner as f64 / total as f64
        }
    }

    /// `c`'s records through the front end, under `s`; the first record the
    /// front end refuses is refused.
    pub fn new(c: &Corpus, s: &Settings) -> Result<Data, Error> {
        let mut d = Data::empty(c.seats, c.records.len(), s.agree.min(c.records.len()));
        let mut cells = vec![0i32; ROWS_2.cells()];
        for game in c
            .records
            .chunk_by(|a, b| a.seed == b.seed && a.rotation == b.rotation)
        {
            d.push_game(game, c.one, s, &mut cells)?;
        }
        Ok(d)
    }

    /// Like [`Data::new`], consuming `c` game by game so raw `i32` cells
    /// are freed as each compact `u7` [`Input`] is built.
    pub fn from_corpus(c: Corpus, s: &Settings) -> Result<Data, Error> {
        let one = c.one;
        let total = c.records.len();
        let mut d = Data::empty(c.seats, total, s.agree.min(total));
        let mut cells = vec![0i32; ROWS_2.cells()];
        let mut game: Vec<Record> = Vec::new();
        for r in c.records {
            if let Some(prev) = game.last()
                && (prev.seed != r.seed || prev.rotation != r.rotation)
            {
                d.push_game(&game, one, s, &mut cells)?;
                game.clear();
            }
            game.push(r);
        }
        if !game.is_empty() {
            d.push_game(&game, one, s, &mut cells)?;
        }
        Ok(d)
    }

    /// Streams `paths` one `.gxtrain` file at a time into compact `u7`
    /// [`Input`]s, reusing a single observation scratch buffer so raw `i32`
    /// records are never held in memory all at once.
    pub fn load_stream(paths: &[PathBuf], s: &Settings) -> Result<(CorpusMeta, Data), String> {
        let mut d = Data::empty(0, 0, s.agree);
        let mut cells = vec![0i32; ROWS_2.cells()];
        let meta = corpus::stream_games(paths, |seats, one, game| -> Result<(), Error> {
            d.seats = seats;
            d.push_game(game, one, s, &mut cells)
        })
        .map_err(|e| match e {
            Ok(refusal) => refusal.to_string(),
            Err(err) => format!("a record: {err}"),
        })?;
        Ok((meta, d))
    }

    /// Holds out every record of `other` (read with [`Settings::holdout`] 1)
    /// beside this corpus's own: an evaluation set the split cannot make,
    /// such as deck lists the training games never play.
    pub fn hold(&mut self, other: Data) -> Result<(), Error> {
        if other.seats != self.seats || !other.train.is_empty() {
            return Err(Error::Input("an evaluation corpus of other seats"));
        }
        let at = self.inputs.len();
        self.held.extend(other.held.iter().map(|i| at + i));
        self.inputs.extend(other.inputs);
        self.value.extend(other.value);
        self.policy.extend(other.policy);
        self.policy_mask.extend(other.policy_mask);
        self.results.extend(other.results);
        self.no_winner += other.no_winner;
        self.agree_obs.extend(other.agree_obs);
        Ok(())
    }

    fn sample(&self, i: usize) -> Sample<'_> {
        Sample {
            input: &self.inputs[i],
            target: Target {
                value: &self.value[i],
                policy: &self.policy[i],
                policy_mask: &self.policy_mask[i],
            },
        }
    }
}

/// Mean losses over samples, in `f64` (a report, never a weight).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mean {
    /// The value loss.
    pub value: f64,
    /// The policy loss.
    pub policy: f64,
}

/// Forward-only evaluation summary over a set of samples.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eval {
    /// Mean value and policy losses over samples carrying each target.
    pub loss: Mean,
    /// Decisions whose policy argmax matches the target's argmax, and total
    /// multi-option decisions compared.
    pub top1: (u32, u32),
    /// Clamped-layer saturation counts in [`CLAMPED_NAMES`] order.
    pub sat: [Saturation; 4],
}

/// One epoch's report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Epoch {
    /// From 1.
    pub epoch: u32,
    /// Whether it trained through the integer net.
    pub quant: bool,
    /// Learning rate used during this epoch.
    pub lr: f32,
    /// The training steps' mean losses, each before its step.
    pub train: Mean,
    /// The held-out mean losses after the epoch.
    pub held: Mean,
    /// Held-out policy top-1 accuracy `(correct, total)` after the epoch.
    pub held_top1: (u32, u32),
    /// Clamped-layer saturation stats on the held-out pass.
    pub sat: [Saturation; 4],
    /// The best check so far: its held-out loss and step.
    pub best: Option<(f64, usize)>,
}

/// Uniform-prediction cross-entropy baseline over `idx` (weighted by
/// `c.value` and `c.policy`, in the same units as [`Eval::loss`]).
pub fn uniform_baseline(c: &Config, d: &Data, idx: &[usize]) -> Mean {
    let (mut val, mut pol) = (0.0f64, 0.0f64);
    let (mut n_val, mut n_pol) = (0usize, 0usize);
    for &i in idx {
        let x = &d.inputs[i];
        if !d.value[i].is_empty() && x.seats > 0 {
            let t_sum: f64 = d.value[i].iter().map(|&v| f64::from(v)).sum();
            let base_i = if t_sum >= 1.0 - 1e-4 {
                (x.seats as f64).ln()
            } else {
                t_sum * (x.seats as f64).ln() + (1.0 - t_sum).max(0.0) / x.seats as f64
            };
            val += f64::from(c.value) * base_i;
            n_val += 1;
        }
        if !d.policy[i].is_empty() && x.opts > 0 {
            let k = active_count(&d.policy_mask[i], x.opts);
            if k > 0 {
                pol += f64::from(c.policy) * (k as f64).ln();
                n_pol += 1;
            }
        }
    }
    Mean {
        value: val / n_val.max(1) as f64,
        policy: pol / n_pol.max(1) as f64,
    }
}

/// Forward-only evaluation of `idx`'s samples under `p` (no backward pass):
/// mean losses, policy top-1 accuracy, and clamped-layer saturation stats.
pub fn eval_losses(
    lv: Level,
    c: &Config,
    p: &Params,
    d: &Data,
    idx: &[usize],
) -> Result<Eval, Error> {
    let q = if c.quant { Some(Quant::new(p)?) } else { None };
    let mut w = Work::default();
    let (mut val, mut pol) = (0.0f64, 0.0f64);
    let (mut n_val, mut n_pol) = (0usize, 0usize);
    let mut top1 = (0u32, 0u32);
    let mut sat = [Saturation::default(); 4];
    for &i in idx {
        let s = d.sample(i);
        let l = match &q {
            Some(q) => net::forward_quant(lv, c, q, s.input, &s.target, &mut w)?,
            None => net::forward(lv, c, p, s.input, &s.target, &mut w)?,
        };
        if !s.target.value.is_empty() {
            val += f64::from(l.value);
            n_val += 1;
        }
        if !s.target.policy.is_empty() {
            pol += f64::from(l.policy);
            n_pol += 1;
            if active_count(s.target.policy_mask, s.input.opts) >= 2 {
                top1.1 += 1;
                top1.0 += u32::from(
                    first_max_masked(&w.policy, s.target.policy_mask)
                        == first_max_masked(s.target.policy, s.target.policy_mask),
                );
            }
        }
        for (st, act) in sat.iter_mut().zip(w.clamped()) {
            st.observe(act);
        }
    }
    Ok(Eval {
        loss: Mean {
            value: val / n_val.max(1) as f64,
            policy: pol / n_pol.max(1) as f64,
        },
        top1,
        sat,
    })
}

/// Fits `d` under `s` at level `lv`, calling `each` after every epoch:
/// the weights. A step that is refused (a loss that is not finite) ends the
/// fit with its error.
pub fn fit(
    lv: Level,
    s: &Settings,
    d: &Data,
    each: &mut dyn FnMut(&Epoch),
) -> Result<Params, Error> {
    fit_from(lv, s, d, Params::init_of(s.dims, s.seed), each)
}

/// [`fit`] from the weights `p` (a warm start, `crate::init::load`) in
/// place of `Params::init(s.seed)`; the seed still draws the shuffle, and
/// Adam starts fresh. One corpus, settings and init give one digest at any
/// thread count and level.
pub fn fit_from(
    lv: Level,
    s: &Settings,
    d: &Data,
    mut p: Params,
    each: &mut dyn FnMut(&Epoch),
) -> Result<Params, Error> {
    if d.train.is_empty() {
        return Err(Error::Input("no training samples (every game held out?)"));
    }
    if !s.grad_clip.is_finite() || s.grad_clip < 0.0 {
        return Err(Error::Input("invalid grad clip"));
    }
    if !s.weight_decay.is_finite() || s.weight_decay < 0.0 {
        return Err(Error::Input("invalid weight decay"));
    }
    finite("init", &p.data)?;
    let mut opt = Adam::new(s.lr);
    opt.weight_decay = s.weight_decay;
    let mut bw = BatchWork::new(s.threads);
    let mut best = best::Best::new(s, d);
    let mut order = d.train.clone();
    let mut batch_buf: Vec<Sample<'_>> = Vec::with_capacity(s.batch.max(1));
    for e in 0..s.epochs {
        let c = Config {
            quant: e >= s.float_epochs,
            ..s.net
        };
        opt.lr = s.lr_decay.lr(s.lr, e, s.epochs);
        shuffle(&mut order, s.seed, e);
        let (mut val_sum, mut pol_sum) = (0.0f64, 0.0f64);
        let (mut n_val, mut n_pol) = (0usize, 0usize);
        for (i, chunk) in order.chunks(s.batch.max(1)).enumerate() {
            batch_buf.clear();
            batch_buf.extend(chunk.iter().map(|&i| d.sample(i)));
            let loss = batch::grad_with(lv, &c, &p, &batch_buf, s.threads, &mut bw)?;
            if s.grad_clip > 0.0 {
                optim::clip_grad(&mut bw.grad, s.grad_clip)?;
            }
            opt.step(lv, &mut p, &bw.grad)?;
            best.step(lv, i, &c, &p, d)?;
            let bv = batch_buf
                .iter()
                .filter(|x| !x.target.value.is_empty())
                .count();
            let bp = batch_buf
                .iter()
                .filter(|x| !x.target.policy.is_empty())
                .count();
            val_sum += f64::from(loss.value) * bv as f64;
            pol_sum += f64::from(loss.policy) * bp as f64;
            n_val += bv;
            n_pol += bp;
        }
        let ev = eval_losses(lv, &c, &p, d, &d.held)?;
        each(&Epoch {
            epoch: e + 1,
            quant: c.quant,
            lr: opt.lr,
            train: Mean {
                value: val_sum / n_val.max(1) as f64,
                policy: pol_sum / n_pol.max(1) as f64,
            },
            held: ev.loss,
            held_top1: ev.top1,
            sat: ev.sat,
            best: best.at(),
        });
    }
    Ok(best.take(p))
}

/// The post-fit report over the held-out samples.
#[derive(Clone, Debug)]
pub struct Report {
    /// The exported `gxnet/2` file.
    pub file: Vec<u8>,
    /// The integer pass against the loaded net.
    pub integer: Agreement,
    /// The float pass against the loaded net.
    pub float: Agreement,
    /// Held-out decisions whose net policy argmax is the search's most
    /// visited option, and decisions compared.
    pub top1: (u32, u32),
}

/// `p` exported as `name` (`export::export`, through the integer net) and
/// loaded back, and its agreement and policy argmax over at most `s.agree`
/// of `d`'s saved held-out records.
pub fn report_data(
    lv: Level,
    s: &Settings,
    d: &Data,
    p: &Params,
    name: &str,
) -> Result<Report, Error> {
    let cq = Config {
        quant: true,
        ..s.net
    };
    let file = export::export(&Quant::new(p)?, &cq, name, d.seats)?;
    let m = export::load(&file, lv)?;
    let xs: Vec<_> = d.agree_obs.iter().map(|(o, _, _)| o.obs()).collect();
    let integer = export::agreement(lv, &cq, p, true, m.as_ref(), &xs)?;
    let float = export::agreement(lv, &cq, p, false, m.as_ref(), &xs)?;
    let info = m.info();
    let pol = info.offset(1);
    let (mut sc, mut cells) = (Scratch::new(info), vec![0; info.out_cells()]);
    let mut top1 = (0, 0);
    for (x, (_, policy, mask)) in xs.iter().zip(&d.agree_obs) {
        let n = usize::from(x.n);
        if active_count(mask, n) < 2 || policy.len() != n {
            continue;
        }
        m.eval(x, info.all(), &mut sc, &mut Out { cells: &mut cells })
            .map_err(|_| Error::Input("the integer net refused an observation"))?;
        top1.1 += 1;
        top1.0 += u32::from(
            first_max_masked(&cells[pol..pol + n], mask) == first_max_masked(policy, mask),
        );
    }
    finite("weights", &p.data)?;
    Ok(Report {
        file,
        integer,
        float,
        top1,
    })
}

/// [`report_data`] taking the [`Corpus`] handle for compatibility.
pub fn report(
    lv: Level,
    s: &Settings,
    _c: &Corpus,
    d: &Data,
    p: &Params,
    name: &str,
) -> Result<Report, Error> {
    report_data(lv, s, d, p, name)
}
