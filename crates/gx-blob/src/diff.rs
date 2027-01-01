//! `gx-blob::diff`: the canonical state blob: diff by facet.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("Algorithms":
//! diff); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`diff`] checks two blobs of one layout (as `decode` does), aligns their
//! sections by tag, and writes one text line per differing facet into the
//! caller's buffer, in 12's form:
//!
//! ```text
//! COUNTERS battlefield/seat1/card42#0 (counters_0): 2 vs 1 [gaussian, other]
//! ```
//!
//! Objects are aligned first by a stable key (zone, owner, card key, face,
//! then position in an ordered zone, else what the object is alone), then
//! the rest greedily by fewest differing facets among objects of one owner
//! and card key; an object left alone is a `ZONE` line, present against
//! absent. References inside a slot record (attached to, stack source,
//! attachment links) compare through that alignment, so a CIx shifted by
//! another object's change is no difference; the free map, the zone order
//! and the zone headers are covered by the objects' zones and positions.
//! Every other section compares by bytes and gives one line naming its
//! facet and its first differing byte.
//!
//! The card key is the card id (`card<id>`, `.<face>` when the face is not
//! 0) until a blob carries a card table. Nothing allocates: the alignment
//! lives in the caller's [`Work`], and a line that does not fit the buffer
//! is counted, never written in part ([`DiffError::Overflow`]).

use core::fmt::{self, Write};

use crate::codec::{CodecError, Reader, check_blob, section_range};
use crate::redact::Layout;
use crate::schema::{Section, mix};
use gx_state::event::facet::{NAMES, bit};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, END, ZoneKind, status};

/// Why two blobs could not be compared, or the report did not fit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiffError {
    /// One blob is not a blob of `layout`.
    Codec(CodecError),
    /// The work buffer is not the layout's slot count.
    Size,
    /// The buffer held `written` of `lines` lines (`bytes` bytes).
    Overflow {
        /// Lines the diff has.
        lines: usize,
        /// Lines written whole.
        written: usize,
        /// Bytes written.
        bytes: usize,
    },
}

/// A diff that fit: its lines and the bytes they take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Report {
    /// Lines written, one per differing facet.
    pub lines: usize,
    /// Bytes written.
    pub bytes: usize,
}

/// No partner.
const NONE: u16 = u16::MAX;

/// The caller's alignment buffers for `S` slots.
#[derive(Clone)]
pub struct Work<const S: usize> {
    a_to_b: [u16; S],
    b_to_a: [u16; S],
    pos_a: [u16; S],
    pos_b: [u16; S],
}

impl<const S: usize> Work<S> {
    /// Empty buffers.
    pub const ZERO: Self = Self {
        a_to_b: [NONE; S],
        b_to_a: [NONE; S],
        pos_a: [END; S],
        pos_b: [END; S],
    };

    /// The object of blob b paired with CIx `a` of blob a.
    pub fn partner(&self, a: usize) -> Option<usize> {
        self.a_to_b
            .get(a)
            .filter(|&&b| b != NONE)
            .map(|&b| usize::from(b))
    }
}

/// How a slot field compares.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ref {
    /// By value.
    Plain,
    /// An ObjRef: its slot through the alignment.
    Obj,
    /// A `CIx + 1` link (0 none) through the alignment.
    Plus1,
}

/// One compared part of a slot record: its name, facet and value.
type Field = (&'static str, u8, Ref, fn(&Slot) -> u64);

const OTHER_STATUS: u16 = !(status::TAPPED
    | status::PHASED_OUT
    | status::FACE_DOWN
    | status::ATTACKING
    | status::BLOCKING
    | status::DEATHTOUCHED
    | status::REVEALED
    | status::SICK
    | status::PILE_DOWN
    | status::STICKERED);

/// Every slot field, with its facet (docs/hld/spec/facets.toml).
const FIELDS: [Field; 36] = [
    ("zone", bit::ZONE, Ref::Plain, |s| u64::from(s.zone)),
    ("incarnation", bit::INCARNATION, Ref::Plain, |s| {
        u64::from(s.incarnation)
    }),
    ("owner", bit::OWNER, Ref::Plain, |s| u64::from(s.owner())),
    ("cmdr", bit::OWNER, Ref::Plain, |s| u64::from(s.cmdr & 3)),
    ("protector", bit::DESIGNATION, Ref::Plain, |s| {
        u64::from((s.cmdr >> 2) & 0x0f)
    }),
    ("controller", bit::CONTROLLER, Ref::Plain, |s| {
        u64::from(s.controller())
    }),
    // `ctl_base` splits as in `gx-state` `event::verify`: the low nibble is
    // the controller layer 2 starts from, the high nibble the Class level
    // and face designation (CR 717.2b), a `chars` input.
    ("ctl_base", bit::CONTROLLER, Ref::Plain, |s| {
        u64::from(s.ctl_base & 0x0f)
    }),
    ("chars_base", bit::CHARS_BASE, Ref::Plain, |s| {
        u64::from(s.ctl_base >> 4)
    }),
    ("known", bit::KNOWN, Ref::Plain, |s| u64::from(s.known)),
    ("revealed", bit::KNOWN, Ref::Plain, |s| {
        u64::from(s.status & status::REVEALED)
    }),
    ("tapped", bit::TAPPED, Ref::Plain, |s| {
        u64::from(s.status & status::TAPPED)
    }),
    ("phased_out", bit::PHASING, Ref::Plain, |s| {
        u64::from(s.status & status::PHASED_OUT)
    }),
    ("face_down", bit::FACE_DOWN, Ref::Plain, |s| {
        u64::from(s.status & status::FACE_DOWN)
    }),
    ("down", bit::FACE_DOWN, Ref::Plain, |s| u64::from(s.down)),
    ("card", bit::CHARS_BASE, Ref::Plain, |s| u64::from(s.card)),
    ("face", bit::CHARS_BASE, Ref::Plain, |s| u64::from(s.face)),
    ("base", bit::CHARS_BASE, Ref::Plain, |s| u64::from(s.base)),
    ("status", bit::CHARS_BASE, Ref::Plain, |s| {
        u64::from(s.status & OTHER_STATUS)
    }),
    ("counters_0", bit::COUNTERS, Ref::Plain, |s| {
        u64::from(s.counters_0)
    }),
    ("counters_1", bit::COUNTERS, Ref::Plain, |s| {
        u64::from(s.counters_1)
    }),
    ("counters_2", bit::COUNTERS, Ref::Plain, |s| {
        u64::from(s.counters_2)
    }),
    ("spill", bit::COUNTERS, Ref::Plain, |s| u64::from(s.spill)),
    ("damage", bit::DAMAGE, Ref::Plain, |s| u64::from(s.damage)),
    ("deathtouched", bit::DEATHTOUCHED, Ref::Plain, |s| {
        u64::from(s.status & status::DEATHTOUCHED)
    }),
    ("timestamp", bit::TIMESTAMP, Ref::Plain, |s| {
        u64::from(s.timestamp)
    }),
    ("sick", bit::CONTROL_SINCE, Ref::Plain, |s| {
        u64::from(s.status & status::SICK)
    }),
    ("attached", bit::ATTACH, Ref::Obj, |s| u64::from(s.attached)),
    ("attach_head", bit::ATTACH, Ref::Plus1, |s| {
        u64::from(s.attach_head)
    }),
    ("attach_next", bit::ATTACH, Ref::Plus1, |s| {
        u64::from(s.attach_next)
    }),
    ("combat", bit::COMBAT, Ref::Plain, |s| {
        u64::from(s.status & (status::ATTACKING | status::BLOCKING))
    }),
    ("stack_source", bit::STACK, Ref::Obj, |s| {
        u64::from(s.stack_source)
    }),
    ("cast", bit::STACK, Ref::Plain, |s| {
        u64::from(s.cast_x)
            | u64::from(s.cast_flags) << 16
            | u64::from(s.stack_ability) << 32
            | u64::from(s.cast_as) << 48
    }),
    ("runs", bit::STACK, Ref::Plain, |s| {
        u64::from(s.targets_at) | u64::from(s.choice_at) << 16
    }),
    ("pile", bit::PILE, Ref::Plain, |s| {
        u64::from(s.pile) | u64::from(s.status & status::PILE_DOWN) << 16
    }),
    ("stickered", bit::STICKERS, Ref::Plain, |s| {
        u64::from(s.status & status::STICKERED)
    }),
    ("origin", bit::NEST, Ref::Plain, |s| u64::from(s.origin)),
];

/// `(field, facet)` names of every slot field the diff compares, in its
/// order; for the test that every field prints a line under its facet.
#[doc(hidden)]
pub fn field_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    FIELDS.iter().map(|(n, f, _, _)| (*n, facet_name(*f)))
}

/// The facet of a non-slot section (sections covered by the objects: none).
fn section_facet(name: &str) -> Option<u8> {
    Some(match name {
        "slots" | "free" | "order" | "zones" => return None,
        "header" => bit::GAME,
        "seats" => bit::SEAT_STATUS,
        // The facts word and seat facts: a designation owns them (`DESIGNATION`).
        "facts" | "seat_facts" => bit::DESIGNATION,
        "cmd_damage" => bit::CMDR_DAMAGE,
        "lki" | "lki_free" | "lki_spill_pool" | "lki_spill" => bit::LKI,
        "control" | "frames" => bit::CONTROL,
        "turn_plan" => bit::TURN_PLAN,
        "pending" | "trig_records" | "trig_free" => bit::PENDING,
        "delayed" | "delayed_free" => bit::DELAYED,
        "shields" | "shields_free" => bit::SHIELDS,
        "ce" | "ce_free" | "locked" | "locked_free" => bit::CE,
        "combat" | "combatants" | "block_pairs" => bit::COMBAT,
        "targets" | "targets_free" | "choices" | "choices_free" => bit::STACK,
        "counter_spill" | "counter_free" => bit::COUNTERS,
        "links" | "links_free" => bit::LINK,
        "patches" | "patches_free" => bit::CHARS_BASE,
        "piles" | "piles_free" => bit::PILE,
        "stickers" | "stickers_free" => bit::STICKERS,
        "history" => bit::HISTORY,
        _ => bit::GAME,
    })
}

/// A facet's name.
fn facet_name(f: u8) -> &'static str {
    NAMES.get(usize::from(f)).copied().unwrap_or("FACET")
}

/// The payload of section `name` in a checked blob.
fn payload<'a>(blob: &'a [u8], sections: &[Section], name: &str) -> &'a [u8] {
    section_range(blob, sections, name)
        .and_then(|(s, e)| blob.get(s..e))
        .unwrap_or(&[])
}

/// Slot record `i` of a slots payload.
fn slot(slots: &[u8], i: usize) -> Slot {
    use crate::schema::Wire;
    let mut s = Slot::ZERO;
    let at = i * Slot::SIZE;
    if let Some(b) = slots.get(at..at + Slot::SIZE) {
        let _ = s.get(&mut Reader::new(b));
    }
    s
}

/// Each CIx's position in an ordered zone (library, graveyard, stack).
fn positions(blob: &[u8], l: &Layout, pos: &mut [u16]) {
    pos.fill(END);
    let n = usize::from(l.seats);
    let index = zone::header_index(n);
    let zones = payload(blob, l.sections, "zones");
    let order = payload(blob, l.sections, "order");
    for (z, &h) in index.iter().enumerate() {
        if h == zone::NONE || !zone::repositions(z as u8, n) {
            continue;
        }
        let at = usize::from(h) * 4;
        let Some(&[s0, s1, n0, n1]) = zones.get(at..at + 4) else {
            continue;
        };
        let (start, len) = (
            usize::from(u16::from_le_bytes([s0, s1])),
            usize::from(u16::from_le_bytes([n0, n1])),
        );
        let seg = order.get(2 * start..2 * (start + len)).unwrap_or(&[]);
        for (p, c) in seg.as_chunks::<2>().0.iter().enumerate() {
            if let Some(x) = pos.get_mut(usize::from(u16::from_le_bytes(*c))) {
                *x = p as u16;
            }
        }
    }
}

/// What an object is alone, for the stable key: every plain field but the
/// timestamp and incarnation.
fn ident(s: &Slot) -> u64 {
    FIELDS
        .iter()
        .filter(|(n, _, r, _)| *r == Ref::Plain && !matches!(*n, "timestamp" | "incarnation"))
        .fold(0x6964, |h, (_, _, _, f)| mix(h, f(s)))
}

/// One side of the comparison.
struct Side<'a> {
    slots: &'a [u8],
    pos: &'a [u16],
}

impl Side<'_> {
    fn get(&self, i: usize) -> (Slot, u16) {
        (slot(self.slots, i), self.pos.get(i).copied().unwrap_or(END))
    }
}

/// A field of `x` (blob a) mapped into blob b's CIx through `a_to_b`.
fn mapped(r: Ref, v: u64, a_to_b: &[u16]) -> u64 {
    let to = |c: usize| a_to_b.get(c).copied().filter(|&b| b != NONE);
    match r {
        Ref::Plain => v,
        Ref::Obj => {
            let o = ObjRef::from_u32(v as u32);
            match (o.incarnation, to(usize::from(o.slot))) {
                (0, _) | (_, None) => v,
                (i, Some(b)) => u64::from(
                    ObjRef {
                        slot: b,
                        incarnation: i,
                    }
                    .to_u32(),
                ),
            }
        }
        Ref::Plus1 => match v.checked_sub(1).and_then(|c| to(c as usize)) {
            Some(b) => u64::from(b) + 1,
            None => v,
        },
    }
}

/// The facets on which `x` (blob a) and `y` (blob b) differ, as a mask, with
/// position in an ordered zone as `ORDER`.
fn facets(x: &(Slot, u16), y: &(Slot, u16), a_to_b: &[u16]) -> u64 {
    let mut m = 0u64;
    for (_, f, r, get) in FIELDS.iter() {
        if mapped(*r, get(&x.0), a_to_b) != get(&y.0) {
            m |= 1 << f;
        }
    }
    if x.1 != y.1 {
        m |= 1 << bit::ORDER;
    }
    m
}

/// The text buffer: whole lines only, every line counted.
struct Out<'a> {
    buf: &'a mut [u8],
    at: usize,
    lines: usize,
    written: usize,
}

/// One line being formatted, cut at its capacity.
struct Line {
    b: [u8; 200],
    n: usize,
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &c in s.as_bytes() {
            if let Some(x) = self.b.get_mut(self.n) {
                *x = c;
                self.n += 1;
            }
        }
        Ok(())
    }
}

impl Out<'_> {
    fn line(&mut self, args: fmt::Arguments<'_>) {
        let mut l = Line { b: [0; 200], n: 0 };
        let _ = l.write_fmt(args);
        let _ = l.write_str("\n");
        self.lines += 1;
        if self.written + 1 < self.lines {
            return;
        }
        let end = self.at + l.n;
        if let (Some(dst), Some(src)) = (self.buf.get_mut(self.at..end), l.b.get(..l.n)) {
            dst.copy_from_slice(src);
            self.at = end;
            self.written += 1;
        }
    }
}

/// A zone's name in a line.
fn zone_name(z: u8, n: usize) -> &'static str {
    match zone::kind(z, n) {
        ZoneKind::Library => "library",
        ZoneKind::Hand => "hand",
        ZoneKind::Graveyard => "graveyard",
        ZoneKind::Battlefield => "battlefield",
        ZoneKind::Stack => "stack",
        ZoneKind::Exile => "exile",
        ZoneKind::Command => "command",
        ZoneKind::AttractionDeck => "attraction deck",
        ZoneKind::Junkyard => "junkyard",
        ZoneKind::None => "none",
        _ => "reserved",
    }
}

/// An object's name: zone/seat/card key#n, n counting the objects before
/// it in its blob with the same zone, owner and card key.
struct Name<'a> {
    side: &'a Side<'a>,
    cix: usize,
    n: usize,
}

impl fmt::Display for Name<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (s, _) = self.side.get(self.cix);
        let same =
            |o: &Slot| (o.zone, o.owner(), o.card, o.face) == (s.zone, s.owner(), s.card, s.face);
        let k = (0..self.cix)
            .filter(|&i| same(&slot(self.side.slots, i)))
            .count();
        write!(
            f,
            "{}/seat{}/card{}",
            zone_name(s.zone, self.n),
            s.owner(),
            s.card
        )?;
        if s.face != 0 {
            write!(f, ".{}", s.face)?;
        }
        write!(f, "#{k}")
    }
}

/// Live CIx of a side: those whose zone is not `NONE`.
fn live(side: &Side<'_>, k: usize) -> bool {
    side.get(k).0.zone != zone::NONE
}

/// Phase 1: pair objects equal on the stable key; with `ts`, equal in
/// timestamp (rank) too, so twins alike but for rank pair with their own.
fn pair_stable(a: &Side<'_>, b: &Side<'_>, w: (&mut [u16], &mut [u16]), ts: bool) {
    let (a_to_b, b_to_a) = w;
    let sk = |x: &(Slot, u16)| {
        let s = &x.0;
        let alone = if x.1 == END { ident(s) } else { u64::from(x.1) };
        let t = if ts { s.timestamp } else { 0 };
        (s.zone, s.owner(), s.card, s.face, alone, t)
    };
    for i in 0..a_to_b.len() {
        let x = a.get(i);
        if x.0.zone == zone::NONE || a_to_b.get(i) != Some(&NONE) {
            continue;
        }
        let k = sk(&x);
        let found = (0..b_to_a.len())
            .find(|&j| b_to_a.get(j) == Some(&NONE) && live(b, j) && sk(&b.get(j)) == k);
        if let Some(j) = found {
            set_pair(a_to_b, b_to_a, i, j);
        }
    }
}

fn set_pair(a_to_b: &mut [u16], b_to_a: &mut [u16], i: usize, j: usize) {
    if let Some(x) = a_to_b.get_mut(i) {
        *x = j as u16;
    }
    if let Some(x) = b_to_a.get_mut(j) {
        *x = i as u16;
    }
}

/// Phase 2: pair the rest by owner and card key, fewest differing facets.
fn pair_greedy(a: &Side<'_>, b: &Side<'_>, a_to_b: &mut [u16], b_to_a: &mut [u16]) {
    for i in 0..a_to_b.len() {
        let x = a.get(i);
        if x.0.zone == zone::NONE || a_to_b.get(i) != Some(&NONE) {
            continue;
        }
        let mut best: Option<(u32, usize)> = None;
        for j in 0..b_to_a.len() {
            let y = b.get(j);
            let free = b_to_a.get(j) == Some(&NONE) && y.0.zone != zone::NONE;
            if !free || (y.0.owner(), y.0.card) != (x.0.owner(), x.0.card) {
                continue;
            }
            let d = facets(&x, &y, a_to_b).count_ones();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, j));
            }
        }
        if let Some((_, j)) = best {
            set_pair(a_to_b, b_to_a, i, j);
        }
    }
}

/// Lines for paired and unpaired objects, in blob a's CIx order, then blob
/// b's unpaired objects.
fn object_lines(
    a: &Side<'_>,
    b: &Side<'_>,
    w: (&[u16], &[u16]),
    n: usize,
    labels: [&str; 2],
    o: &mut Out<'_>,
) {
    let (a_to_b, b_to_a) = w;
    let [la, lb] = labels;
    for i in 0..a_to_b.len() {
        let x = a.get(i);
        if x.0.zone == zone::NONE {
            continue;
        }
        let name = Name { side: a, cix: i, n };
        let Some(j) = a_to_b.get(i).copied().filter(|&j| j != NONE) else {
            o.line(format_args!("ZONE {name}: present vs absent [{la}, {lb}]"));
            continue;
        };
        let y = b.get(usize::from(j));
        let mask = facets(&x, &y, a_to_b);
        facet_lines(&x, &y, mask, a_to_b, &name, labels, o);
    }
    for j in 0..b_to_a.len() {
        if live(b, j) && b_to_a.get(j) == Some(&NONE) {
            let name = Name { side: b, cix: j, n };
            o.line(format_args!("ZONE {name}: absent vs present [{la}, {lb}]"));
        }
    }
}

/// One line per facet in `mask`: its first differing field.
fn facet_lines(
    x: &(Slot, u16),
    y: &(Slot, u16),
    mask: u64,
    a_to_b: &[u16],
    name: &Name<'_>,
    labels: [&str; 2],
    o: &mut Out<'_>,
) {
    let mut m = mask;
    while m != 0 {
        let f = m.trailing_zeros() as u8;
        m &= m - 1;
        let (field, va, vb) = if f == bit::ORDER {
            ("position", u64::from(x.1), u64::from(y.1))
        } else {
            FIELDS
                .iter()
                .find(|(_, ff, r, get)| *ff == f && mapped(*r, get(&x.0), a_to_b) != get(&y.0))
                .map_or(("", 0, 0), |(n, _, _, get)| (*n, get(&x.0), get(&y.0)))
        };
        let [la, lb] = labels;
        o.line(format_args!(
            "{} {name} ({field}): {va} vs {vb} [{la}, {lb}]",
            facet_name(f)
        ));
    }
}

/// Lines for the sections compared by bytes.
fn section_lines(a: &[u8], b: &[u8], l: &Layout, labels: [&str; 2], o: &mut Out<'_>) {
    for s in l.sections {
        let Some(f) = section_facet(s.name) else {
            continue;
        };
        let (pa, pb) = (
            payload(a, l.sections, s.name),
            payload(b, l.sections, s.name),
        );
        if pa != pb {
            let k = pa
                .iter()
                .zip(pb)
                .position(|(x, y)| x != y)
                .unwrap_or(pa.len().min(pb.len()));
            let (va, vb) = (
                pa.get(k).copied().unwrap_or(0),
                pb.get(k).copied().unwrap_or(0),
            );
            let [la, lb] = labels;
            o.line(format_args!(
                "{} {} (+{k}): {va:#04x} vs {vb:#04x} [{la}, {lb}]",
                facet_name(f),
                s.name
            ));
        }
    }
}

/// Writes one line per differing facet of blobs `a` and `b` (both of
/// `layout`) into `out`; `labels` name the two sides.
pub fn diff<const S: usize>(
    layout: &Layout,
    a: &[u8],
    b: &[u8],
    labels: [&str; 2],
    w: &mut Work<S>,
    out: &mut [u8],
) -> Result<Report, DiffError> {
    let check = |x: &[u8]| check_blob(x, layout.sections, layout.schema, layout.seats);
    check(a).map_err(DiffError::Codec)?;
    check(b).map_err(DiffError::Codec)?;
    let (sa, sb) = (
        payload(a, layout.sections, "slots"),
        payload(b, layout.sections, "slots"),
    );
    if sa.len() != S * Slot::SIZE {
        return Err(DiffError::Size);
    }
    positions(a, layout, &mut w.pos_a);
    positions(b, layout, &mut w.pos_b);
    let (side_a, side_b) = (
        Side {
            slots: sa,
            pos: &w.pos_a,
        },
        Side {
            slots: sb,
            pos: &w.pos_b,
        },
    );
    w.a_to_b.fill(NONE);
    w.b_to_a.fill(NONE);
    for ts in [true, false] {
        pair_stable(&side_a, &side_b, (&mut w.a_to_b, &mut w.b_to_a), ts);
    }
    pair_greedy(&side_a, &side_b, &mut w.a_to_b, &mut w.b_to_a);
    let mut o = Out {
        buf: out,
        at: 0,
        lines: 0,
        written: 0,
    };
    let n = usize::from(layout.seats);
    object_lines(&side_a, &side_b, (&w.a_to_b, &w.b_to_a), n, labels, &mut o);
    section_lines(a, b, layout, labels, &mut o);
    if o.written < o.lines {
        return Err(DiffError::Overflow {
            lines: o.lines,
            written: o.written,
            bytes: o.at,
        });
    }
    Ok(Report {
        lines: o.lines,
        bytes: o.at,
    })
}
