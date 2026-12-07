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
use gx_encode::rows::ROWS_2;
use gx_encode::rows::v3::SEAT3_DIM;
use gx_infer::kit::Owned;
use gx_infer::model::Obs;

use crate::Error;
use crate::attn::fit::AttnSettings;
use crate::attn::input::{AttnTarget, InputScratch, InputV3};
use crate::corpus::{self, Corpus, CorpusMeta, Record};
use crate::fit::held_out;

/// Maximum seats stored inline in [`SampleTargets`].
pub const MAX_SEATS: usize = 8;

/// Lossless zero-run + small-int varint encoder for `rows/2` `i32` slices.
///
/// Tag byte layout:
/// - `0x00..=0x3F`: run of `1..=64` zeros (`tag + 1`)
/// - `0x40..=0x7F`: inline signed integer in `-32..=31` (`tag - 96`)
/// - `0x80..=0xBF`: 2-byte unsigned integer in `0..=16383` (`((tag & 0x3F) << 8) | next`)
/// - `0xC0`: 4-byte little-endian `i32` follows
pub fn encode_i32s(src: &[i32], dst: &mut Vec<u8>) {
    let mut i = 0;
    while i < src.len() {
        let v = src[i];
        if v == 0 {
            let mut run = 1usize;
            while run < 64 && i + run < src.len() && src[i + run] == 0 {
                run += 1;
            }
            dst.push((run - 1) as u8);
            i += run;
        } else if (-32..=31).contains(&v) {
            dst.push((v + 96) as u8);
            i += 1;
        } else if (0..=16_383).contains(&v) {
            dst.push(0x80 | ((v >> 8) as u8));
            dst.push((v & 0xFF) as u8);
            i += 1;
        } else {
            dst.push(0xC0);
            dst.extend_from_slice(&v.to_le_bytes());
            i += 1;
        }
    }
}

/// Decodes bytes written by [`encode_i32s`] into `dst` (reusing its capacity).
pub fn decode_i32s(src: &[u8], dst: &mut Vec<i32>) -> Result<(), Error> {
    dst.clear();
    let mut i = 0;
    while i < src.len() {
        let b = src[i];
        i += 1;
        if b < 0x40 {
            dst.resize(dst.len() + usize::from(b) + 1, 0);
        } else if b < 0x80 {
            dst.push(i32::from(b) - 96);
        } else if b < 0xC0 {
            let lo = *src
                .get(i)
                .ok_or(Error::Input("truncated 2-byte varint in ObsArena"))?;
            i += 1;
            dst.push((i32::from(b & 0x3F) << 8) | i32::from(lo));
        } else {
            let b0 = *src
                .get(i)
                .ok_or(Error::Input("truncated i32 in ObsArena"))?;
            let b1 = *src
                .get(i + 1)
                .ok_or(Error::Input("truncated i32 in ObsArena"))?;
            let b2 = *src
                .get(i + 2)
                .ok_or(Error::Input("truncated i32 in ObsArena"))?;
            let b3 = *src
                .get(i + 3)
                .ok_or(Error::Input("truncated i32 in ObsArena"))?;
            i += 4;
            dst.push(i32::from_le_bytes([b0, b1, b2, b3]));
        }
    }
    Ok(())
}

/// Per-sample header inside [`ObsArena`] (32 bytes, zero heap allocations).
#[derive(Clone, Copy, Debug)]
pub struct PackedObs {
    /// Byte offset into `ObsArena::buf` where compressed `cells` begin.
    pub off: u64,
    /// Compressed byte length of packed `cells`.
    pub cells_bytes: u32,
    /// Compressed byte length of `options` (stored immediately after `cells`).
    pub opts_bytes: u32,
    /// `ROWS_2` block row counts (`[game, seats, objects, targets]`).
    pub rows: [u16; 4],
    /// Option row count.
    pub n_opts: u16,
}

/// Flat arena storing compressed `rows/2` observations for all kept samples.
#[derive(Clone, Debug, Default)]
pub struct ObsArena {
    buf: Vec<u8>,
    samples: Vec<PackedObs>,
}

impl ObsArena {
    /// Appends `r`'s packed `rows/2` observation into the arena.
    pub fn push(&mut self, r: &Record) -> Result<(), Error> {
        if r.rows.len() != ROWS_2.blocks.len() {
            return Err(Error::Input("a record whose block count is not rows/2"));
        }
        let off = u64::try_from(self.buf.len())
            .map_err(|_| Error::Input("ObsArena byte offset overflow"))?;
        let start = self.buf.len();
        encode_i32s(&r.cells, &mut self.buf);
        let mid = self.buf.len();
        encode_i32s(&r.options, &mut self.buf);
        let end = self.buf.len();
        let cells_bytes = u32::try_from(mid - start)
            .map_err(|_| Error::Input("observation cells exceed u32 bytes"))?;
        let opts_bytes = u32::try_from(end - mid)
            .map_err(|_| Error::Input("observation options exceed u32 bytes"))?;
        self.samples.push(PackedObs {
            off,
            cells_bytes,
            opts_bytes,
            rows: [r.rows[0], r.rows[1], r.rows[2], r.rows[3]],
            n_opts: r.n,
        });
        Ok(())
    }

    /// Number of stored observations.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether the arena holds zero observations.
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Decodes observation `idx` and encodes `rows/3` into `sc.input` without
    /// per-sample heap allocations (after warm-up).
    pub fn encode_into(
        &self,
        idx: usize,
        max_seats: usize,
        facts: Option<&CardFacts>,
        sc: &mut InputScratch,
    ) -> Result<(), Error> {
        let p = self.samples[idx];
        let off = p.off as usize;
        let mid = off + p.cells_bytes as usize;
        let end = mid + p.opts_bytes as usize;
        decode_i32s(&self.buf[off..mid], &mut sc.packed_cells)?;
        decode_i32s(&self.buf[mid..end], &mut sc.options)?;

        sc.cells.resize(ROWS_2.cells(), 0);
        sc.cells.fill(0);
        let mut at = 0usize;
        for (bi, (b, &r)) in ROWS_2.blocks.iter().zip(&p.rows).enumerate() {
            let n = b.width() * usize::from(r);
            let src = sc.packed_cells.get(at..at + n).unwrap_or(&[]);
            if let Some(dst) = sc
                .cells
                .get_mut(ROWS_2.offset(bi)..ROWS_2.offset(bi) + src.len())
            {
                dst.copy_from_slice(src);
            }
            at += n;
        }

        let obs = Obs {
            cells: &sc.cells,
            rows: &p.rows,
            options: &sc.options,
            n: p.n_opts,
        };
        sc.input.encode_into(&obs, max_seats, facts, &mut sc.groups)
    }

    /// Approximate heap bytes owned by this arena.
    pub fn mem_bytes(&self) -> usize {
        self.buf.capacity() + self.samples.capacity() * core::mem::size_of::<PackedObs>()
    }
}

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
    pub opt_q_arena: Vec<f32>,
    pub opt_q_mask_arena: Vec<bool>,
    pub train: Vec<usize>,
    pub held: Vec<usize>,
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
    let seats = usize::from(data.seats);
    let stride = s.stride;
    if stride == 0 {
        return Err(Error::Input("stride must be positive"));
    }
    work.meta.clear();
    work.meta.reserve(records.len());

    // Pass 1: encode each record into reusable scratch to validate & compute +4T lead scores.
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

    let one_f = (one.max(1)) as f64;
    let val_mix = s.cfg.val_mix;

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
        let gm = work.meta[pos];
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

        let mut raw_out = [0.0f64; MAX_SEATS];
        let mut raw_root = [0.0f64; MAX_SEATS];
        for row in 0..m {
            let a = abs_at(row);
            raw_out[row] = r.shares.get(a).map_or(0.0, |&v| v as f64);
            raw_root[row] = r.root.get(a).map_or(0.0, |&v| v.max(0) as f64);
        }
        let outcome_opt = norm8(&raw_out, m);
        let root_opt = norm8(&raw_root, m);
        let value_opt = match (outcome_opt, root_opt) {
            (Some(o), Some(q)) if val_mix > 0.0 => {
                let w_root = f64::from(val_mix.clamp(0.0, 1.0));
                let w_out = 1.0 - w_root;
                let mut blended = [0.0f64; MAX_SEATS];
                for row in 0..m {
                    blended[row] = f64::from(o[row]) * w_out + f64::from(q[row]) * w_root;
                }
                norm8(&blended, m)
            }
            (Some(o), _) => Some(o),
            (None, Some(q)) => Some(q),
            (None, None) => None,
        };

        // Policy arena slice.
        let policy_off = u32::try_from(data.policy_arena.len())
            .map_err(|_| Error::Input("policy_arena offset overflow"))?;
        let visit_sum: f64 = r.visits.iter().map(|&v| f64::from(v)).sum();
        let policy_len = if visit_sum > 0.0 {
            for &v in &r.visits {
                data.policy_arena.push((f64::from(v) / visit_sum) as f32);
            }
            u16::try_from(r.visits.len()).map_err(|_| Error::Input("policy length exceeds u16"))?
        } else {
            0
        };

        // aux_place2 inline.
        let (place2, place2_len) = if r.place2.len() >= seats && r.place2.iter().any(|&p| p > 0) {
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
        };

        // aux_surv inline.
        let (surv, surv_len) = if r.end_turn > r.turn && r.left.len() >= seats {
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
        };

        // aux_lead4 inline (+4T lead delta within this game).
        let (lead4, lead4_len) = if let Some(j) =
            (pos + 1..records.len()).find(|&k| records[k].borrow().turn >= r.turn.saturating_add(4))
        {
            let mut arr = [0.0f32; MAX_SEATS];
            let now = work.meta[pos].lead_now;
            let fut = work.meta[j].lead_now;
            for (row, slot) in arr.iter_mut().enumerate().take(m) {
                let a = abs_at(row);
                *slot = (fut[a] - now[a]).clamp(-2.0, 2.0);
            }
            (arr, m as u8)
        } else {
            ([0.0; MAX_SEATS], 0)
        };

        // aux_opt_q arena slice.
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

        data.obs.push(r)?;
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
    }
    Ok(())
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
            opt_q_arena: Vec::new(),
            opt_q_mask_arena: Vec::new(),
            train: Vec::new(),
            held: Vec::new(),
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
            place2: t.place2(),
            surv: t.surv(),
            lead4: t.lead4(),
            opt_q,
            opt_q_mask,
            drop_seed,
        }
    }

    /// Approximate heap bytes owned by `AttnData` (excluding `CardFacts` and `agree_obs`).
    pub fn mem_bytes(&self) -> usize {
        self.obs.mem_bytes()
            + self.targets.capacity() * core::mem::size_of::<SampleTargets>()
            + self.policy_arena.capacity() * core::mem::size_of::<f32>()
            + self.opt_q_arena.capacity() * core::mem::size_of::<f32>()
            + self.opt_q_mask_arena.capacity() * core::mem::size_of::<bool>()
            + (self.train.capacity() + self.held.capacity()) * core::mem::size_of::<usize>()
    }
}
