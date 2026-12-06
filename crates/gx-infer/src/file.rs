//! `gx-infer::file`: the `gxnet/2` net file and its writer.
//!
//! Design: [blog 24](../../../docs/blog/24-one-interface-for-nets.md)
//! ("The contract"), [22-encoders.md](../../../docs/hld/22-encoders.md)
//! ("Net header"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Little-endian; a string is a `u32` byte length then UTF-8 (as
//! `gx_encode::Schema::hash`):
//!
//! | At | Field |
//! |---|---|
//! | 0 | magic `gxnet/2\0`: `gxnet/`, the major digit, 0 |
//! | 8 | minor `u16` (any is read) |
//! | 10 | numeric class `u16`: 1 exact int8, 2 float |
//! | 12 | data start `u32`, a multiple of 64 |
//! | 16 | digest `u64`: FNV-1a 64 over every byte from 24 |
//! | 24 | section count `u16`, then each: tag `[u8; 4]`, flags `u16` (bit 0 critical), length `u32`, body |
//!
//! Sections, each critical and required once: `NAME` (string); `ENC `
//! (encoder name, schema hash `u64`); `VOC ` (vocabulary name, empty for
//! none, hash `u64`); `ARCH` (name, major `u16`, front-end version `u32`);
//! `HEAD` (count `u16`, each name, shape `u8`, length `u16`, unit `u8`,
//! normaliser `u8`); `LAYR` (count `u16`, each kind `u8`, `k` `u32`, `n`
//! `u32`, offset `u32` from the file start and a multiple of 64, length
//! `u32`). An unknown section is skipped unless its critical bit is set.
//! The encoder hash is never optional. No file I/O: the host hands the bytes
//! over.

use crate::model::ModelInfo;

/// The magic's first six bytes.
const MAGIC: &[u8; 6] = b"gxnet/";
/// The major this crate reads, as the magic's digit.
pub const MAJOR: u8 = 2;
/// Bytes before the sections; the digest covers everything after.
const FIXED: usize = 24;
/// Exact int8 numeric class.
const EXACT: u16 = 1;
/// Float numeric class.
const FLOAT: u16 = 2;

const NAME: [u8; 4] = *b"NAME";
const ENC: [u8; 4] = *b"ENC ";
const VOC: [u8; 4] = *b"VOC ";
const ARCH: [u8; 4] = *b"ARCH";
const HEAD: [u8; 4] = *b"HEAD";
const LAYR: [u8; 4] = *b"LAYR";
const REQUIRED: [[u8; 4]; 6] = [NAME, ENC, VOC, ARCH, HEAD, LAYR];

/// FNV-1a 64, as `gx_encode::Schema::hash`.
pub fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// What [`write()`] lays out.
pub struct Spec<'a> {
    /// The header (`digest` and `scratch` are not written).
    pub info: &'a ModelInfo,
    /// Each layer's kind, `k`, `n` and bytes, laid out 64-aligned.
    pub layers: &'a [(u8, u32, u32, &'a [u8])],
    /// More sections: tag, critical, body.
    pub extra: &'a [([u8; 4], bool, &'a [u8])],
}

struct Wr(Vec<u8>);

impl Wr {
    fn str(&mut self, s: &str) {
        self.0.extend_from_slice(&(s.len() as u32).to_le_bytes());
        self.0.extend_from_slice(s.as_bytes());
    }
    fn section(&mut self, tag: [u8; 4], critical: bool, body: &[u8]) {
        self.0.extend_from_slice(&tag);
        self.0.extend_from_slice(&u16::from(critical).to_le_bytes());
        self.0.extend_from_slice(&(body.len() as u32).to_le_bytes());
        self.0.extend_from_slice(body);
    }
}

fn header_sections(i: &ModelInfo) -> [Wr; 5] {
    let mut s = [Wr(vec![]), Wr(vec![]), Wr(vec![]), Wr(vec![]), Wr(vec![])];
    s[0].str(&i.name);
    s[1].str(&i.encoder);
    s[1].0.extend_from_slice(&i.encoder_hash.to_le_bytes());
    let (vn, vh) = i.vocab.as_ref().map_or(("", 0), |(n, h)| (n.as_str(), *h));
    s[2].str(vn);
    s[2].0.extend_from_slice(&vh.to_le_bytes());
    s[3].str(&i.arch);
    s[3].0.extend_from_slice(&i.major.to_le_bytes());
    s[3].0.extend_from_slice(&i.front.to_le_bytes());
    s[4].0
        .extend_from_slice(&(i.heads.len() as u16).to_le_bytes());
    for h in &i.heads {
        s[4].str(&h.name);
        s[4].0.push(h.shape as u8);
        s[4].0.extend_from_slice(&h.len.to_le_bytes());
        s[4].0.extend_from_slice(&[h.unit as u8, h.norm as u8]);
    }
    s
}

fn align(n: usize) -> usize {
    n.div_ceil(64) * 64
}

/// A `gxnet/2` file of `spec`, for tests and seeded test nets.
pub fn write(spec: &Spec<'_>) -> Vec<u8> {
    let i = spec.info;
    let hs = header_sections(i);
    let layr_len = 2 + 17 * spec.layers.len();
    let mut size = FIXED + 2 + hs.iter().map(|w| 10 + w.0.len()).sum::<usize>() + 10 + layr_len;
    size += spec.extra.iter().map(|e| 10 + e.2.len()).sum::<usize>();
    let data = align(size);
    let mut layr = Wr(Vec::from((spec.layers.len() as u16).to_le_bytes()));
    let mut at = data;
    for &(kind, k, n, b) in spec.layers {
        layr.0.push(kind);
        for x in [k, n, at as u32, b.len() as u32] {
            layr.0.extend_from_slice(&x.to_le_bytes());
        }
        at = align(at + b.len());
    }
    let mut w = Wr(Vec::with_capacity(at));
    w.0.extend_from_slice(MAGIC);
    w.0.extend_from_slice(&[b'0' + MAJOR, 0, 0, 0]);
    w.0.extend_from_slice(&(if i.exact { EXACT } else { FLOAT }).to_le_bytes());
    w.0.extend_from_slice(&(data as u32).to_le_bytes());
    w.0.extend_from_slice(&[0; 8]);
    w.0.extend_from_slice(&((6 + spec.extra.len()) as u16).to_le_bytes());
    for (tag, body) in REQUIRED
        .iter()
        .zip(hs.iter().map(|w| &w.0[..]).chain([&layr.0[..]]))
    {
        w.section(*tag, true, body);
    }
    for &(tag, critical, body) in spec.extra {
        w.section(tag, critical, body);
    }
    for &(_, _, _, b) in spec.layers {
        w.0.resize(align(w.0.len()), 0);
        w.0.extend_from_slice(b);
    }
    w.0.resize(align(w.0.len()).max(data), 0);
    let d = fnv(&w.0[FIXED..]);
    w.0[16..24].copy_from_slice(&d.to_le_bytes());
    w.0
}
