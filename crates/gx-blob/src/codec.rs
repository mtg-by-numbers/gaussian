//! `gx-blob::codec`: the canonical state blob: codec.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`StoreCodec::encode`] writes a store into a caller's buffer as the blob
//! header and the sections of [`schema`](crate::schema) (12, "Algorithms":
//! encode); [`StoreCodec::decode`] checks the whole blob first (magic, schema
//! version, seats, then each section's tag, version and length, then the
//! hash) and only then writes the store, so a bad blob leaves the store as it
//! was. Neither allocates, and neither panics: every read and write is a
//! checked slice.
//!
//! The canonical order hook: the encoder writes the slot array in the order an
//! [`ObjectOrder`] gives, CIx 0 first. Until `canon` (#94) builds that order,
//! [`SlotOrder`] is the identity. The decoder puts CIx k in slot k, as 12's
//! import does ("allocate slots in CIx order").

use crate::schema::d12_state_blob::BlobHeader;
use crate::schema::{self, CR_EDITION, LEVEL_L0, LEVEL_L1, MAGIC, Section, Wire};
use gx_state::journal::MarkBuffer;

/// Why a blob could not be written or read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodecError {
    /// The caller's buffer holds `have` bytes; the blob needs `need`.
    Space {
        /// Bytes the blob needs.
        need: usize,
        /// Bytes the buffer has.
        have: usize,
    },
    /// An undo mark is open: an L0 blob carries no journal (D10).
    OpenMark,
    /// The object order has no slot, or an out-of-range one, for this CIx.
    Order {
        /// The canonical index.
        cix: usize,
    },
    /// The blob ends at `at`, short of `need` more bytes.
    Truncated {
        /// Where reading stopped.
        at: usize,
        /// Bytes the next read needed.
        need: usize,
    },
    /// The first four bytes are not [`MAGIC`].
    Magic([u8; 4]),
    /// The header's schema version is not this build's.
    Schema {
        /// In the blob.
        found: u16,
        /// This build's.
        want: u16,
    },
    /// The blob is for another seat count.
    Seats {
        /// In the blob.
        found: u8,
        /// The store's.
        want: u8,
    },
    /// The header's level is neither L0 nor L1.
    Level(u8),
    /// The blob follows another CR edition (docs/README.md "Pins"; F28).
    Edition {
        /// In the blob.
        found: u32,
        /// This build's.
        want: u32,
    },
    /// A section frame carries the wrong tag.
    Tag {
        /// The frame's offset.
        at: usize,
        /// In the blob.
        found: u16,
        /// The section expected here.
        want: u16,
    },
    /// A section's version is not this build's.
    Version {
        /// The section's tag.
        tag: u16,
        /// In the blob.
        found: u16,
        /// This build's.
        want: u16,
    },
    /// A section's length is not its region's.
    Length {
        /// The section's tag.
        tag: u16,
        /// In the blob.
        found: u32,
        /// The region's bytes.
        want: u32,
    },
    /// Bytes follow the last section.
    Trailing {
        /// Where the last section ends.
        at: usize,
    },
    /// The sections do not hash to the header's `hash`.
    Hash,
    /// A slot at or past the header's slot high-water mark is not a
    /// never-used free slot (01 "Slot high-water mark").
    SlotHigh {
        /// The first such slot.
        slot: usize,
    },
}

/// A cursor writing into a caller's buffer.
pub struct Writer<'a> {
    buf: &'a mut [u8],
    at: usize,
}

impl<'a> Writer<'a> {
    /// A writer at the start of `buf`.
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, at: 0 }
    }

    /// Bytes written.
    pub fn at(&self) -> usize {
        self.at
    }

    /// Appends `x`.
    pub fn bytes(&mut self, x: &[u8]) -> Result<(), CodecError> {
        let end = self.at.saturating_add(x.len());
        let have = self.buf.len();
        let dst = self
            .buf
            .get_mut(self.at..end)
            .ok_or(CodecError::Space { need: end, have })?;
        dst.copy_from_slice(x);
        self.at = end;
        Ok(())
    }
}

/// A cursor reading a blob.
pub struct Reader<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// A reader at the start of `buf`.
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, at: 0 }
    }

    /// Bytes read.
    pub fn at(&self) -> usize {
        self.at
    }

    /// The next `n` bytes.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], CodecError> {
        let end = self.at.saturating_add(n);
        let s = self.buf.get(self.at..end).ok_or(CodecError::Truncated {
            at: self.at,
            need: n,
        })?;
        self.at = end;
        Ok(s)
    }

    /// The next `K` bytes as an array.
    pub fn array<const K: usize>(&mut self) -> Result<[u8; K], CodecError> {
        let at = self.at;
        <[u8; K]>::try_from(self.take(K)?).map_err(|_| CodecError::Truncated { at, need: K })
    }

    fn u16(&mut self) -> Result<u16, CodecError> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        self.array().map(u32::from_le_bytes)
    }
}

/// The hook `canon` (#94) fills: which slot carries each canonical index.
/// It must be a permutation of the store's slots. Only the slot array is
/// reordered here; `canon` also owns rewriting every object reference to a
/// CIx, so a non-identity order is only sound together with that rewrite.
pub trait ObjectOrder {
    /// The slot whose object has canonical index `cix`.
    fn slot(&self, cix: usize) -> Option<usize>;
}

/// The identity order (CIx = slot), until `canon` exists.
#[derive(Clone, Copy, Debug, Default)]
pub struct SlotOrder;

impl ObjectOrder for SlotOrder {
    fn slot(&self, cix: usize) -> Option<usize> {
        Some(cix)
    }
}

/// A section payload that writes itself (object-safe [`Wire`]).
pub trait Put {
    /// Writes the payload.
    fn put_dyn(&self, w: &mut Writer<'_>) -> Result<(), CodecError>;
}

/// A section payload that reads itself in place (object-safe [`Wire`]).
pub trait Get {
    /// Reads the payload.
    fn get_dyn(&mut self, r: &mut Reader<'_>) -> Result<(), CodecError>;
}

impl<T: Wire> Put for T {
    fn put_dyn(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
        self.put(w)
    }
}

impl<T: Wire> Get for T {
    fn get_dyn(&mut self, r: &mut Reader<'_>) -> Result<(), CodecError> {
        self.get(r)
    }
}

/// The slot array written in an [`ObjectOrder`].
pub struct Ordered<'a, T, const K: usize, O>(pub &'a [T; K], pub &'a O);

impl<T: Wire, const K: usize, O: ObjectOrder> Put for Ordered<'_, T, K, O> {
    fn put_dyn(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
        (0..K).try_for_each(|cix| {
            let slot = self.1.slot(cix).ok_or(CodecError::Order { cix })?;
            <[T]>::get(self.0, slot)
                .ok_or(CodecError::Order { cix })?
                .put(w)
        })
    }
}

fn put_frame(w: &mut Writer<'_>, s: &Section) -> Result<(), CodecError> {
    let len = u32::try_from(s.bytes).map_err(|_| CodecError::Space {
        need: s.bytes,
        have: u32::MAX as usize,
    })?;
    w.bytes(&s.tag.to_le_bytes())?;
    w.bytes(&s.version.to_le_bytes())?;
    w.bytes(&len.to_le_bytes())
}

/// Reads a frame and checks it against `s`.
fn check_frame(r: &mut Reader<'_>, s: &Section) -> Result<(), CodecError> {
    let at = r.at();
    let tag = r.u16()?;
    let version = r.u16()?;
    let len = r.u32()?;
    if tag != s.tag {
        return Err(CodecError::Tag {
            at,
            found: tag,
            want: s.tag,
        });
    }
    if version != s.version {
        return Err(CodecError::Version {
            tag,
            found: version,
            want: s.version,
        });
    }
    if len as usize != s.bytes {
        return Err(CodecError::Length {
            tag,
            found: len,
            want: s.bytes as u32,
        });
    }
    Ok(())
}

/// Writes each section's frame and payload.
pub fn put_all(
    sections: &[Section],
    fields: &[&dyn Put],
    w: &mut Writer<'_>,
) -> Result<(), CodecError> {
    sections.iter().zip(fields).try_for_each(|(s, f)| {
        put_frame(w, s)?;
        f.put_dyn(w)
    })
}

/// Reads each section's frame and payload.
pub fn get_all(
    sections: &[Section],
    fields: &mut [&mut dyn Get],
    r: &mut Reader<'_>,
) -> Result<(), CodecError> {
    sections.iter().zip(fields).try_for_each(|(s, f)| {
        check_frame(r, s)?;
        f.get_dyn(r)
    })
}

/// Every frame checked and every payload skipped: the end of the sections.
fn validate(sections: &[Section], r: &mut Reader<'_>) -> Result<usize, CodecError> {
    sections.iter().try_for_each(|s| {
        check_frame(r, s)?;
        r.take(s.bytes).map(|_| ())
    })?;
    Ok(r.at())
}

/// Empties an undo mark buffer (no mark open, every byte zero).
pub fn empty_marks<const L: usize>(m: &mut MarkBuffer<L>) {
    *m = MarkBuffer::<L>::ZERO;
}

/// 128-bit FNV-1a over the sections (12-blob-header.toml `hash`).
pub fn hash(bytes: &[u8]) -> u128 {
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    bytes
        .iter()
        .fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |h, b| {
            (h ^ u128::from(*b)).wrapping_mul(PRIME)
        })
}

/// A store with a blob form: [`schema::n4`] and [`schema::n8`].
pub trait StoreCodec {
    /// Seats of this store.
    const SEATS: u8;
    /// Bytes of its blob: the buffer [`encode`](Self::encode) needs.
    const BYTES: usize;
    /// The schema version.
    const SCHEMA: u16;

    /// Encodes into `out` with the slots in `order`; returns the bytes written.
    fn encode_with<O: ObjectOrder>(&self, order: &O, out: &mut [u8]) -> Result<usize, CodecError>;

    /// Encodes into `out` in slot order; returns the bytes written.
    fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.encode_with(&SlotOrder, out)
    }

    /// Checks `bytes` in full, then overwrites every byte of `self` with it.
    /// On an error `self` is unchanged.
    fn decode(&mut self, bytes: &[u8]) -> Result<(), CodecError>;
}

/// Checks a blob header against this build and store; returns its hash.
fn check_header(h: &BlobHeader, schema: u16, seats: u8) -> Result<[u8; 16], CodecError> {
    if h.magic != MAGIC {
        return Err(CodecError::Magic(h.magic));
    }
    if h.schema != schema {
        return Err(CodecError::Schema {
            found: h.schema,
            want: schema,
        });
    }
    if h.seats != seats {
        return Err(CodecError::Seats {
            found: h.seats,
            want: seats,
        });
    }
    if h.level > LEVEL_L1 {
        return Err(CodecError::Level(h.level));
    }
    if h.cr_edition != CR_EDITION {
        return Err(CodecError::Edition {
            found: h.cr_edition,
            want: CR_EDITION,
        });
    }
    Ok(h.hash)
}

/// Checks a whole blob: header, every frame, no trailing bytes, the hash.
/// Returns where the sections end.
pub(crate) fn check_blob(
    bytes: &[u8],
    sections: &[Section],
    schema: u16,
    seats: u8,
) -> Result<usize, CodecError> {
    let mut r = Reader::new(bytes);
    let mut h = BlobHeader::ZERO;
    h.get(&mut r)?;
    let want = check_header(&h, schema, seats)?;
    let end = validate(sections, &mut r)?;
    if end != bytes.len() {
        return Err(CodecError::Trailing { at: end });
    }
    let body = bytes.get(BlobHeader::SIZE..end).ok_or(CodecError::Hash)?;
    if hash(body).to_le_bytes() != want {
        return Err(CodecError::Hash);
    }
    Ok(end)
}

/// Writes the header over the first bytes of `out`, hashing `out[32..end]`.
pub(crate) fn seal(out: &mut [u8], end: usize, mut h: BlobHeader) -> Result<(), CodecError> {
    let have = out.len();
    let (head, rest) = out
        .split_at_mut_checked(BlobHeader::SIZE)
        .ok_or(CodecError::Space { need: end, have })?;
    let body = rest
        .get(..end.saturating_sub(BlobHeader::SIZE))
        .ok_or(CodecError::Space { need: end, have })?;
    h.hash = hash(body).to_le_bytes();
    h.put(&mut Writer::new(head))
}

macro_rules! codec {
    ($($m:ident),+) => {$(
        impl StoreCodec for schema::$m::Store {
            const SEATS: u8 = schema::$m::SEATS;
            const BYTES: usize = schema::$m::BYTES;
            const SCHEMA: u16 = schema::$m::SCHEMA;

            fn encode_with<O: ObjectOrder>(&self, order: &O, out: &mut [u8]) -> Result<usize, CodecError> {
                if out.len() < Self::BYTES {
                    return Err(CodecError::Space { need: Self::BYTES, have: out.len() });
                }
                let mut w = Writer::new(out);
                BlobHeader::ZERO.put(&mut w)?;
                schema::$m::put(self, order, &mut w)?;
                let end = w.at();
                let h = BlobHeader {
                    magic: MAGIC,
                    schema: Self::SCHEMA,
                    level: if self.control.depth == 0 { LEVEL_L0 } else { LEVEL_L1 },
                    seats: Self::SEATS,
                    cr_edition: CR_EDITION,
                    card_table_len: 0,
                    objects: schema::$m::objects(self),
                    hash: [0; 16],
                };
                seal(out, end, h)?;
                Ok(end)
            }

            fn decode(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
                let end = check_blob(bytes, &schema::$m::SECTIONS, Self::SCHEMA, Self::SEATS)?;
                let body = bytes.get(..end).ok_or(CodecError::Truncated { at: 0, need: end })?;
                let mut r = Reader::new(body);
                r.take(BlobHeader::SIZE)?;
                schema::$m::get(self, &mut r)?;
                // Every slot past the mark is `ZERO`'s, or the bounded walks
                // would skip a live one (01 "Slot high-water mark").
                let hi = usize::from(self.header.slot_high);
                let empty = &gx_state::store::$m::Store::EMPTY.slots;
                match self.slots.iter().zip(empty.iter()).skip(hi).position(|(a, b)| a != b) {
                    Some(k) => Err(CodecError::SlotHigh { slot: hi + k }),
                    None => Ok(()),
                }
            }
        }
    )+};
}

codec!(n4, n8);
