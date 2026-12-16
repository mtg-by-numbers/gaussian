//! Compact dataset storage (`ObsArena` + flat target arenas) and streaming
//! loader for `attn/1` training and OOS evaluation.
//!
//! Instead of pre-materializing `Vec<InputV3>` and per-sample heap `Vec`s for
//! every target (~40 GB RSS at 2.35M samples), `AttnData` stores:
//! - compressed `rows/2` observations in a single flat byte arena (`ObsArena`),
//!   decoded and `rows/3`-encoded on the fly per worker thread into a reusable
//!   [`InputScratch`] (zero per-sample heap allocations during training/eval);
//! - seat-level targets (`value`, `outcome`, `place2`, `surv`, `lead4`) inline
//!   in fixed `[f32; 8]` arrays inside [`SampleTargets`];
//! - variable-length option targets (`policy`, `opt_q`, `opt_q_mask`) in flat
//!   arena `Vec`s indexed by `(offset: u32, len: u16)`.

use core::borrow::Borrow;
use std::collections::BTreeMap;
use std::path::PathBuf;

use gx_encode::facts::CardFacts;
use gx_encode::rows::v3::SEAT3_DIM;
use gx_infer::kit::Owned;
use gx_infer::model::Obs;

use crate::Error;
use crate::attn::fit::AttnSettings;
use crate::attn::input::{AttnTarget, InputScratch, InputV3};
use crate::corpus::{self, Corpus, CorpusMeta, Record};
use crate::fit::{
    Policy, Value, held_out, outcome_target, policy_mask, policy_target, project_seats,
    td_game_targets, value_target,
};

/// Maximum seats stored inline in [`SampleTargets`].
pub const MAX_SEATS: usize = 8;

mod arena;
pub use arena::{ObsArena, PackedObs, decode_i32s, encode_i32s};

/// Prepared per-sample targets and metadata for `attn/1` (zero heap allocs per sample).
#[derive(Clone, Copy, Debug)]
pub struct SampleTargets {
    /// Value training target (blended outcome + root when `val_mix > 0`).
    pub value: [f32; MAX_SEATS],
    pub value_len: u8,
    /// Pure game-outcome shares per seat row (for OOS Brier).
    pub outcome: [f32; MAX_SEATS],
    pub outcome_len: u8,
    /// `aux_place2` soft distribution per seat row.
    pub place2: [f32; MAX_SEATS],
    pub place2_len: u8,
    /// `aux_surv` survival fraction per seat row.
    pub surv: [f32; MAX_SEATS],
    pub surv_len: u8,
    /// `aux_lead4` `+4T` life+board lead delta per seat row.
    pub lead4: [f32; MAX_SEATS],
    pub lead4_len: u8,
    /// Offset into [`AttnData::policy_arena`].
    pub policy_off: u32,
    /// Length of policy slice in [`AttnData::policy_arena`].
    pub policy_len: u16,
    /// Offset into [`AttnData::opt_q_arena`] and [`AttnData::opt_q_mask_arena`].
    pub opt_q_off: u32,
    /// Length of `opt_q` / `opt_q_mask` slices.
    pub opt_q_len: u16,
    /// Turn number of this sample.
    pub turn: u32,
}

impl SampleTargets {
    #[inline]
    pub fn value(&self) -> &[f32] {
        &self.value[..usize::from(self.value_len)]
    }

    #[inline]
    pub fn outcome(&self) -> &[f32] {
        &self.outcome[..usize::from(self.outcome_len)]
    }

    #[inline]
    pub fn place2(&self) -> &[f32] {
        &self.place2[..usize::from(self.place2_len)]
    }

    #[inline]
    pub fn surv(&self) -> &[f32] {
        &self.surv[..usize::from(self.surv_len)]
    }

    #[inline]
    pub fn lead4(&self) -> &[f32] {
        &self.lead4[..usize::from(self.lead4_len)]
    }
}

/// Prepared dataset for `attn/1` training and OOS evaluation.
#[derive(Clone, Debug)]
pub struct AttnData {
    pub seats: u8,
    pub facts: Option<CardFacts>,
    pub obs: ObsArena,
    pub targets: Vec<SampleTargets>,
    pub policy_arena: Vec<f32>,
    /// Candidate mask per policy row, parallel to `policy_arena` (every row
    /// `true` when the record is unmarked or masking is off).
    pub policy_mask_arena: Vec<bool>,
    pub opt_q_arena: Vec<f32>,
    pub opt_q_mask_arena: Vec<bool>,
    pub train: Vec<usize>,
    pub held: Vec<usize>,
    /// Samples from capped games recorded with an explicit no-winner outcome.
    pub no_winner: usize,
    pub agree_obs: Vec<Owned>,
}

fn norm8(v: &[f64; MAX_SEATS], len: usize) -> Option<[f32; MAX_SEATS]> {
    let n = len.min(MAX_SEATS);
    let sum: f64 = v[..n].iter().sum();
    if sum > 0.0 {
        let mut out = [0.0f32; MAX_SEATS];
        for i in 0..n {
            out[i] = (v[i] / sum) as f32;
        }
        Some(out)
    } else {
        None
    }
}

/// Computes each absolute seat's life+board score from `InputV3`'s `u7` seat features.
fn abs_seat_scores(r: &Record, x: &InputV3, seats: usize) -> [(f32, bool); MAX_SEATS] {
    let mut out = [(0.0f32, true); MAX_SEATS];
    let cap = seats.min(MAX_SEATS);
    for row in 0..x.seats.min(MAX_SEATS) {
        let abs = (usize::from(r.seat) + x.seat_ids[row].unwrap_or(row)) % seats.max(1);
        let base = row * SEAT3_DIM;
        let life = f32::from(x.seat[base + 1]) / 127.0;
        let left = x.seat[base + 19] != 0;
        let power = f32::from(x.seat[base + 22]) / 127.0;
        let perms = f32::from(x.seat[base + 25]) / 127.0;
        let score = if left {
            0.0
        } else {
            life + 0.5 * power + 0.25 * perms
        };
        if abs < cap {
            out[abs] = (score, left);
        }
    }
    out
}

fn lead_scores(scores: &[(f32, bool); MAX_SEATS], seats: usize) -> [f32; MAX_SEATS] {
    let n = seats.min(MAX_SEATS);
    let mut leads = [0.0f32; MAX_SEATS];
    for i in 0..n {
        let mut other_sum = 0.0f32;
        let mut other_cnt = 0usize;
        for (j, &(sc, left)) in scores[..n].iter().enumerate() {
            if j != i && !left {
                other_sum += sc;
                other_cnt += 1;
            }
        }
        let other_mean = if other_cnt > 0 {
            other_sum / other_cnt as f32
        } else {
            0.0
        };
        leads[i] = scores[i].0 - other_mean;
    }
    leads
}

#[derive(Clone, Copy)]
enum SplitMode {
    Holdout(f64),
    Train,
    Eval,
}

#[derive(Clone, Copy)]
struct GameMeta {
    n_seats: u8,
    n_opts: u16,
    seat_ids: [u8; MAX_SEATS],
    lead_now: [f32; MAX_SEATS],
}

/// Reusable scratch state while ingesting games into [`AttnData`].
struct IngestWork {
    sc: InputScratch,
    meta: Vec<GameMeta>,
}

impl IngestWork {
    fn new() -> Self {
        IngestWork {
            sc: InputScratch::default(),
            meta: Vec::new(),
        }
    }
}

fn ingest_game<R: Borrow<Record>>(
    data: &mut AttnData,
    records: &[R],
    one: u64,
    s: &AttnSettings,
    mode: SplitMode,
    work: &mut IngestWork,
) -> Result<(), Error> {
    let stride = s.stride;
    if stride == 0 {
        return Err(Error::Input("stride must be positive"));
    }
    if data.facts.is_some() && records.iter().any(|r| r.borrow().keyed) {
        // Facts are looked up by program card number, which rows/4 replaces.
        return Err(Error::Input("card facts need a rows/2 corpus, not rows/4"));
    }
    work.meta.clear();
    work.meta.reserve(records.len());
    game_meta(data, records, work)?;

    let one_f = (one.max(1)) as f64;
    let td = match s.resolved_value() {
        Value::Td { lambda, horizon } => Some(td_game_targets(
            records,
            usize::from(data.seats),
            one,
            0.0,
            (lambda, horizon),
        )),
        _ => None,
    };

    // Pass 2: store kept samples compactly (stride filters training samples per game).
    for (pos, r) in records.iter().enumerate() {
        let r = r.borrow();
        let is_held = match mode {
            SplitMode::Holdout(frac) => held_out(r.seed, frac),
            SplitMode::Train => false,
            SplitMode::Eval => true,
        };
        if !is_held && pos % stride != 0 {
            continue;
        }
        let td_abs = td.as_ref().and_then(|v| v[pos].as_deref());
        ingest_sample(
            data,
            (records, pos),
            one,
            one_f,
            s,
            (is_held, td_abs),
            &work.meta,
        )?;
    }
    Ok(())
}

/// Pass 1: encodes each record into `work`'s scratch, to validate it and to
/// keep its seat ids, option count and `+4T` lead scores in `work.meta`.
fn game_meta<R: Borrow<Record>>(
    data: &AttnData,
    records: &[R],
    work: &mut IngestWork,
) -> Result<(), Error> {
    let seats = usize::from(data.seats);
    for r in records {
        let r = r.borrow();
        r.write_cells(&mut work.sc.cells);
        let obs = Obs {
            cells: &work.sc.cells,
            rows: &r.rows,
            options: &r.options,
            n: r.n,
        };
        work.sc
            .input
            .encode_into(&obs, seats, data.facts.as_ref(), &mut work.sc.groups)?;
        let x = &work.sc.input;
        let mut seat_ids = [u8::MAX; MAX_SEATS];
        for (row, slot) in seat_ids.iter_mut().enumerate().take(x.seats.min(MAX_SEATS)) {
            if let Some(id) = x.seat_ids[row] {
                *slot = id as u8;
            }
        }
        let sc = abs_seat_scores(r, x, seats);
        let lead_now = lead_scores(&sc, seats);
        work.meta.push(GameMeta {
            n_seats: x.seats.min(MAX_SEATS) as u8,
            n_opts: x.opts as u16,
            seat_ids,
            lead_now,
        });
    }
    Ok(())
}

/// Pass 2 for the record at `pos`: its targets into the arenas and inline
/// arrays, its observation into `data.obs`, its index into the held or train
/// list.
fn ingest_sample<R: Borrow<Record>>(
    data: &mut AttnData,
    (records, pos): (&[R], usize),
    one: u64,
    one_f: f64,
    s: &AttnSettings,
    (is_held, td_abs): (bool, Option<&[f64]>),
    meta: &[GameMeta],
) -> Result<(), Error> {
    let r = records[pos].borrow();
    let seats = usize::from(data.seats);
    let gm = meta[pos];
    let m = usize::from(gm.n_seats);
    let n_opts = usize::from(gm.n_opts);
    let abs_at = |row: usize| {
        let rel = if gm.seat_ids[row] == u8::MAX {
            row
        } else {
            usize::from(gm.seat_ids[row])
        };
        (usize::from(r.seat) + rel) % seats.max(1)
    };

    let (outcome_opt, value_opt) = value_targets(r, m, s.resolved_value(), td_abs, &abs_at);
    let (policy_off, policy_len) = push_policy(data, r, one, (s.policy, s.cand_mask))?;
    let (place2, place2_len) = place2_target(r, (m, seats), &abs_at);
    let (surv, surv_len) = surv_target(r, (m, seats), &abs_at);
    let (lead4, lead4_len) = lead4_target((records, pos), meta, m, &abs_at);
    let (opt_q_off, opt_q_len) = push_opt_q(data, r, n_opts, one_f)?;

    data.obs.push(r)?;
    data.no_winner += usize::from(r.is_no_winner());
    let idx = data.targets.len();
    data.targets.push(SampleTargets {
        value: value_opt.unwrap_or([0.0; MAX_SEATS]),
        value_len: if value_opt.is_some() { m as u8 } else { 0 },
        outcome: outcome_opt.unwrap_or([0.0; MAX_SEATS]),
        outcome_len: if outcome_opt.is_some() { m as u8 } else { 0 },
        place2,
        place2_len,
        surv,
        surv_len,
        lead4,
        lead4_len,
        policy_off,
        policy_len,
        opt_q_off,
        opt_q_len,
        turn: r.turn,
    });

    if is_held {
        if data.agree_obs.len() < s.agree {
            data.agree_obs.push(r.obs());
        }
        data.held.push(idx);
    } else {
        data.train.push(idx);
    }
    Ok(())
}

/// Packs `v` (up to `MAX_SEATS`) into an inline `[f32; MAX_SEATS]` array.
fn pack8(v: Option<Vec<f32>>) -> Option<[f32; MAX_SEATS]> {
    let v = v?;
    let mut out = [0.0f32; MAX_SEATS];
    let n = v.len().min(MAX_SEATS);
    out[..n].copy_from_slice(&v[..n]);
    Some(out)
}

/// The outcome shares and the value target under `value` of `m` seat rows,
/// each normalised, when present.
fn value_targets(
    r: &Record,
    m: usize,
    value: Value,
    td_abs: Option<&[f64]>,
    abs_at: &impl Fn(usize) -> usize,
) -> (Option<[f32; MAX_SEATS]>, Option<[f32; MAX_SEATS]>) {
    let outcome_opt = pack8(outcome_target(r, m, abs_at));
    let value_opt = match value {
        Value::Outcome => outcome_opt,
        Value::Td { .. } => pack8(td_abs.and_then(|abs| project_seats(abs, m, abs_at))),
        _ => pack8(value_target(r, m, value, abs_at)),
    };
    (outcome_opt, value_opt)
}

/// Pushes the record's policy distribution under `policy` onto the policy
/// arena; its offset and length (`0` when absent).
fn push_policy(
    data: &mut AttnData,
    r: &Record,
    one: u64,
    (policy, cand_mask): (Policy, bool),
) -> Result<(u32, u16), Error> {
    let policy_off = u32::try_from(data.policy_arena.len())
        .map_err(|_| Error::Input("policy_arena offset overflow"))?;
    let policy_len = if let Some(p) = policy_target(r, one, policy) {
        data.policy_arena.extend_from_slice(&p);
        let mask = policy_mask(r, p.len(), cand_mask);
        if mask.is_empty() {
            data.policy_mask_arena.resize(data.policy_arena.len(), true);
        } else {
            data.policy_mask_arena.extend_from_slice(&mask);
        }
        u16::try_from(p.len()).map_err(|_| Error::Input("policy length exceeds u16"))?
    } else {
        0
    };
    Ok((policy_off, policy_len))
}

/// The `aux_place2` soft distribution over `m` seat rows, when the record
/// has placings.
fn place2_target(
    r: &Record,
    (m, seats): (usize, usize),
    abs_at: &impl Fn(usize) -> usize,
) -> ([f32; MAX_SEATS], u8) {
    if r.place2.len() >= seats && r.place2.iter().any(|&p| p > 0) {
        let max_p = (2 * seats) as f64;
        let mut raw = [0.0f64; MAX_SEATS];
        for (row, slot) in raw.iter_mut().enumerate().take(m) {
            let p2 = r.place2.get(abs_at(row)).copied().unwrap_or(0);
            *slot = if p2 == 0 {
                0.0
            } else {
                (max_p - f64::from(p2)).max(0.0)
            };
        }
        match norm8(&raw, m) {
            Some(arr) => (arr, m as u8),
            None => ([0.0; MAX_SEATS], 0),
        }
    } else {
        ([0.0; MAX_SEATS], 0)
    }
}

/// The `aux_surv` survival fraction of `m` seat rows, when the game ends
/// after this turn and the record has leaving turns.
fn surv_target(
    r: &Record,
    (m, seats): (usize, usize),
    abs_at: &impl Fn(usize) -> usize,
) -> ([f32; MAX_SEATS], u8) {
    if r.end_turn > r.turn && r.left.len() >= seats {
        let span = (r.end_turn - r.turn) as f32;
        let mut arr = [0.0f32; MAX_SEATS];
        for (row, slot) in arr.iter_mut().enumerate().take(m) {
            let lt = r.left.get(abs_at(row)).copied().unwrap_or(0);
            let end_s = if lt == 0 { r.end_turn } else { lt };
            *slot = (end_s.saturating_sub(r.turn) as f32 / span).clamp(0.0, 1.0);
        }
        (arr, m as u8)
    } else {
        ([0.0; MAX_SEATS], 0)
    }
}

/// The `aux_lead4` target of `m` seat rows: the `+4T` lead delta against the
/// game's first record at least four turns later, when there is one.
fn lead4_target<R: Borrow<Record>>(
    (records, pos): (&[R], usize),
    meta: &[GameMeta],
    m: usize,
    abs_at: &impl Fn(usize) -> usize,
) -> ([f32; MAX_SEATS], u8) {
    let r = records[pos].borrow();
    if let Some(j) =
        (pos + 1..records.len()).find(|&k| records[k].borrow().turn >= r.turn.saturating_add(4))
    {
        let mut arr = [0.0f32; MAX_SEATS];
        let now = meta[pos].lead_now;
        let fut = meta[j].lead_now;
        for (row, slot) in arr.iter_mut().enumerate().take(m) {
            let a = abs_at(row);
            *slot = (fut[a] - now[a]).clamp(-2.0, 2.0);
        }
        (arr, m as u8)
    } else {
        ([0.0; MAX_SEATS], 0)
    }
}

/// Pushes the record's option values (scaled by `one_f`) and their visited
/// mask onto the `opt_q` arenas; the offset and length (`0` unless every
/// option has a value and a visit count).
fn push_opt_q(
    data: &mut AttnData,
    r: &Record,
    n_opts: usize,
    one_f: f64,
) -> Result<(u32, u16), Error> {
    let opt_q_off = u32::try_from(data.opt_q_arena.len())
        .map_err(|_| Error::Input("opt_q_arena offset overflow"))?;
    let opt_q_len = if r.opt_q.len() == n_opts && r.visits.len() == n_opts && n_opts > 0 {
        for (&q, &v) in r.opt_q.iter().zip(&r.visits) {
            data.opt_q_arena
                .push((q as f64 / one_f).clamp(-1.0, 1.0) as f32);
            data.opt_q_mask_arena.push(v > 0);
        }
        u16::try_from(n_opts).map_err(|_| Error::Input("opt_q length exceeds u16"))?
    } else {
        0
    };
    Ok((opt_q_off, opt_q_len))
}

fn ingest_slice(
    data: &mut AttnData,
    records: &[Record],
    one: u64,
    s: &AttnSettings,
    mode: SplitMode,
    work: &mut IngestWork,
) -> Result<(), Error> {
    let mut by_game: BTreeMap<(u64, u8), Vec<usize>> = BTreeMap::new();
    let mut order: Vec<(u64, u8)> = Vec::new();
    for (idx, r) in records.iter().enumerate() {
        let key = (r.seed, r.rotation);
        by_game
            .entry(key)
            .or_insert_with(|| {
                order.push(key);
                Vec::new()
            })
            .push(idx);
    }
    let mut refs = Vec::new();
    for key in order {
        let idxs = &by_game[&key];
        refs.clear();
        refs.extend(idxs.iter().map(|&i| &records[i]));
        ingest_game(data, &refs, one, s, mode, work)?;
    }
    Ok(())
}

impl AttnData {
    fn empty(seats: u8, facts: Option<CardFacts>, agree: usize) -> Self {
        AttnData {
            seats,
            facts,
            obs: ObsArena::default(),
            targets: Vec::new(),
            policy_arena: Vec::new(),
            policy_mask_arena: Vec::new(),
            opt_q_arena: Vec::new(),
            opt_q_mask_arena: Vec::new(),
            train: Vec::new(),
            held: Vec::new(),
            no_winner: 0,
            agree_obs: Vec::with_capacity(agree.min(4096)),
        }
    }

    /// Builds `AttnData` from a single corpus using `s.holdout` seed-hash split.
    pub fn from_corpus(
        c: &Corpus,
        s: &AttnSettings,
        facts: Option<&CardFacts>,
    ) -> Result<AttnData, Error> {
        let mut data = AttnData::empty(c.seats, facts.cloned(), s.agree);
        let mut work = IngestWork::new();
        ingest_slice(
            &mut data,
            &c.records,
            c.one,
            s,
            SplitMode::Holdout(s.holdout),
            &mut work,
        )?;
        Ok(data)
    }

    /// Builds `AttnData` from explicit disjoint train and OOS eval corpora.
    pub fn from_split(
        train_c: &Corpus,
        eval_c: &Corpus,
        s: &AttnSettings,
        facts: Option<&CardFacts>,
    ) -> Result<AttnData, Error> {
        if train_c.seats != eval_c.seats {
            return Err(Error::Input("train and eval corpora differ in seat count"));
        }
        let mut data = AttnData::empty(train_c.seats, facts.cloned(), s.agree);
        let mut work = IngestWork::new();
        ingest_slice(
            &mut data,
            &train_c.records,
            train_c.one,
            s,
            SplitMode::Train,
            &mut work,
        )?;
        ingest_slice(
            &mut data,
            &eval_c.records,
            eval_c.one,
            s,
            SplitMode::Eval,
            &mut work,
        )?;
        Ok(data)
    }

    /// Streams `.gxtrain` files directly into compact `AttnData` without
    /// materializing `Corpus` (`Vec<Record>`) in memory.
    pub fn load_stream(
        paths: &[PathBuf],
        s: &AttnSettings,
        facts: Option<CardFacts>,
    ) -> Result<(CorpusMeta, AttnData), String> {
        let mut data = AttnData::empty(0, facts, s.agree);
        let mut work = IngestWork::new();
        let meta = corpus::stream_games(paths, |seats, one, game| -> Result<(), Error> {
            if data.seats == 0 {
                data.seats = seats;
            }
            ingest_game(
                &mut data,
                game,
                one,
                s,
                SplitMode::Holdout(s.holdout),
                &mut work,
            )
        })
        .map_err(|e| match e {
            Ok(r) => r.to_string(),
            Err(e) => format!("a record: {e}"),
        })?;
        data.seats = meta.seats;
        Ok((meta, data))
    }

    /// Streams explicit train and OOS eval `.gxtrain` files directly into
    /// compact `AttnData` without materializing `Corpus` (`Vec<Record>`) in memory.
    pub fn load_split_stream(
        train_paths: &[PathBuf],
        eval_paths: &[PathBuf],
        s: &AttnSettings,
        facts: Option<CardFacts>,
    ) -> Result<(CorpusMeta, CorpusMeta, AttnData), String> {
        let mut data = AttnData::empty(0, facts, s.agree);
        let mut work = IngestWork::new();
        let tr_meta = corpus::stream_games(train_paths, |seats, one, game| -> Result<(), Error> {
            if data.seats == 0 {
                data.seats = seats;
            }
            ingest_game(&mut data, game, one, s, SplitMode::Train, &mut work)
        })
        .map_err(|e| match e {
            Ok(r) => r.to_string(),
            Err(e) => format!("a record: {e}"),
        })?;
        data.seats = tr_meta.seats;

        let ev_meta = corpus::stream_games(eval_paths, |seats, one, game| -> Result<(), Error> {
            if seats != data.seats {
                return Err(Error::Input("train and eval corpora differ in seat count"));
            }
            ingest_game(&mut data, game, one, s, SplitMode::Eval, &mut work)
        })
        .map_err(|e| match e {
            Ok(r) => r.to_string(),
            Err(e) => format!("a record: {e}"),
        })?;
        Ok((tr_meta, ev_meta, data))
    }

    /// Decodes sample `idx` and encodes `rows/3` into `sc.input` (zero allocs after warm-up).
    #[inline]
    pub fn encode_sample(&self, idx: usize, sc: &mut InputScratch) -> Result<(), Error> {
        self.obs
            .encode_into(idx, usize::from(self.seats), self.facts.as_ref(), sc)
    }

    /// Policy slice for sample target `t`.
    #[inline]
    pub fn policy_slice(&self, t: &SampleTargets) -> &[f32] {
        let off = t.policy_off as usize;
        let len = usize::from(t.policy_len);
        &self.policy_arena[off..off + len]
    }

    /// Candidate mask for sample target `t`'s policy rows.
    #[inline]
    pub fn policy_mask_slice(&self, t: &SampleTargets) -> &[bool] {
        let off = t.policy_off as usize;
        let len = usize::from(t.policy_len);
        &self.policy_mask_arena[off..off + len]
    }

    /// `(opt_q, opt_q_mask)` slices for sample target `t`.
    #[inline]
    pub fn opt_q_slice(&self, t: &SampleTargets) -> (&[f32], &[bool]) {
        let off = t.opt_q_off as usize;
        let len = usize::from(t.opt_q_len);
        (
            &self.opt_q_arena[off..off + len],
            &self.opt_q_mask_arena[off..off + len],
        )
    }

    /// Borrows `AttnTarget` for sample `idx` without allocating.
    #[inline]
    pub fn target_ref(&self, idx: usize, drop_seed: Option<u64>) -> AttnTarget<'_> {
        let t = &self.targets[idx];
        let (opt_q, opt_q_mask) = self.opt_q_slice(t);
        AttnTarget {
            value: t.value(),
            policy: self.policy_slice(t),
            policy_mask: self.policy_mask_slice(t),
            place2: t.place2(),
            surv: t.surv(),
            lead4: t.lead4(),
            opt_q,
            opt_q_mask,
            drop_seed,
        }
    }

    /// Share of ingested samples from capped games with an explicit no-winner outcome.
    pub fn no_winner_share(&self) -> f64 {
        let total = self.train.len() + self.held.len();
        if total == 0 {
            0.0
        } else {
            self.no_winner as f64 / total as f64
        }
    }

    /// Approximate heap bytes owned by `AttnData` (excluding `CardFacts` and `agree_obs`).
    pub fn mem_bytes(&self) -> usize {
        self.obs.mem_bytes()
            + self.targets.capacity() * core::mem::size_of::<SampleTargets>()
            + self.policy_arena.capacity() * core::mem::size_of::<f32>()
            + self.policy_mask_arena.capacity() * core::mem::size_of::<bool>()
            + self.opt_q_arena.capacity() * core::mem::size_of::<f32>()
            + self.opt_q_mask_arena.capacity() * core::mem::size_of::<bool>()
            + (self.train.capacity() + self.held.capacity()) * core::mem::size_of::<usize>()
    }
}
