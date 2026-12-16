//! `gx-infer::file`: the `gxnet/2` net file, the architecture registry and
//! the one loader, [`load`].
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract)
//! ("The contract"), [22-encoders.md](../../../docs/hld/22-encoders.md)
//! ("Net header"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Little-endian; a string is a `u32` byte length then UTF-8 (as
//! `gx_encode::Schema::hash`):
//!
//! | At | Field | Refused as |
//! |---|---|---|
//! | 0 | magic `gxnet/2\0`: `gxnet/`, the major digit, 0 | `Format` |
//! | 8 | minor `u16` (any is read) | |
//! | 10 | numeric class `u16`: 1 exact int8, 2 float | `Format`; `Inexact` when gated |
//! | 12 | data start `u32`, a multiple of 64 | `Format` |
//! | 16 | digest `u64`: FNV-1a 64 over every byte from 24 | `Digest` |
//! | 24 | section count `u16`, then each: tag `[u8; 4]`, flags `u16` (bit 0 critical), length `u32`, body | `Format` |
//!
//! Sections, each critical and required once: `NAME` (string); `ENC `
//! (encoder name, schema hash `u64`, resolved for a seat: `Encoder`); `VOC `
//! (vocabulary name, empty for none, hash `u64`: `Vocab` against the run's);
//! `ARCH` (name, major `u16`, front-end version `u32`: `Arch`); `HEAD`
//! (count `u16`, each name, shape `u8`, length `u16`, unit `u8`,
//! normaliser `u8`: `Head(name)`); `LAYR` (count `u16`, each kind `u8`, `k`
//! `u32`, `n` `u32`, offset `u32` from the file start and a multiple of 64,
//! length `u32`: `Shape`). One optional section, at most once: `GOLD`
//! (count `u16`, 2, then each `u64`: the outputs' digests of the model
//! kit's two fixed observations, `gx_infer::kit::gold`; read into
//! [`ModelInfo::gold`] and checked by `gx_infer::kit::check`, never at
//! load). An unknown section is skipped unless its critical
//! bit is set. The hash is never optional. No file I/O: the host hands the
//! bytes over.

use crate::model::{HeadSpec, Model, ModelInfo, Norm, Shape, UNIFORM, Uniform, Unit};
use crate::net::{HeaderError, NetHeader};
use gx_encode::{Registry, ResolveError, Schema};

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
/// The optional golden digests: count `u16` (2), then each `u64`.
const GOLD: [u8; 4] = *b"GOLD";
const REQUIRED: [[u8; 4]; 6] = [NAME, ENC, VOC, ARCH, HEAD, LAYR];

/// Why the fixed part or a section of a file was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// Shorter than its fixed part.
    Short,
    /// Not a net file.
    Magic,
    /// A major this crate does not read (`1`: the unbuilt `gxnet/1`).
    Major(u8),
    /// A numeric class neither exact nor float.
    Class(u16),
    /// A data start past the file or not a multiple of 64.
    Data,
    /// A critical section this crate does not know.
    Critical([u8; 4]),
    /// A required section absent.
    Missing([u8; 4]),
    /// A section given twice.
    Duplicate([u8; 4]),
    /// A section's body is cut short or malformed.
    Malformed([u8; 4]),
}

/// Why [`load`] refused, each check by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// The fixed part or a section.
    Format(FormatError),
    /// The registry refused the encoder (unknown, another hash, hidden).
    Encoder(ResolveError),
    /// Another vocabulary than the run's ([`ModelInfo::check_vocab`]).
    Vocab,
    /// No architecture of this name and major is registered.
    Arch(String, u16),
    /// A layer table the architecture refuses.
    Shape(&'static str),
    /// The architecture's front end (`ARCH`'s version) does not read this
    /// encoder: another name or schema hash than the one it pins.
    Front {
        /// The front-end version.
        front: u32,
        /// The encoder the net names.
        encoder: String,
    },
    /// A head malformed, duplicated, unanswerable or not in the manifest.
    Head(String),
    /// A float net where only exact ones are taken ([`ModelInfo::check_exact`]).
    Inexact,
    /// The digest does not match the bytes.
    Digest {
        /// The file's.
        want: u64,
        /// Recomputed.
        have: u64,
    },
}

impl ModelInfo {
    /// Refuses a vocabulary other than the run's (`None`: no vocabulary).
    pub fn check_vocab(&self, run: Option<(&str, u64)>) -> Result<(), LoadError> {
        let mine = self.vocab.as_ref().map(|(n, h)| (n.as_str(), *h));
        if mine == run {
            Ok(())
        } else {
            Err(LoadError::Vocab)
        }
    }

    /// Refuses a float model: a gated, compared or replayed row takes exact
    /// models only.
    pub fn check_exact(&self) -> Result<(), LoadError> {
        if self.exact {
            Ok(())
        } else {
            Err(LoadError::Inexact)
        }
    }
}

/// One weight layer of a file's `LAYR` section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer {
    /// The architecture's layer kind.
    pub kind: u8,
    /// Inputs.
    pub k: u32,
    /// Outputs.
    pub n: u32,
    /// First byte, from the file start.
    pub at: u32,
    /// Bytes.
    pub len: u32,
}

/// A file that passed every check but the architecture's own.
pub struct NetFile<'a> {
    /// What the header says (`scratch` 0 until the architecture sets it).
    pub info: ModelInfo,
    /// The weight layers.
    pub layers: Vec<Layer>,
    bytes: &'a [u8],
}

impl NetFile<'_> {
    /// Layer `l`'s bytes.
    pub fn data(&self, l: &Layer) -> &[u8] {
        let at = l.at as usize;
        self.bytes.get(at..at + l.len as usize).unwrap_or(&[])
    }
}

/// A loaded model, shared read-only.
pub type Loaded = Box<dyn Model + Send + Sync>;

/// An architecture: builds a model from a checked file.
pub trait Arch: Send + Sync {
    /// Its registry name.
    fn name(&self) -> &'static str;
    /// Its major version.
    fn major(&self) -> u16;
    /// The model `net` describes, over encoder schema `s`, or why its
    /// layers or heads do not fit this architecture (`Shape`, `Head`).
    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError>;
}

/// Architectures by name: a value like `gx_encode::Registry`, so a
/// downstream crate registers its own.
#[derive(Default)]
pub struct Archs {
    entries: Vec<Box<dyn Arch>>,
}

impl Archs {
    /// The built-in architectures: [`UNIFORM`], `mlp/3`, and `attn/1` (at the host's
    /// detected SIMD level).
    pub fn builtin() -> Archs {
        Archs {
            entries: vec![
                Box::new(UniformArch),
                Box::new(crate::mlp3::Mlp3Arch {
                    level: gx_simd::Level::detect(),
                }),
                Box::new(crate::attn::AttnArch {
                    level: gx_simd::Level::detect(),
                }),
            ],
        }
    }

    /// All built-in architectures (`uniform/1`, `mlp/1`, `mlp/2`, `mlp/3`, `attn/1`) pinned to
    /// `level`.
    pub fn for_level(level: gx_simd::Level) -> Archs {
        Archs {
            entries: vec![
                Box::new(UniformArch),
                Box::new(crate::mlp::MlpArch { level }),
                Box::new(crate::mlp::Mlp2Arch { level }),
                Box::new(crate::mlp3::Mlp3Arch { level }),
                Box::new(crate::attn::AttnArch { level }),
            ],
        }
    }

    /// Registers `a`; an architecture of its name and major already
    /// registered refuses it back.
    pub fn register(&mut self, a: Box<dyn Arch>) -> Result<(), Box<dyn Arch>> {
        if self.get(a.name(), a.major()).is_some() {
            return Err(a);
        }
        self.entries.push(a);
        Ok(())
    }

    /// The architecture `name` at `major`.
    pub fn get(&self, name: &str, major: u16) -> Option<&dyn Arch> {
        self.entries
            .iter()
            .find(|a| a.name() == name && a.major() == major)
            .map(|a| &**a)
    }
}

struct UniformArch;

impl Arch for UniformArch {
    fn name(&self) -> &'static str {
        UNIFORM
    }
    fn major(&self) -> u16 {
        1
    }
    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        if !net.layers.is_empty() {
            return Err(LoadError::Shape("a uniform model has no layers"));
        }
        let u = Uniform::from_info(net.info, s).map_err(LoadError::Head)?;
        Ok(Box::new(u))
    }
}

/// FNV-1a 64, as `gx_encode::Schema::hash`.
pub fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A little-endian reader over one section's body.
struct Rd<'a> {
    b: &'a [u8],
    tag: [u8; 4],
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        if self.b.len() < n {
            return Err(LoadError::Format(FormatError::Malformed(self.tag)));
        }
        let (x, rest) = self.b.split_at(n);
        self.b = rest;
        Ok(x)
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N], LoadError> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, LoadError> {
        Ok(self.arr::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, LoadError> {
        self.arr().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, LoadError> {
        self.arr().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64, LoadError> {
        self.arr().map(u64::from_le_bytes)
    }
    fn str(&mut self) -> Result<String, LoadError> {
        let n = self.u32()? as usize;
        let tag = self.tag;
        let b = self.take(n)?;
        core::str::from_utf8(b)
            .map(str::to_owned)
            .map_err(|_| LoadError::Format(FormatError::Malformed(tag)))
    }
    fn done(&self) -> Result<(), LoadError> {
        if self.b.is_empty() {
            Ok(())
        } else {
            Err(LoadError::Format(FormatError::Malformed(self.tag)))
        }
    }
}

fn head(r: &mut Rd<'_>) -> Result<HeadSpec, LoadError> {
    let name = r.str()?;
    let (shape, len, unit, norm) = (r.u8()?, r.u16()?, r.u8()?, r.u8()?);
    let pick = |c: u8, from: u8| usize::from(c.wrapping_sub(from));
    let shape = [Shape::Seat, Shape::Option, Shape::Fixed].get(pick(shape, 1));
    let unit = [Unit::Pot, Unit::Logit, Unit::Count].get(pick(unit, 1));
    let norm = [Norm::None, Norm::Shares].get(pick(norm, 0));
    match (shape, unit, norm) {
        (Some(&shape), Some(&unit), Some(&norm)) if len > 0 => Ok(HeadSpec {
            name,
            shape,
            len,
            unit,
            norm,
        }),
        _ => Err(LoadError::Head(name)),
    }
}

fn heads(r: &mut Rd<'_>) -> Result<Vec<HeadSpec>, LoadError> {
    let n = usize::from(r.u16()?);
    if n > crate::model::MAX_HEADS {
        return Err(LoadError::Format(FormatError::Malformed(HEAD)));
    }
    let mut v: Vec<HeadSpec> = Vec::with_capacity(n);
    for _ in 0..n {
        let h = head(r)?;
        if v.iter().any(|x| x.name == h.name) {
            return Err(LoadError::Head(h.name));
        }
        v.push(h);
    }
    Ok(v)
}

fn layers(r: &mut Rd<'_>, data: usize, end: usize) -> Result<Vec<Layer>, LoadError> {
    let n = r.u16()?;
    let mut v = Vec::with_capacity(usize::from(n));
    for _ in 0..n {
        let l = Layer {
            kind: r.u8()?,
            k: r.u32()?,
            n: r.u32()?,
            at: r.u32()?,
            len: r.u32()?,
        };
        let (at, len) = (l.at as usize, l.len as usize);
        if at % 64 != 0 || at < data || at.checked_add(len).is_none_or(|e| e > end) {
            return Err(LoadError::Shape("a layer outside the data or unaligned"));
        }
        v.push(l);
    }
    Ok(v)
}

/// Required sections' bodies, in tag order, and `GOLD`'s.
type Bodies<'a> = ([&'a [u8]; 6], Option<&'a [u8]>);

/// The sections' bodies by required tag and `GOLD`'s, unknown optional ones
/// skipped.
fn sections(b: &[u8]) -> Result<Bodies<'_>, LoadError> {
    let mut r = Rd { b, tag: *b"    " };
    let mut found: [Option<&[u8]>; 6] = [None; 6];
    let mut gold = None;
    for _ in 0..r.u16()? {
        let (tag, flags) = (r.arr::<4>()?, r.u16()?);
        let n = r.u32()? as usize;
        r.tag = tag;
        let body = r.take(n)?;
        match REQUIRED.iter().position(|t| *t == tag) {
            Some(i) if found[i].is_some() => {
                return Err(LoadError::Format(FormatError::Duplicate(tag)));
            }
            Some(i) => found[i] = Some(body),
            None if tag == GOLD && gold.is_some() => {
                return Err(LoadError::Format(FormatError::Duplicate(tag)));
            }
            None if tag == GOLD => gold = Some(body),
            None if flags & 1 != 0 => {
                return Err(LoadError::Format(FormatError::Critical(tag)));
            }
            None => {}
        }
    }
    let mut out: [&[u8]; 6] = [&[]; 6];
    for (i, f) in found.iter().enumerate() {
        out[i] = f.ok_or(LoadError::Format(FormatError::Missing(REQUIRED[i])))?;
    }
    Ok((out, gold))
}

/// The `GOLD` section's two digests.
fn gold(b: &[u8]) -> Result<[u64; 2], LoadError> {
    let mut r = Rd { b, tag: GOLD };
    if r.u16()? != 2 {
        return Err(LoadError::Format(FormatError::Malformed(GOLD)));
    }
    let g = [r.u64()?, r.u64()?];
    r.done()?;
    Ok(g)
}

/// The fixed part: `(exact, data start)`, after the digest is checked.
fn fixed(b: &[u8]) -> Result<(bool, usize), LoadError> {
    let f = |e| LoadError::Format(e);
    let head = b.get(..FIXED).ok_or(f(FormatError::Short))?;
    let mut r = Rd {
        b: head,
        tag: [0; 4],
    };
    let magic: [u8; 8] = r.arr()?;
    if magic[..6] != *MAGIC || magic[7] != 0 {
        return Err(f(FormatError::Magic));
    }
    if magic[6] != b'0' + MAJOR {
        return Err(f(FormatError::Major(magic[6].wrapping_sub(b'0'))));
    }
    let (_minor, class, data, want) = (r.u16()?, r.u16()?, r.u32()? as usize, r.u64()?);
    let exact = match class {
        EXACT => true,
        FLOAT => false,
        c => return Err(f(FormatError::Class(c))),
    };
    if data % 64 != 0 || data < FIXED || data > b.len() {
        return Err(f(FormatError::Data));
    }
    let have = fnv(&b[FIXED..]);
    if have != want {
        return Err(LoadError::Digest { want, have });
    }
    Ok((exact, data))
}

/// One entry of a file's section table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    /// Its tag.
    pub tag: [u8; 4],
    /// Its flags (bit 0 critical).
    pub flags: u16,
    /// Its body's bytes.
    pub len: u32,
}

/// The minor, the numeric class (exact or not) and the section table of
/// `b`, once the fixed part and the digest pass: what an inspection prints
/// before any section is read (`gx_infer::tool`).
pub fn table(b: &[u8]) -> Result<(u16, bool, Vec<Section>), LoadError> {
    let (exact, data) = fixed(b)?;
    let minor = u16::from_le_bytes([b[8], b[9]]);
    let mut r = Rd {
        b: &b[FIXED..data],
        tag: *b"    ",
    };
    let n = r.u16()?;
    let mut v = Vec::with_capacity(usize::from(n));
    for _ in 0..n {
        let (tag, flags, len) = (r.arr::<4>()?, r.u16()?, r.u32()?);
        r.tag = tag;
        r.take(len as usize)?;
        v.push(Section { tag, flags, len });
    }
    Ok((minor, exact, v))
}

/// Reads `b` up to the architecture: every check but the architecture's
/// own, and the encoder's schema it names.
pub fn read<'a, 'r>(
    b: &'a [u8],
    reg: &'r Registry,
) -> Result<(NetFile<'a>, &'r Schema), LoadError> {
    let (exact, data) = fixed(b)?;
    let digest = fnv(&b[FIXED..]);
    let ([name, enc, voc, arch, head, layr], golden) = sections(&b[FIXED..data])?;
    let rd = |b, tag| Rd { b, tag };
    let mut r = rd(name, NAME);
    let name = r.str()?;
    r.done()?;
    let mut r = rd(enc, ENC);
    let header = NetHeader::new(&r.str()?, r.u64()?);
    r.done()?;
    let schema = header.resolve_seat(reg).map_err(|e| match e {
        HeaderError::Encoder(e) => LoadError::Encoder(e),
        HeaderError::Format(_) => LoadError::Format(FormatError::Malformed(ENC)),
    })?;
    let mut r = rd(voc, VOC);
    let (vname, vhash) = (r.str()?, r.u64()?);
    r.done()?;
    let mut r = rd(arch, ARCH);
    let (aname, major, front) = (r.str()?, r.u16()?, r.u32()?);
    r.done()?;
    let mut r = rd(head, HEAD);
    let heads = heads(&mut r)?;
    r.done()?;
    let mut r = rd(layr, LAYR);
    let layers = layers(&mut r, data, b.len())?;
    r.done()?;
    let info = ModelInfo {
        name,
        arch: aname,
        major,
        front,
        digest,
        encoder: header.encoder,
        encoder_hash: header.encoder_hash,
        vocab: (!vname.is_empty()).then_some((vname, vhash)),
        heads,
        exact,
        scratch: 0,
        scratch_bytes: 0,
        gold: golden.map(gold).transpose()?,
    };
    Ok((
        NetFile {
            info,
            layers,
            bytes: b,
        },
        schema.schema(),
    ))
}

/// The one loader every driver uses: `b` checked against the encoder
/// registry and the architectures, then built. The vocabulary and the
/// numeric class are the caller's to check ([`ModelInfo::check_vocab`],
/// [`ModelInfo::check_exact`]); a head a seat lists, [`ModelInfo::want`].
pub fn load(b: &[u8], reg: &Registry, archs: &Archs) -> Result<Loaded, LoadError> {
    let (net, schema) = read(b, reg)?;
    let (name, major) = (net.info.arch.as_str(), net.info.major);
    let a = archs
        .get(name, major)
        .ok_or_else(|| LoadError::Arch(name.to_owned(), major))?;
    a.build(net, schema)
}

/// What [`write()`] lays out.
pub struct Spec<'a> {
    /// The header (`digest` and `scratch` are not written; `gold`, when
    /// set, is the `GOLD` section).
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
    let mut gold = Wr(vec![]);
    if let Some(g) = i.gold {
        gold.0.extend_from_slice(&2u16.to_le_bytes());
        g.iter()
            .for_each(|d| gold.0.extend_from_slice(&d.to_le_bytes()));
    }
    let golds = usize::from(i.gold.is_some());
    let mut size = FIXED + 2 + hs.iter().map(|w| 10 + w.0.len()).sum::<usize>() + 10 + layr_len;
    size += golds * (10 + gold.0.len());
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
    w.0.extend_from_slice(&((6 + golds + spec.extra.len()) as u16).to_le_bytes());
    for (tag, body) in REQUIRED
        .iter()
        .zip(hs.iter().map(|w| &w.0[..]).chain([&layr.0[..]]))
    {
        w.section(*tag, true, body);
    }
    if golds == 1 {
        w.section(GOLD, false, &gold.0);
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
