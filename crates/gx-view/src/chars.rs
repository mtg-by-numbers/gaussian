//! `gx-view::chars`: CR 613 characteristics and signatures, one entry per slot (D9).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("The walk over
//! R", "Started is per effect"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A refresh walks the re-derive set R through the layers in order (613.1,
//! 613.4), layer-major: every entry of a layer, in `ce`'s walk order (CDAs
//! first, 613.3; then timestamp, 613.7), is applied to its members in R.
//! R is the slots whose dirty facets meet [`SLOT_INPUTS`]. It is every slot
//! (the full-R fallback) on a first build, when `ce`'s entry set changed,
//! when a dirty slot is the source of an entry that reaches other objects,
//! and while an entry that removes abilities is live (whose sources must be
//! walked for 613.6). An effect that started in an earlier layer keeps
//! applying to the same objects even if its ability is gone (613.6, one
//! started bit per effect id); a static whose ability is gone before its
//! first layer is dormant.
//!
//! Not built: layers 1a, 1b and 3, player and rules effects, and 613.8
//! dependencies; a pull with an entry in one of them reports
//! [`DeriveError::NotBuilt`]. Text maps and the `chars` spill pool are not
//! built either; a face's subtypes are the program's ([`subtypes`]), and an
//! entry holds its own only after a layer-4 change. Nothing allocates.
//!
//! Keyword bits (02 "Keyword bits"): layer 0 takes the face's printed
//! keywords, layer 6 adds and removes them (`AddKeywords`, `RemoveKeywords`,
//! and `RemoveAll`, which also sets `LOST_ALL`), and keyword counters
//! (CR 122.1b) add theirs at their timestamps within layer 6.

use crate::ce::part::{Op, Part, Rel, copy_val, layer, zone_bit};
use crate::ce::{self, flag};
use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, View, ViewId, Work, seat_bit,
};
use gx_state::event::chars_field as cf;
use gx_state::event::emit::ce_scope;
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d06_layers::{CeEntry, ChEntry};
use gx_state::zone::{self, status};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::Chars;

/// Store facets `chars` reads per slot: 06's `CHAR_INPUTS` and the status
/// facets its signature copies (`CONTROL_SINCE` owns `status::SICK`, F2).
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CHARS_BASE
    | facet::COUNTERS
    | facet::TIMESTAMP
    | facet::ATTACH
    | facet::CONTROLLER
    | facet::OWNER
    | facet::DESIGNATION
    | facet::CE
    | facet::TAPPED
    | facet::PHASING
    | facet::FACE_DOWN
    | facet::COMBAT
    | facet::CONTROL_SINCE
    | facet::STACK;

/// Most slots of R the walk lists once; a larger R is read from its set.
const RLIST: usize = 16;

/// R's members: its list when it has one, else the set's bits.
fn r_slots<'a>(list: &'a [u16], set: &'a [u32]) -> impl Iterator<Item = usize> + 'a {
    let set = if list.is_empty() { set } else { &[] };
    list.iter()
        .map(|&o| usize::from(o))
        .chain(derive::members(set))
}

/// Slot-set words the walk holds on its stack for one entry's members: the
/// eight-seat store's S (D17), the largest layout.
const MAX_WORDS: usize = gx_state::store::n8::SET_WORDS;

/// `ChEntry.flags` bits (06-ch-entry.toml).
pub mod ch_flag;

// ---------------------------------------------------------------- signature

/// Signature field bit positions, in 02-signature.toml's field order.
pub mod sig;

mod copy;
pub use copy::{ability_face, copies, face_of};
mod keyword;
mod patch;
mod seed;
mod subtype;
pub use keyword::{has, kw};
use patch::{diff, patch_status};
use seed::seed;
pub use subtype::{candidate, of as subtypes};

fn field(s: u128, at: u32, bits: u32) -> u64 {
    ((s >> at) & ((1u128 << bits) - 1)) as u64
}

fn set_field(s: &mut u128, at: u32, bits: u32, v: u64) {
    let m = ((1u128 << bits) - 1) << at;
    *s = (*s & !m) | (((v as u128) << at) & m);
}

fn sig_of(e: &ChEntry) -> u128 {
    u128::from_le_bytes(e.signature)
}

/// The signature colour byte from colours `c`: the WUBRG bits 0 to 4 as
/// given, bit 5 (colourless) iff none, bit 6 (multicoloured) iff two or more
/// (02-signature `colours`, CR 105.2).
pub const fn colour_byte(c: u64) -> u64 {
    let wubrg = c & 0x1f;
    let mut b = wubrg;
    if wubrg == 0 {
        b |= 1 << 5;
    }
    if wubrg.count_ones() >= 2 {
        b |= 1 << 6;
    }
    b
}

/// Signature status bits from the store's slot (02-signature `status`): an
/// ability on the stack is an ability, not a spell or card (CR 113.1, 112.1);
/// a copy of a spell is no card (CR 707.10a, 108.2b).
fn status_bits(slot: &gx_state::store::d01_store_identity_zones::Slot, zone_b: u8) -> u64 {
    let st = slot.status;
    let mut b = (st & 0x3f) as u64; // tapped, flipped, face-down, phased out, token, copy
    let map = [
        (status::TRANSFORMED, 6),
        (status::ATTACKING, 7),
        (status::BLOCKING, 8),
        (status::SICK, 10),
    ];
    for (bit, at) in map {
        if st & bit != 0 {
            b |= 1 << at;
        }
    }
    let ability = zone_b == zone_bit::STACK && slot.stack_source != 0;
    let token = st & status::TOKEN != 0;
    let copy = st & status::COPY != 0;
    if ability {
        b |= 1 << 12;
    } else if zone_b == zone_bit::STACK {
        b |= 1 << 11;
    }
    if !token && !copy && !ability {
        b |= 1 << 13;
    }
    if zone_b == zone_bit::BATTLEFIELD {
        b |= 1 << 14;
    }
    b
}

// ---------------------------------------------------------------- codec

/// The `flags` byte of slot `slot`'s entry in `b` alone, at its generated
/// offset (06-ch-entry), without decoding the other 47 bytes: the index
/// refreshes read only `LOST_ALL` (CR 613.1f). 0 past the end, as [`entry_at`].
pub(crate) fn flags_at(b: &[u8], slot: usize) -> u8 {
    b.get(ChEntry::SIZE * slot + core::mem::offset_of!(ChEntry, flags))
        .copied()
        .unwrap_or(0)
}

pub(crate) fn entry_at(b: &[u8], slot: usize) -> ChEntry {
    let at = ChEntry::SIZE * slot;
    let Some(x) = b.get(at..at + ChEntry::SIZE) else {
        return ChEntry::ZERO;
    };
    let byte = |i: usize| x.get(i).copied().unwrap_or(0);
    let u16_at = |i: usize| u16::from_le_bytes([byte(i), byte(i + 1)]);
    let u32_at = |i: usize| u32::from_le_bytes([byte(i), byte(i + 1), byte(i + 2), byte(i + 3)]);
    let mut e = ChEntry::ZERO;
    for (k, d) in e.signature.iter_mut().enumerate() {
        *d = byte(k);
    }
    let mut at = 16;
    let mut next = |n: usize| {
        let a = at;
        at += n;
        a
    };
    e.copy = u32_at(next(4));
    e.name = u32_at(next(4));
    e.power = u16_at(next(2)) as i16;
    e.toughness = u16_at(next(2)) as i16;
    e.r#gen = u16_at(next(2));
    e.changed = u16_at(next(2));
    for s in &mut e.subtypes {
        *s = u16_at(next(2));
    }
    e.spill = u16_at(next(2));
    let i = next(6);
    e.mana_value = byte(i);
    e.bits_controller = byte(i + 1);
    e.flags = byte(i + 2);
    e.text_map = byte(i + 3);
    e.granted = byte(i + 4);
    e.protection = byte(i + 5);
    e
}

fn put_entry(b: &mut [u8], slot: usize, e: &ChEntry) {
    let at = ChEntry::SIZE * slot;
    let Some(x) = b.get_mut(at..at + ChEntry::SIZE) else {
        return;
    };
    let mut w = Vec48 { b: x, at: 0 };
    w.put(&e.signature);
    w.put(&e.copy.to_le_bytes());
    w.put(&e.name.to_le_bytes());
    w.put(&e.power.to_le_bytes());
    w.put(&e.toughness.to_le_bytes());
    w.put(&e.r#gen.to_le_bytes());
    w.put(&e.changed.to_le_bytes());
    for s in e.subtypes {
        w.put(&s.to_le_bytes());
    }
    w.put(&e.spill.to_le_bytes());
    w.put(&[
        e.mana_value,
        e.bits_controller,
        e.flags,
        e.text_map,
        e.granted,
        e.protection,
    ]);
}

struct Vec48<'a> {
    b: &'a mut [u8],
    at: usize,
}
impl Vec48<'_> {
    fn put(&mut self, x: &[u8]) {
        if let Some(d) = self.b.get_mut(self.at..self.at + x.len()) {
            d.copy_from_slice(x);
        }
        self.at += x.len();
    }
}

// ---------------------------------------------------------------- read

/// Slot `slot`'s current entry (pull first). `trig_index`, `repl_index` and
/// `sba_cand`'s object checks read through this and the helpers below.
pub fn get(v: &View<'_>, slot: usize) -> Option<ChEntry> {
    (slot < v.s).then(|| entry_at(v.chars, slot))
}

/// The entry a 48-byte copy holds (an LKI record's `chars_copy`, D17).
pub fn from_bytes(b: &[u8]) -> ChEntry {
    entry_at(b, 0)
}

/// Toughness after layer 7 (CR 613.4; 704.5f, 704.5g read it).
pub fn toughness(v: &View<'_>, slot: usize) -> Option<i16> {
    get(v, slot).map(|e| e.toughness)
}

/// Power after layer 7.
pub fn power(v: &View<'_>, slot: usize) -> Option<i16> {
    get(v, slot).map(|e| e.power)
}

/// Card types after layer 4 (02-signature bit order).
pub fn types(e: &ChEntry) -> u16 {
    field(sig_of(e), sig::TYPES, 16) as u16
}

/// Colours after layer 5.
pub fn colours(e: &ChEntry) -> u8 {
    field(sig_of(e), sig::COLOURS, 8) as u8
}

/// Keywords after layer 6 (48 bits).
pub fn keywords(e: &ChEntry) -> u64 {
    field(sig_of(e), sig::KEYWORDS, 48)
}

/// The (epoch, `gen`) pair a reader keeps to tell whether a slot changed (06 "Data").
pub fn version(v: &View<'_>, slot: usize) -> (u32, u16) {
    let g = get(v, slot).map_or(0, |e| e.r#gen);
    (v.view_generation(derive::CHARS_EPOCH), g)
}

/// Pulls `chars` current (and `ce` before it).
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}

// ---------------------------------------------------------------- walk

/// Layer 0 of slot `si`: the face's values and the store's controller,
/// owner, zone and status (06 "Layers and sublayers"). The controller is
/// the slot's base (`ctl_base`, CR 110.2) while the store controller follows
/// a control effect away from it: one byte test per walked slot, 0 in a game
/// with no control change.
fn base(f: &Facts<'_>, prog: &dyn Program, si: usize) -> ChEntry {
    let mut e = ChEntry::ZERO;
    let Some(slot) = f.slots.get(si) else {
        return e;
    };
    if slot.zone == zone::NONE {
        return e;
    }
    let (face, copy) = copy::layer0(prog, slot);
    let zb = ce::zone_bit_of(slot.zone, f.n);
    let mut s = 0u128;
    set_field(&mut s, sig::TYPES, 16, face.types as u64);
    set_field(&mut s, sig::SUPER, 8, face.supertypes as u64);
    set_field(&mut s, sig::COLOURS, 8, colour_byte(face.colours as u64));
    let ctl = match slot.ctl_base & 0xF {
        0 => slot.controller(),
        b => b - 1,
    };
    set_field(&mut s, sig::CTL, 8, seat_bit(ctl as usize) as u64);
    set_field(
        &mut s,
        sig::OWNER,
        8,
        seat_bit(slot.owner() as usize) as u64,
    );
    set_field(&mut s, sig::ZONE, 8, zb as u64);
    set_field(&mut s, sig::STATUS, 16, status_bits(slot, zb));
    set_field(&mut s, sig::KEYWORDS, 48, face.keywords);
    e.signature = s.to_le_bytes();
    if face.keywords & kw::PROTECTION != 0 {
        e.protection = face.protection;
    }
    e.name = face.name;
    e.power = face.power;
    e.toughness = face.toughness;
    e.mana_value = face.mana_value;
    e.copy = copy;
    e.set_controller(ctl);
    e
}

/// Who controls effect `e` (the record's controller, or the source's chars controller).
fn effect_controller(f: &Facts<'_>, walk: &[ChEntry], e: &CeEntry) -> u8 {
    if e.record != ce::NO_RECORD {
        return f.ce.get(e.record as usize).map_or(0, |r| r.controller());
    }
    let src = e.src as u16 as usize;
    walk.get(src).map_or(0, |w| w.controller())
}

struct Walk<'w, 'f> {
    f: &'w Facts<'f>,
    prog: &'w dyn Program,
    walk: &'w mut [ChEntry],
    started: &'w mut [u32],
    sets: &'w mut [u32],
    words: usize,
    /// R's slots, ascending, when there are at most [`RLIST`] of them: what
    /// each entry's members are tested against, listed once so an entry
    /// costs |R| and not S/32 words twice. Empty when R is larger (the walk
    /// then reads set 0).
    rlist: &'w [u16],
    /// Effect ids holding a fixed member set, by set index - 1.
    fixed: [u16; 63],
    nfixed: usize,
}

impl Walk<'_, '_> {
    fn fixed_set(&self, effect: u16) -> Option<usize> {
        self.fixed
            .get(..self.nfixed)?
            .iter()
            .position(|&x| x == effect)
            .map(|i| i + 1)
    }

    /// Whether `o` passes `e`'s scope in the walk as it stands (611.2c
    /// locked, 611.3a filter); `you` is the effect's controller, taken before
    /// the entry applies (F3). A phased-out permanent is not on the
    /// battlefield for a battlefield effect (702.26b).
    fn scoped(&self, e: &CeEntry, p: &Part, you: u8, o: usize) -> bool {
        if let Some(set) = ce_scope::set(e.scope) {
            let w = self.words;
            return derive::has(self.f.locked.get(set * w..(set + 1) * w).unwrap_or(&[]), o);
        }
        if e.scope != ce_scope::NONE {
            return self.f.resolve(e.scope) == Some(o);
        }
        let src = e.src as u16 as usize;
        let fl = &p.filter;
        // "Enchanted" or "equipped": the object the source is attached to
        // now (CR 301.5f, 303.4m); the link is read each walk, so a move of
        // the attachment re-walks both hosts (emit dirties them).
        if fl.attached {
            return self.f.resolve(e.src).is_some()
                && self
                    .f
                    .slots
                    .get(src)
                    .and_then(|x| self.f.resolve(x.attached))
                    == Some(o);
        }
        if fl.self_only || p.cda {
            return o == src && self.f.resolve(e.src).is_some();
        }
        let Some(w) = self.walk.get(o) else {
            return false;
        };
        let s = sig_of(w);
        let phased = self
            .f
            .slots
            .get(o)
            .is_some_and(|x| x.status & status::PHASED_OUT != 0);
        if field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD
            || phased
            || (fl.other && self.f.resolve(e.src) == Some(o))
        {
            return false;
        }
        if fl.types_any != 0 && field(s, sig::TYPES, 16) as u16 & fl.types_any == 0 {
            return false;
        }
        match fl.ctl {
            Rel::Any => true,
            Rel::You => w.controller() == you,
            Rel::Opponent => w.controller() != you,
        }
    }

    /// Whether `e` applies in this walk: a record always; a static while
    /// its source still has its abilities, or once started (613.6).
    fn live(&self, e: &CeEntry) -> bool {
        if e.record != ce::NO_RECORD || derive::has(self.started, e.effect as usize) {
            return true;
        }
        let src = e.src as u16 as usize;
        self.walk
            .get(src)
            .is_some_and(|w| w.flags & ch_flag::LOST_ALL == 0)
    }

    /// `e`'s members in R, decided for every slot before any slot changes
    /// (613.6, F3): its fixed set once started, else its scope now.
    fn members(&self, e: &CeEntry, p: &Part, fixed: Option<usize>, out: &mut [u32]) {
        let w = self.words;
        let you = effect_controller(self.f, self.walk, e);
        let set = fixed.and_then(|k| self.sets.get(k * w..(k + 1) * w));
        for o in r_slots(self.rlist, self.sets.get(..w).unwrap_or(&[])) {
            let member = match set {
                Some(set) => derive::has(set, o),
                None => self.scoped(e, p, you, o),
            };
            derive::put(out, o, member);
        }
    }

    /// Applies `e` to its members in R. More than 63 started multi-part
    /// effects is a capacity stall (06 "Cost and allocation", F7).
    fn apply_entry(&mut self, e: &CeEntry) -> Result<(), DeriveError> {
        let Some(p) = self.prog.part(e.routine, e.part) else {
            return Ok(());
        };
        if !self.live(e) {
            return Ok(());
        }
        let started = derive::has(self.started, e.effect as usize);
        let fixed = started.then(|| self.fixed_set(e.effect)).flatten();
        let record_new = !started && e.flags & flag::MULTI != 0;
        if record_new && self.nfixed >= self.fixed.len() {
            return Err(DeriveError::Capacity(ID));
        }
        let w = self.words;
        let mut buf = [0u32; MAX_WORDS];
        let mem = buf.get_mut(..w).ok_or(DeriveError::Mismatch)?;
        self.members(e, &p, fixed, mem);
        if record_new {
            let k = self.nfixed + 1;
            let dst = self
                .sets
                .get_mut(k * w..(k + 1) * w)
                .ok_or(DeriveError::Mismatch)?;
            dst.copy_from_slice(mem);
            if let Some(slot) = self.fixed.get_mut(self.nfixed) {
                *slot = e.effect;
            }
            self.nfixed += 1;
        }
        let ctl = effect_controller(self.f, self.walk, e);
        let regs = (e.record != ce::NO_RECORD)
            .then(|| self.f.ce.get(e.record as usize).map(|r| r.regs))
            .flatten();
        for o in derive::members(mem) {
            if let Some(x) = self.walk.get_mut(o) {
                match (p.op, regs) {
                    (Op::Copy, Some(r)) => copy::apply(self.prog, x, copy_val::from_regs(r)),
                    (Op::Copy, None) => {}
                    (Op::AddSubtypes | Op::RemoveSubtypes | Op::SetSubtypes, _) => {
                        subtype::apply(self.prog, x, &p)?;
                    }
                    _ => apply(&p, x, ctl, regs),
                }
            }
        }
        derive::put(self.started, e.effect as usize, true);
        Ok(())
    }
}

fn apply(p: &Part, x: &mut ChEntry, ctl: u8, regs: Option<[i16; 3]>) {
    let (pp, tt) = match (p.from_regs, regs) {
        (true, Some(r)) => (r[0], r[1]),
        _ => (p.p, p.t),
    };
    let mut s = sig_of(x);
    let types = field(s, sig::TYPES, 16);
    let col = field(s, sig::COLOURS, 8);
    let kw = field(s, sig::KEYWORDS, 48);
    match p.op {
        Op::Control => {
            let seat = match (p.arg, p.from_regs, regs) {
                (_, true, Some(r)) => r[0] as u8,
                (Part::EFFECT_CONTROLLER, _, _) => ctl,
                (a, _, _) => a as u8,
            };
            x.set_controller(seat);
            set_field(&mut s, sig::CTL, 8, seat_bit(seat as usize) as u64);
        }
        Op::AddTypes => set_field(&mut s, sig::TYPES, 16, types | p.arg),
        Op::SetTypes => set_field(&mut s, sig::TYPES, 16, p.arg),
        Op::RemoveTypes => set_field(&mut s, sig::TYPES, 16, types & !p.arg),
        Op::AddColors => set_field(&mut s, sig::COLOURS, 8, colour_byte(col | p.arg)),
        Op::SetColors => set_field(&mut s, sig::COLOURS, 8, colour_byte(p.arg)),
        // Protection's quality rides in `arg` bits 48 to 55 (702.16a).
        Op::AddKeywords => {
            set_field(&mut s, sig::KEYWORDS, 48, kw | p.arg);
            if p.arg & self::kw::PROTECTION != 0 {
                x.protection |= (p.arg >> PROTECTION_ARG) as u8;
            }
        }
        Op::RemoveKeywords => {
            set_field(&mut s, sig::KEYWORDS, 48, kw & !p.arg);
            if p.arg & self::kw::PROTECTION != 0 {
                x.protection = 0;
            }
        }
        Op::RemoveAll => {
            x.protection = 0;
            set_field(&mut s, sig::KEYWORDS, 48, 0);
            x.flags |= ch_flag::LOST_ALL;
        }
        Op::SetPt => (x.power, x.toughness) = (pp, tt),
        Op::ModPt => {
            x.power = x.power.saturating_add(pp);
            x.toughness = x.toughness.saturating_add(tt);
        }
        Op::Switch => (x.power, x.toughness) = (x.toughness, x.power),
        // Sublayer 1a and the subtype parts read the program; never here.
        Op::Copy | Op::AddSubtypes | Op::RemoveSubtypes | Op::SetSubtypes => {}
    }
    x.signature = s.to_le_bytes();
}

/// Where an [`Op::AddKeywords`] part that grants protection holds its
/// quality: `arg` bits 48 to 55, a colours mask (CR 702.16a).
pub const PROTECTION_ARG: u32 = 48;

/// The colours entry `e` has protection from (CR 702.16a): its protection
/// byte while it has the keyword.
pub fn protection(e: &ChEntry) -> u8 {
    if has(e, kw::PROTECTION) {
        e.protection
    } else {
        0
    }
}

/// Writes `work` as slot `si`'s entry when it differs; bumps `gen` and the
/// epoch on a wrap (06 "Data", D11). Returns whether a chars field changed
/// (a status-only change, a tap, returns false).
fn commit(r: &mut Refresh<'_, '_, '_>, si: usize, work: &ChEntry) -> bool {
    // A full refresh rebuilds from zero: no prior bytes carry over (F13, D11).
    let old = if r.full {
        ChEntry::ZERO
    } else {
        entry_at(r.parts.chars, si)
    };
    let mut new = *work;
    new.r#gen = old.r#gen;
    new.changed = old.changed;
    if new == old && !r.full {
        return false;
    }
    let changed = diff(&old, &new);
    let moved = changed != 0;
    let (g, wrapped) = old.r#gen.overflowing_add(1);
    new.r#gen = if wrapped { 0 } else { g };
    new.changed = changed;
    if wrapped {
        r.parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    put_entry(r.parts.chars, si, &new);
    // A chars field moved: `sba_cand` re-tests the slot (09); a status-only
    // change (a tap) moves none.
    if moved && !r.full {
        r.parts.dr.set_chars_moved(si);
    }
    // The indexes read `LOST_ALL` and the copy value (which face's
    // abilities, `ability_face`): a slot whose either moved is owed to both
    // (06 "Incremental behaviour"). A refresh from zero owes every slot.
    if (old.flags ^ new.flags) & ch_flag::LOST_ALL != 0 || old.copy != new.copy {
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_owed(which, si);
        }
    }
    moved
}

/// Refreshes `chars` over R (06 "The walk over R"). Returns |R|.
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let n_entries = ce::count_raw(r.parts.ce_orders);
    let unbuilt = (0..n_entries).any(|i| !layer::built(ce::layer_at(r.parts.ce_entries, i)));
    if unbuilt {
        return Err(DeriveError::NotBuilt(ID));
    }
    // `CHANGED` is cleared only once the walk succeeds, so a failed walk
    // retries in full (F18).
    let changed = ce::changed(r.parts.ce_orders);
    let full = r.full || ce::wide(r.parts.ce_orders);
    let seeded = seed(r, full);
    let all = seeded.all;
    if r.full {
        // Rebuilt from zero: every entry may differ from what `sba_cand` read.
        r.parts.dr.set_all_chars_moved();
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_all_owed(which);
        }
    }
    let s = r.parts.dr.s;
    let words = s / 32;
    let mut count = 0;
    for &si in seeded.patch.iter().take(seeded.patches) {
        patch_status(r, usize::from(si));
        count += 1;
    }
    // R empty: a status-only change, or an entry added with nothing to reach.
    if seeded.nonempty {
        count += seed_walk(r, n_entries, words);
        r.work.started.fill(0);
        let list = seeded.list.get(..seeded.listed).unwrap_or(&[]);
        walk_layers(r, n_entries, words, list)?;
    }
    if changed {
        ce::take_changed(r.parts.ce_orders, r.parts.dr.s);
    }
    let mut moved = r.full;
    // R's members are below `derived`'s mark, and R is empty after a
    // status-only patch: the commit walks what R can hold (REVIEW F23).
    let filled = words.min(r.parts.dr.high().div_ceil(32)) * usize::from(seeded.nonempty);
    for k in 0..filled {
        let word = r.work.sets.get(k).copied().unwrap_or(0);
        for si in derive::members(&[word]).map(|b| 32 * k + b) {
            let w = r.work.walk.get(si).copied().unwrap_or(ChEntry::ZERO);
            moved |= commit(r, si, &w);
            if !all {
                r.parts.dr.take_slot(si, r.take_slot);
            }
        }
    }
    if all {
        // R was every slot: take over the dirty summary in one pass.
        r.parts.dr.take_slots(r.take_slot);
    }
    // Dependents stamp the output generation (derive::CHARS_OUT): bumped
    // only when some entry's chars field moved.
    if moved {
        r.parts.dr.bump_view(derive::CHARS_OUT);
    }
    Ok(count)
}

/// Fills the walk before layer 1: layer 0 ([`base`]) for every slot in R,
/// and the committed entry for each `ce` entry's source outside R. The walk
/// reads a slot outside R only as a source (`live`, `effect_controller`):
/// `scoped`, `apply` and `commit` touch members of R alone. So a one-slot R
/// costs one slot plus the sources, not S (06 "Incremental behaviour").
/// Returns |R|.
fn seed_walk(r: &mut Refresh<'_, '_, '_>, n_entries: usize, words: usize) -> u32 {
    let mut count = 0;
    let set = r.work.sets.get(..words).unwrap_or(&[]);
    for si in derive::members(set) {
        count += 1;
        if let Some(x) = r.work.walk.get_mut(si) {
            *x = base(r.facts, r.prog, si);
        }
    }
    for i in 0..n_entries {
        let src = ce::src_at(r.parts.ce_entries, i) as u16 as usize;
        if src < r.parts.dr.s
            && !derive::has(r.work.sets.get(..words).unwrap_or(&[]), src)
            && let Some(x) = r.work.walk.get_mut(src)
        {
            *x = entry_at(r.parts.chars, src);
        }
    }
    count
}

fn walk_layers(
    r: &mut Refresh<'_, '_, '_>,
    n_entries: usize,
    words: usize,
    rlist: &[u16],
) -> Result<(), DeriveError> {
    let mut w = Walk {
        f: r.facts,
        prog: r.prog,
        walk: &mut *r.work.walk,
        started: &mut *r.work.started,
        sets: &mut *r.work.sets,
        words,
        rlist,
        fixed: [0; 63],
        nfixed: 0,
    };
    // Entries are in walk order, layer first (`ce` sorts them), so each
    // layer's entries are one run and one sweep decodes each entry once.
    // Sublayer 1a (CR 613.2a): copy entries sort first, in timestamp order
    // (613.7); that pass stops at the first entry of a later layer.
    let mut next = 0;
    while next < n_entries && ce::layer_at(r.parts.ce_entries, next) == layer::L1A {
        let at = CeEntry::SIZE * next;
        let e = ce::entry_from_bytes(r.parts.ce_entries.get(at..).unwrap_or(&[]));
        next += 1;
        w.apply_entry(&e)?;
    }
    for l in layer::WALK {
        // Keyword counters are layer-6 effects at their own timestamps (CR
        // 613.1f, 613.7c): those older than an entry apply before it.
        let mut kw_from = 0u32;
        while next < n_entries && ce::layer_at(r.parts.ce_entries, next) <= l {
            let at = CeEntry::SIZE * next;
            let e = ce::entry_from_bytes(r.parts.ce_entries.get(at..).unwrap_or(&[]));
            next += 1;
            // CDAs apply first whatever their timestamps (CR 613.3), so
            // only a non-CDA entry moves the counters' window (F14).
            if l == layer::L6 && e.flags & ce::flag::CDA == 0 {
                w.keyword_counters(kw_from, e.ts);
                kw_from = kw_from.max(e.ts);
            }
            w.apply_entry(&e)?;
        }
        if l == layer::L6 {
            w.keyword_counters(kw_from, u32::MAX);
        }
        if l == layer::L7C {
            w.counter_pt();
        }
    }
    Ok(())
}

impl Walk<'_, '_> {
    /// Layer 7c's counters (CR 613.4c, 122.1a; F16): each +1/+1 counter
    /// adds 1 to power and toughness and each -1/-1 counter subtracts 1,
    /// for every member of R, before 7d switches.
    fn counter_pt(&mut self) {
        use crate::sba_cand::{counter, counters_of};
        let set = self.sets.get(..self.words).unwrap_or(&[]);
        for si in derive::members(set) {
            let (Some(s), Some(x)) = (self.f.slots.get(si), self.walk.get_mut(si)) else {
                continue;
            };
            // No inline cell and no spill chain: no counter at all, so no
            // lookup (`counters_of` would find 0 for both kinds).
            if s.counters_0 | s.counters_1 | s.counters_2 == 0 && s.spill == gx_state::zone::END {
                continue;
            }
            let d = i64::from(counters_of(self.f, s, counter::PLUS_ONE))
                - i64::from(counters_of(self.f, s, counter::MINUS_ONE));
            if d == 0 {
                continue;
            }
            let add =
                |v: i16| (i64::from(v) + d).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
            x.power = add(x.power);
            x.toughness = add(x.toughness);
        }
    }
}
