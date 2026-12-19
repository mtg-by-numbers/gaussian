//! The compressed observation store of [`super::AttnData`]: the `rows/2` `i32`
//! codec and [`ObsArena`], which decodes and `rows/3`-encodes one sample at a
//! time into a worker's [`InputScratch`].

use gx_encode::facts::CardFacts;
use gx_encode::rows::ROWS_2;

use gx_infer::model::Obs;

use crate::Error;
use crate::attn::input::InputScratch;
use crate::corpus::Record;

/// Maximum seats stored inline in [`SampleTargets`].
pub const MAX_SEATS: usize = 8;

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
    /// Offset into [`super::AttnData::policy_arena`].
    pub policy_off: u32,
    /// Length of policy slice in [`super::AttnData::policy_arena`].
    pub policy_len: u16,
    /// Offset into [`super::AttnData::opt_q_arena`] and [`super::AttnData::opt_q_mask_arena`].
    pub opt_q_off: u32,
    /// Length of `opt_q` / `opt_q_mask` slices.
    pub opt_q_len: u16,
    /// Turn number of this sample.
    pub turn: u32,
    /// Whether this record came from a `rows/4` keyed corpus.
    pub keyed: bool,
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

    /// Decodes observation `idx` into unpacked `ROWS_2`/`ROWS_4` `cells` and
    /// `options`, returning `(rows, n_opts)` without per-sample allocations
    /// after warm-up.
    pub fn decode_into(
        &self,
        idx: usize,
        packed_cells: &mut Vec<i32>,
        cells: &mut Vec<i32>,
        options: &mut Vec<i32>,
    ) -> Result<([u16; 4], u16), Error> {
        let p = self.samples[idx];
        let off = p.off as usize;
        let mid = off + p.cells_bytes as usize;
        let end = mid + p.opts_bytes as usize;
        decode_i32s(&self.buf[off..mid], packed_cells)?;
        decode_i32s(&self.buf[mid..end], options)?;

        cells.resize(ROWS_2.cells(), 0);
        let mut at = 0usize;
        for (bi, (b, &r)) in ROWS_2.blocks.iter().zip(&p.rows).enumerate() {
            let n = b.width() * usize::from(r);
            let src = packed_cells.get(at..at + n).unwrap_or(&[]);
            let off = ROWS_2.offset(bi);
            if let Some(dst) = cells.get_mut(off..off + src.len()) {
                dst.copy_from_slice(src);
            }
            if src.len() < n
                && let Some(tail) = cells.get_mut(off + src.len()..off + n)
            {
                tail.fill(0);
            }
            // Block 0 (game) is read even when `rows[0] == 0`.
            if bi == 0
                && src.is_empty()
                && let Some(dst) = cells.get_mut(0..b.width())
            {
                dst.fill(0);
            }
            at += n;
        }
        Ok((p.rows, p.n_opts))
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
        let (rows, n_opts) =
            self.decode_into(idx, &mut sc.packed_cells, &mut sc.cells, &mut sc.options)?;
        let obs = Obs {
            cells: &sc.cells,
            rows: &rows,
            options: &sc.options,
            n: n_opts,
        };
        sc.input.encode_into(&obs, max_seats, facts, &mut sc.groups)
    }

    /// Approximate heap bytes owned by this arena.
    pub fn mem_bytes(&self) -> usize {
        self.buf.capacity() + self.samples.capacity() * core::mem::size_of::<PackedObs>()
    }
}
