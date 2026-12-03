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
//! [`ObjectOrder`] gives, CIx 0 first: the identity ([`SlotOrder`]) or the
//! order `canon` returns with the store it rewrote. The decoder puts CIx k in
//! slot k, as 12's import does ("allocate slots in CIx order").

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
    /// A savepoint is open, which never holds at a decision: the mark
    /// buffer cannot be sent (03 "Savepoints"; 12 "L1 contents").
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
    /// The blob's store facts disagree (F33); nothing was written.
    Invalid(Invalid),
}

/// A store fact a blob broke ([`CodecError::Invalid`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Invalid {
    /// The header's object count is not the free map's.
    Objects {
        /// In the header.
        found: u16,
        /// Live slots in the free map.
        want: u16,
    },
    /// The level is L1 without frames or a mark, or L0 with one.
    Level,
    /// A card table is announced; this build carries none yet.
    CardTable,
    /// The mark section is malformed.
    Marks(gx_state::journal::WireError),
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
///
/// A slot array written in another order than the identity would leave
/// every stored object reference (the `ObjRef`s in pending rows, shields,
/// effects, combat, targets; the slot indexes in attachments, zone orders
/// and counter cells) naming the old slot, so the blob would describe
/// another game (F33). The encoder therefore accepts a permutation only from
/// an order that answers [`rewritten`](Self::rewritten) for the very slot
/// array it encodes: [`Canonical`](crate::canon::Canonical), which `canon`
/// returns together with a copy of the store whose references it rewrote
/// (12 "Algorithms", step 6). Any other order must be the identity, or
/// [`Ordered`] refuses it with [`CodecError::Order`].
pub trait ObjectOrder {
    /// The slot whose object has canonical index `cix`.
    fn slot(&self, cix: usize) -> Option<usize>;

    /// Whether every reference in the store whose slot array starts at
    /// `slots` already names CIx in this order. Only `canon`'s order says yes.
    fn rewritten(&self, slots: *const ()) -> bool {
        let _ = slots;
        false
    }
}

/// The identity order (CIx = slot).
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

/// A per-slot array (the facts word) written in the order of the slot array
/// at the third field's address, so it follows its objects.
pub struct OrderedBy<'a, T, const K: usize, O>(pub &'a [T; K], pub &'a O, pub *const ());

/// Writes `items` through `order`; a permutation only with the rewrite of
/// every reference, as [`Ordered`] (F33).
fn put_ordered<T: Wire, const K: usize, O: ObjectOrder>(
    items: &[T; K],
    order: &O,
    slots: *const (),
    w: &mut Writer<'_>,
) -> Result<(), CodecError> {
    let rewritten = order.rewritten(slots);
    (0..K).try_for_each(|cix| {
        let slot = order
            .slot(cix)
            .filter(|&s| s == cix || rewritten)
            .ok_or(CodecError::Order { cix })?;
        <[T]>::get(items, slot)
            .ok_or(CodecError::Order { cix })?
            .put(w)
    })
}

impl<T: Wire, const K: usize, O: ObjectOrder> Put for Ordered<'_, T, K, O> {
    fn put_dyn(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
        put_ordered(self.0, self.1, self.0.as_ptr().cast(), w)
    }
}

impl<T: Wire, const K: usize, O: ObjectOrder> Put for OrderedBy<'_, T, K, O> {
    fn put_dyn(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
        put_ordered(self.0, self.1, self.2, w)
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

/// The FNV-1a prime.
const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

/// `PRIME` to the eighth power: eight zero bytes in one multiply.
const PRIME8: u128 = PRIME.wrapping_pow(8);

/// 128-bit FNV-1a, continued from `h` (12-blob-header.toml `hash`). A zero
/// byte only multiplies, so a word of eight zero bytes (most of a store's
/// pools) takes one multiply; the result is the byte-at-a-time fold's.
fn fnv(h: u128, bytes: &[u8]) -> u128 {
    let one = |h: u128, b: &u8| (h ^ u128::from(*b)).wrapping_mul(PRIME);
    let (words, rest) = bytes.as_chunks::<8>();
    let h = words.iter().fold(h, |h, w| {
        if u64::from_le_bytes(*w) == 0 {
            h.wrapping_mul(PRIME8)
        } else {
            w.iter().fold(h, one)
        }
    });
    rest.iter().fold(h, one)
}

/// The FNV-1a offset basis.
const BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;

/// 128-bit FNV-1a over `bytes`.
pub fn hash(bytes: &[u8]) -> u128 {
    fnv(BASIS, bytes)
}

/// Header bytes before its `hash` field: magic, schema, level, seats, CR
/// edition, card table length and object count, all hashed (F33).
pub const HASHED_HEADER: usize = core::mem::offset_of!(BlobHeader, hash);

/// The blob hash: every header field before `hash`, then the sections.
pub fn blob_hash(head: &[u8], body: &[u8]) -> u128 {
    fnv(hash(head.get(..HASHED_HEADER).unwrap_or(head)), body)
}

/// A store with a blob form: [`schema::n4`] and [`schema::n8`].
pub trait StoreCodec {
    /// Seats of this store.
    const SEATS: u8;
    /// Bytes of its blob: the buffer [`encode`](Self::encode) needs.
    const BYTES: usize;
    /// The schema version.
    const SCHEMA: u16;
    /// Bytes of the largest blob: [`BYTES`](Self::BYTES) plus a mark
    /// section with a full mark buffer (an L1 blob mid-cast).
    const MAX_BYTES: usize;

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

/// A checked blob's parts: its header, where the fixed sections end, and
/// the payload offset of the mark section an L1 blob may carry.
pub(crate) struct Checked {
    pub(crate) header: BlobHeader,
    pub(crate) end: usize,
    pub(crate) mark: Option<usize>,
}

/// Checks a whole blob: header, every frame, the optional mark section, no
/// trailing bytes, the hash over the header's fields and every section.
pub(crate) fn check_blob(
    bytes: &[u8],
    sections: &[Section],
    schema: u16,
    seats: u8,
) -> Result<Checked, CodecError> {
    let mut r = Reader::new(bytes);
    let mut h = BlobHeader::ZERO;
    h.get(&mut r)?;
    let want = check_header(&h, schema, seats)?;
    let end = validate(sections, &mut r)?;
    let mark = match bytes.len() > end {
        true if h.level == LEVEL_L1 => Some(mark_frame(&mut r, sections, bytes.len())?),
        true => return Err(CodecError::Trailing { at: end }),
        false => None,
    };
    let head = bytes.get(..BlobHeader::SIZE).ok_or(CodecError::Hash)?;
    let body = bytes.get(BlobHeader::SIZE..).ok_or(CodecError::Hash)?;
    if blob_hash(head, body).to_le_bytes() != want {
        return Err(CodecError::Hash);
    }
    Ok(Checked {
        header: h,
        end,
        mark,
    })
}

/// The mark section's frame (tag one past the last region's, 12 "L1
/// contents"): its length must reach the blob's end exactly. Returns the
/// payload's offset.
fn mark_frame(r: &mut Reader<'_>, sections: &[Section], total: usize) -> Result<usize, CodecError> {
    let at = r.at();
    let s = schema::mark_section(sections.len());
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
    let rest = total.saturating_sub(r.at());
    if len as usize != rest {
        return Err(CodecError::Length {
            tag,
            found: len,
            want: rest as u32,
        });
    }
    Ok(r.at())
}

/// Writes the header over the first bytes of `out`, hashing its fields and
/// `out[32..end]`.
pub(crate) fn seal(out: &mut [u8], end: usize, mut h: BlobHeader) -> Result<(), CodecError> {
    let have = out.len();
    let mut head = [0u8; BlobHeader::SIZE];
    h.put(&mut Writer::new(&mut head))?;
    let body = out
        .get(BlobHeader::SIZE..end)
        .ok_or(CodecError::Space { need: end, have })?;
    h.hash = blob_hash(&head, body).to_le_bytes();
    let dst = out
        .get_mut(..BlobHeader::SIZE)
        .ok_or(CodecError::Space { need: end, have })?;
    h.put(&mut Writer::new(dst))
}

/// The bytes of section `name` in a checked blob.
fn region<'a>(bytes: &'a [u8], sections: &[Section], name: &str) -> &'a [u8] {
    let mut at = BlobHeader::SIZE;
    for s in sections {
        at += crate::schema::frame::SIZE;
        if s.name == name {
            return bytes.get(at..at + s.bytes).unwrap_or(&[]);
        }
        at += s.bytes;
    }
    &[]
}

/// Reads a record from the start of `bytes`.
fn read<T: Wire>(mut v: T, bytes: &[u8]) -> Result<T, CodecError> {
    v.get(&mut Reader::new(bytes))?;
    Ok(v)
}

/// Store facts a blob must agree with, checked from its bytes before any is
/// written (F33): the header's object count is the free map's, the level is
/// L1 exactly when frames or a mark are carried, no card table yet, and
/// every slot at or past the high-water mark is a never-used one.
pub(crate) fn check_store<const S: usize>(
    bytes: &[u8],
    sections: &[Section],
    c: &Checked,
    empty_slots: &[gx_state::store::d01_store_identity_zones::Slot; S],
) -> Result<(), CodecError> {
    use gx_state::store::d01_store_identity_zones::{Header, Slot};
    use gx_state::store::d04_control_stack::Control;
    let free: u32 = region(bytes, sections, "free")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w).count_ones())
        .sum();
    let live = (S as u32).saturating_sub(free);
    if u32::from(c.header.objects) != live {
        return Err(CodecError::Invalid(Invalid::Objects {
            found: c.header.objects,
            want: live as u16,
        }));
    }
    let ctl = read(Control::ZERO, region(bytes, sections, "control"))?;
    let l1 = ctl.depth != 0 || c.mark.is_some();
    if (c.header.level == LEVEL_L1) != l1 {
        return Err(CodecError::Invalid(Invalid::Level));
    }
    if c.header.card_table_len != 0 {
        return Err(CodecError::Invalid(Invalid::CardTable));
    }
    let hi = usize::from(read(Header::ZERO, region(bytes, sections, "header"))?.slot_high);
    let slots = region(bytes, sections, "slots");
    let mut want = [0u8; Slot::SIZE];
    for (k, (got, e)) in slots
        .as_chunks::<{ Slot::SIZE }>()
        .0
        .iter()
        .zip(empty_slots)
        .enumerate()
        .skip(hi)
    {
        e.put(&mut Writer::new(&mut want))?;
        if *got != want {
            return Err(CodecError::SlotHigh { slot: k });
        }
    }
    Ok(())
}

/// The marks and records of an L1 blob's mark section, checked.
pub(crate) fn mark_parts(
    bytes: &[u8],
    at: usize,
) -> Result<
    (
        &[u8],
        [gx_state::journal::Mark; gx_state::journal::MAX_MARKS],
    ),
    CodecError,
> {
    use gx_state::journal::{MAX_MARKS, Mark};
    let n = MAX_MARKS * Mark::SIZE;
    let rest = bytes.get(at..).unwrap_or(&[]);
    let split = rest
        .len()
        .checked_sub(n)
        .ok_or(CodecError::Truncated { at, need: n })?;
    let (used, tail) = rest
        .split_at_checked(split)
        .ok_or(CodecError::Truncated { at, need: n })?;
    let mut marks = [Mark::ZERO; MAX_MARKS];
    marks.get(&mut Reader::new(tail))?;
    Ok((used, marks))
}

/// Writes an open mark buffer as the mark section (12 "L1 contents").
pub(crate) fn put_marks<const L: usize>(
    m: &MarkBuffer<L>,
    sections: usize,
    w: &mut Writer<'_>,
) -> Result<(), CodecError> {
    MarkBuffer::<L>::check_wire(m.used_bytes(), m.marks()).map_err(|_| CodecError::OpenMark)?;
    let s = schema::mark_section(sections);
    let len = m.used_bytes().len() + m.marks().len() * gx_state::journal::Mark::SIZE;
    let s = Section { bytes: len, ..s };
    put_frame(w, &s)?;
    w.bytes(m.used_bytes())?;
    m.marks().put(w)
}

macro_rules! codec {
    ($($m:ident),+) => {$(
        impl StoreCodec for schema::$m::Store {
            const SEATS: u8 = schema::$m::SEATS;
            const BYTES: usize = schema::$m::BYTES;
            const SCHEMA: u16 = schema::$m::SCHEMA;
            const MAX_BYTES: usize = schema::$m::BYTES
                + schema::frame::SIZE
                + core::mem::size_of::<gx_state::store::$m::Marks>();

            fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
                self.encode_with(&SlotOrder, out)
            }

            fn encode_with<O: ObjectOrder>(&self, order: &O, out: &mut [u8]) -> Result<usize, CodecError> {
                if out.len() < Self::BYTES {
                    return Err(CodecError::Space { need: Self::BYTES, have: out.len() });
                }
                let mut w = Writer::new(out);
                BlobHeader::ZERO.put(&mut w)?;
                schema::$m::put(self, order, &mut w)?;
                let open = self.mark_buffer.is_open();
                if open {
                    put_marks(&self.mark_buffer, schema::$m::COUNT, &mut w)?;
                }
                let end = w.at();
                let h = BlobHeader {
                    magic: MAGIC,
                    schema: Self::SCHEMA,
                    level: if self.control.depth == 0 && !open { LEVEL_L0 } else { LEVEL_L1 },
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
                let s = &schema::$m::SECTIONS;
                let c = check_blob(bytes, s, Self::SCHEMA, Self::SEATS)?;
                check_store(bytes, s, &c, &gx_state::store::$m::Store::EMPTY.slots)?;
                let marks = match c.mark {
                    Some(at) => {
                        let (used, marks) = mark_parts(bytes, at)?;
                        MarkBuffer::<{ gx_state::store::$m::MARK_BYTES }>::check_wire(used, &marks)
                            .map_err(|e| CodecError::Invalid(Invalid::Marks(e)))?;
                        Some((used, marks))
                    }
                    None => None,
                };
                let body = bytes.get(..c.end).ok_or(CodecError::Truncated { at: 0, need: c.end })?;
                let mut r = Reader::new(body);
                r.take(BlobHeader::SIZE)?;
                schema::$m::get(self, &mut r)?;
                if let Some((used, marks)) = marks {
                    self.mark_buffer
                        .load(used, &marks)
                        .map_err(|e| CodecError::Invalid(Invalid::Marks(e)))?;
                }
                Ok(())
            }
        }
    )+};
}

codec!(n4, n8);
