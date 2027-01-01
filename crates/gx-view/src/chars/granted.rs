//! `gx-view::chars` granted abilities (layer 6): the walk's grant records and
//! the `chars` spill pool's canonical rewrite.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Granted
//! abilities"); layouts `06-ch-spill.toml` and `06-ch-entry.toml`.
//!
//! CR 113.10: an effect can grant an ability. CR 613.1f puts grants and
//! removals in layer 6, in timestamp order (613.7): a
//! [`GrantTrigger`](crate::ce::part::Op::GrantTrigger) part applied to a
//! member records its routine, and a
//! [`RemoveAll`](crate::ce::part::Op::RemoveAll) part applied to it drops
//! every grant recorded for it so far (113.10b), while a grant applied after
//! that adds again (113.10c). The walk over R applies the parts in that order,
//! so the record order is the timestamp order.
//!
//! The list is a cache derivable from `ce` and `chars`, so its home is the
//! derived view's own region ([D-ARCH1](../../../docs/hld/00-decisions.md)
//! rule 7): the `chars` spill pool. `ChEntry.spill` names a chain of 16-byte
//! `ChSpill` entries and `ChEntry.granted` counts its routines. Entry 0 is
//! the pool header — a u16 high-water mark one past the last used entry, 0
//! for an empty pool — so no chain starts at id 0 and a link of 0 ends one.
//! A game with no grant therefore holds a zero header, no chain and every
//! `chars_spill` byte zero.
//!
//! Canonical packing (chains in ascending slot order from entry 1, six
//! routines an entry, routines in walk order) makes an incremental walk
//! byte-equal to a full rebuild. `ChEntry.granted` counts at most 255: a slot
//! granted more than that lists its first 255.
//!
//! Nothing here allocates and nothing here reads the program: the routine ids
//! come from the parts `ce` built, and [`crate::trig_index`] serves them.

use super::{ID, cf, entry_at, grants_at, put_entry};
use crate::derive::{self, DeriveError, Refresh};
use gx_state::facts::chars_spill_kind;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d11_copy_faces::Patch;

mod components;
pub mod keywords_of;
mod of_set;
pub(super) use components::components;
mod pool;
use pool::write_pool;

/// Bytes of one `ChSpill` entry (`06-ch-spill.toml`).
const ENTRY: usize = 16;
/// Routines one entry holds (`items`, u16 x 6).
const ITEMS: usize = 6;
/// A grant word's slot bits, 16 to 26 (S is at most 1280).
const SLOT_MASK: u32 = 0x07FF_0000;
/// Shift of a grant word's kind byte.
const KIND_SHIFT: u32 = 27;

/// The pool header's high-water mark from a `chars_spill` region: one past the
/// last used entry, 0 when the pool is empty.
#[inline]
pub fn high_water(spill: &[u8]) -> u16 {
    spill
        .first_chunk::<2>()
        .map_or(0, |b| u16::from_le_bytes(*b))
}

/// A grant word of `kind` for `slot`: a routine, or a protection filter id.
#[inline]
const fn word(slot: usize, kind: u8, item: u16) -> u32 {
    ((kind as u32) << KIND_SHIFT) | ((slot as u32) << 16 & SLOT_MASK) | item as u32
}

/// The kind of grant word `x`.
#[inline]
const fn kind_of(x: u32) -> u8 {
    (x >> KIND_SHIFT) as u8 & 0x1f
}

/// The u16 at `at` of a 16-byte `ChSpill` entry; 0 past its end.
fn word_at(e: &[u8], at: usize) -> u16 {
    e.get(at..at + 2)
        .and_then(|x| <[u8; 2]>::try_from(x).ok())
        .map_or(0, u16::from_le_bytes)
}

/// Whether an effect gave the object of `e` flashback (CR 702.34a, 113.10): one of the statics it was
/// given, whose routines stand in `spill`, is that way to cast it.
#[cold]
#[inline(never)]
pub fn flashback(prog: &dyn crate::ce::part::Program, spill: &[u8], e: &ChEntry) -> bool {
    let (lo, hi) = (e.spill, e.granted);
    routines(spill, lo, hi).any(|r| {
        let way = prog.granted_static(r).and_then(|g| g.casting);
        way.is_some_and(gx_prog::casting::Casting::flashback_keyword)
    })
}

/// The keywords that no signature bit holds of the record `(kind, word)` of what an object was given, as
/// `Program::words` (CR 113.10, 613.1f).
pub(super) fn words(prog: &dyn crate::ce::part::Program, (kind, word): (u8, u16)) -> u16 {
    if kind != chars_spill_kind::GRANTED_TRIGGER {
        return 0;
    }
    prog.granted_static(word).map_or(0, |g| g.words)
}

/// The byte at `at` of a 16-byte `ChSpill` entry; 0 past its end.
fn byte_at(e: &[u8], at: usize) -> u8 {
    e.get(at).copied().unwrap_or(0)
}

/// Writes `v` at `at` of a 16-byte `ChSpill` entry; nothing past its end.
fn put_word(e: &mut [u8], at: usize, v: u16) {
    if let Some(d) = e.get_mut(at..at + 2) {
        d.copy_from_slice(&v.to_le_bytes());
    }
}

/// Writes `v` at byte `at` of a 16-byte `ChSpill` entry.
fn put_byte(e: &mut [u8], at: usize, v: u8) {
    if let Some(d) = e.get_mut(at) {
        *d = v;
    }
}

/// How many grants a walk table holds (word 0 is the count).
#[inline]
pub(super) fn len(table: &[u32]) -> usize {
    table.first().copied().unwrap_or(0) as usize
}

/// The words of the key array [`sort`] orders: half of the largest layout's
/// slots. A walk with more records is ordered in place by `insertion_sort`.
const KEYS: usize = gx_state::scratch::n8::S / 2;
const _: () = assert!(gx_state::scratch::n4::S <= gx_state::scratch::n8::S);

/// The slot bits of a grant word, moved down.
#[inline]
const fn slot_of(x: u32) -> u32 {
    (x & SLOT_MASK) >> 16
}

/// Puts the walk's records in ascending slot order, each slot's own records
/// kept in the order they were recorded. The walk records part by part, so the
/// table is not sorted by slot; a sorted table is left alone. No allocation:
/// the keys (slot, place, record) sit in one fixed array.
fn sort(table: &mut [u32]) -> Result<(), DeriveError> {
    let n = len(table);
    let Some(recs) = table.get_mut(1..1 + n) else {
        return Ok(());
    };
    if recs.is_sorted_by_key(|&x| x & SLOT_MASK) {
        return Ok(());
    }
    let mut keyed = [0u64; KEYS];
    let Some(keys) = keyed.get_mut(..n) else {
        // More records than the key array holds (only a walk of a crowded
        // board): a stable in-place insertion, no extra memory.
        insertion_sort(recs);
        return Ok(());
    };
    for (i, (k, &x)) in keys.iter_mut().zip(recs.iter()).enumerate() {
        *k = u64::from(slot_of(x)) << 48 | (i as u64) << 32 | u64::from(x);
    }
    keys.sort_unstable();
    for (d, k) in recs.iter_mut().zip(keys.iter()) {
        *d = *k as u32;
    }
    #[cfg(debug_assertions)]
    RECORDS_READ.fetch_add(n, core::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// Orders `recs` by slot, each slot's own records kept in their order.
fn insertion_sort(recs: &mut [u32]) {
    for i in 1..recs.len() {
        let Some(&x) = recs.get(i) else { break };
        let key = x & SLOT_MASK;
        let mut j = i;
        while j > 0 && recs.get(j - 1).is_some_and(|&y| y & SLOT_MASK > key) {
            recs.copy_within(j - 1..j, j);
            j -= 1;
        }
        if let Some(d) = recs.get_mut(j) {
            *d = x;
        }
    }
}

/// The records of `slot` in a table sorted by slot, from record `at` on; moves
/// `at` past them. Called for slots in ascending order, it reads each record
/// once. A record of an earlier slot left in front is not skipped: the run is
/// empty, and `at` stays short of the table's length.
fn take_run<'t>(table: &'t [u32], at: &mut usize, slot: usize) -> &'t [u32] {
    let want = (slot as u32) << 16 & SLOT_MASK;
    let rest = table.get(1 + *at..1 + len(table)).unwrap_or(&[]);
    let n = rest.iter().take_while(|&&x| x & SLOT_MASK == want).count();
    *at += n;
    #[cfg(debug_assertions)]
    RECORDS_READ.fetch_add(n, core::sync::atomic::Ordering::Relaxed);
    rest.get(..n).unwrap_or(&[])
}

/// Appends one grant of `routine` on `slot`, in walk order. A full table is a
/// counted capacity stall (06 "Cost and allocation").
fn push(
    table: &mut [u32],
    len: &mut usize,
    slot: usize,
    (kind, item): (u8, u16),
) -> Result<(), DeriveError> {
    let Some(dst) = table.get_mut(*len + 1) else {
        return Err(DeriveError::Capacity(ID));
    };
    *dst = word(slot, kind, item);
    *len += 1;
    if let Some(n) = table.first_mut() {
        *n = *len as u32;
    }
    Ok(())
}

/// Records a layer-6 grant of `routine` on `slot`, in walk order. A full table
/// is a counted capacity stall (06 "Cost and allocation").
pub(super) fn grant(table: &mut [u32], slot: usize, routine: u16) -> Result<(), DeriveError> {
    let mut n = len(table);
    push(
        table,
        &mut n,
        slot,
        (chars_spill_kind::GRANTED_TRIGGER, routine),
    )
}

/// Routine ids already granted to `slot` so far in this layer-6 walk.
pub(super) fn routines_of(table: &[u32], slot: usize) -> impl Iterator<Item = u16> + '_ {
    let n = len(table);
    table
        .get(1..1 + n)
        .unwrap_or(&[])
        .iter()
        .copied()
        .filter(move |&x| {
            slot_of(x) == slot as u32 && kind_of(x) == chars_spill_kind::GRANTED_TRIGGER
        })
        .map(|x| x as u16)
}

/// Records a granted trigger that carries a word of its grant ([`Of`]) on `slot`, in walk order.
fn grant_with(
    table: &mut [u32],
    slot: usize,
    (kind, routine, word): (u8, u16, u16),
) -> Result<(), DeriveError> {
    let mut n = len(table);
    push(table, &mut n, slot, (kind, routine))?;
    push(table, &mut n, slot, (kind, word))
}

/// What a granted ability's record keeps of its grant.
#[derive(Clone, Copy)]
pub(super) enum Of {
    /// Nothing.
    None,
    /// The granting effect's low 13 timestamp bits, for a once-each-turn trigger (CR 113.2c,
    /// 602.5c, 613.7).
    Time(u16),
    /// The slot of the object that gave it, for a trigger whose text names that object (CR 113.10,
    /// 201.5a).
    Giver(u16),
}

/// Layer-6 grant or removal payload for [`record`]: `Some(Some((routine, of)))`
/// for a grant ([`Of`]) made by the object `src` at the timestamp `ts`, `Some(None)`
/// for `RemoveAll`, `None` otherwise (ordinary path: one match per entry).
#[inline]
pub(super) fn grant_for(
    prog: &dyn crate::derive::Program,
    op: crate::ce::part::Op,
    arg: u16,
    (src, ts): (u32, u32),
) -> Option<Option<(u16, Of)>> {
    use crate::ce::part::Op;
    match op {
        Op::GrantTrigger => {
            let of = match prog.trigger_by_routine(arg) {
                Some(t) if crate::trig_index::is_once_each_turn(&t) => {
                    Of::Time((ts & u32::from(crate::trig_index::GRANT_TS_MASK)) as u16)
                }
                Some(t) if gx_prog::spell::names_giver(t.effect.ops) => {
                    Of::Giver(gx_state::store::ObjRef::from_u32(src).slot)
                }
                _ => Of::None,
            };
            Some(Some((arg, of)))
        }
        Op::GrantActivated | Op::GrantStatic => Some(Some((arg, Of::None))),
        Op::RemoveAll => Some(None),
        _ => None,
    }
}

#[test]
fn a_colour_and_a_seat_share_six_bits() {
    let mut seen = 0u64;
    for col in (0..=gx_prog::chosen::COLOURS).map(|c| c.checked_sub(1)) {
        for seat in (0..=gx_prog::chosen::SEATS).map(|s| s.checked_sub(1)) {
            let code = choice_code(col, seat);
            assert!(code < 64 && seen >> code & 1 == 0);
            seen |= 1 << code;
            assert_eq!(choice_of(code), (col, seat));
        }
    }
}

/// The Auras a granted protection does not remove (CR 702.16n).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// None.
    None,
    /// The one in this slot, which grants it.
    In(u16),
    /// Every Aura.
    Auras,
}

/// In the first word of a protection grant: it keeps every Aura.
const KEEPS_AURAS: u16 = 1 << 15;
/// In the first word of a protection grant: its last word is the slot of the Aura that grants it.
const KEEPS_SLOT: u16 = 1 << 14;

impl Kept {
    /// What the grant `id` of the object `src` keeps.
    #[inline]
    pub(super) fn of(prog: &dyn crate::derive::Program, id: Option<u8>, src: u32) -> Self {
        use gx_prog::filter::keeps;
        match id.map_or(keeps::NONE, |id| prog.granted_protection_keeps(id)) {
            keeps::GRANTER => Self::In(gx_state::store::ObjRef::from_u32(src).slot),
            keeps::AURAS => Self::Auras,
            _ => Self::None,
        }
    }

    const fn bits(self) -> u16 {
        match self {
            Self::None => 0,
            Self::In(_) => KEEPS_SLOT,
            Self::Auras => KEEPS_AURAS,
        }
    }

    /// The code of first word `w`; `rest` is the words after the grant's own.
    fn read(w: u16, rest: &mut impl Iterator<Item = u16>) -> Self {
        if w & KEEPS_SLOT != 0 {
            rest.next().map_or(Self::None, Self::In)
        } else if w & KEEPS_AURAS != 0 {
            Self::Auras
        } else {
            Self::None
        }
    }
}

/// Records a layer-6 grant of protection from the filter `id` on `slot`
/// (CR 702.16a, 613.1f), in walk order: its id with what it keeps, and the slot that names.
pub(super) fn grant_protection(
    table: &mut [u32],
    slot: usize,
    id: u8,
    kept: Kept,
) -> Result<(), DeriveError> {
    let mut n = len(table);
    let k = chars_spill_kind::GRANTED_PROTECTION;
    push(table, &mut n, slot, (k, u16::from(id) | kept.bits()))?;
    match kept {
        Kept::In(s) => push(table, &mut n, slot, (k, s)),
        _ => Ok(()),
    }
}

/// The colour chosen for a granted protection (none, or W U B R G) and the player it names (none, or a
/// seat) in 6 bits: 54 values (CR 105.1, 702.16k). [`choice_of`] reads it.
fn choice_code(col: Option<u8>, seat: Option<u8>) -> u16 {
    let col = col.map_or(0, |c| c + 1);
    let seat = seat.map_or(0, |s| s + 1);
    u16::from(col + (gx_prog::chosen::COLOURS + 1) * seat)
}

/// The colour and the seat of a [`choice_code`].
fn choice_of(code: u16) -> (Option<u8>, Option<u8>) {
    let n = u16::from(gx_prog::chosen::COLOURS) + 1;
    let one = |v: u16| (v as u8).checked_sub(1);
    (one(code % n), one(code / n))
}

/// The player a granted quality names (CR 702.16k): for "each of your opponents", the
/// player `ctl` whose static or effect grants it; else the one its granter chose.
pub(super) fn seat_named(
    prog: &dyn crate::derive::Program,
    id: Option<u8>,
    chosen: Option<super::chosen::Marks>,
    ctl: u8,
) -> Option<u8> {
    let f = id.and_then(|id| prog.granted_protection_filter(id))?;
    if f.is_of_opponents() {
        return Some(ctl);
    }
    chosen?.seat()
}

/// The bit of a chosen protection's second word that says it holds a card type, or odd or even, and no
/// creature type: the card types from 0, then even and odd. A protection reads one of these choices at most
/// (CR 607.2d).
const QUALITY: u16 = 1 << 15;

/// The second word of a chosen protection: the creature type `m` holds, 0 for none, or its [`QUALITY`].
fn quality_word(m: super::chosen::Marks) -> u16 {
    use gx_prog::chosen::{CARD_TYPES, kind};
    if m.ty() != 0 {
        return m.ty();
    }
    // Engine point (CR 607.2d): wrong, the protection forgets which mana values it was granted for.
    let kept = !gx_state::mutant::on("granted-parity-unkept");
    let parity = || m.get(kind::PARITY).filter(|_| kept).map(|p| p + CARD_TYPES);
    let quality = m.get(kind::CARD_TYPE).or_else(parity);
    quality.map_or(0, |q| QUALITY | q)
}

/// `m` with what [`quality_word`] wrote.
fn with_quality(m: super::chosen::Marks, w: u16) -> super::chosen::Marks {
    use gx_prog::chosen::{CARD_TYPES, kind};
    match w.checked_sub(QUALITY) {
        None => m.with(kind::TYPE, w),
        Some(q @ 0..CARD_TYPES) => m.with(kind::CARD_TYPE, q),
        Some(q) => m.with(kind::PARITY, q - CARD_TYPES),
    }
}

/// Records protection filter `id` bound to granter choice `m` on `slot` (CR 607.2d, 702.16a), which
/// names the player `seat` ([`seat_named`]).
pub(super) fn grant_protection_chosen(
    table: &mut [u32],
    slot: usize,
    id: u8,
    (m, seat): (super::chosen::Marks, Option<u8>),
    kept: Kept,
) -> Result<(), DeriveError> {
    let mut n = len(table);
    let w0 = u16::from(id) | choice_code(m.col(), seat) << 8 | kept.bits();
    let k = chars_spill_kind::GRANTED_PROTECTION_CHOSEN;
    push(table, &mut n, slot, (k, w0))?;
    push(table, &mut n, slot, (k, quality_word(m)))?;
    match kept {
        Kept::In(s) => push(table, &mut n, slot, (k, s)),
        _ => Ok(()),
    }
}

/// Drops the protection grants recorded for `slot` so far in this walk: the
/// object lost protection (CR 702.16a, 613.1f), its other grants stay.
pub(super) fn revoke_protection(table: &mut [u32], slot: usize) {
    drop_where(table, slot, |x| {
        matches!(
            kind_of(x),
            chars_spill_kind::GRANTED_PROTECTION | chars_spill_kind::GRANTED_PROTECTION_CHOSEN
        )
    });
}

/// A layer-6 keyword part naming protection: its op and argument, its granter's choice when it reads
/// one with the player it names, and what it keeps.
pub(super) type Prot = (
    crate::ce::part::Op,
    u64,
    Option<(super::chosen::Marks, Option<u8>)>,
    Kept,
);

/// A layer-6 keyword part naming protection, applied to `slot`: an
/// `AddKeywords` part that grants a filtered quality records its id (and its
/// granter's choice when `marks` is `Some`), and a `RemoveKeywords` part drops
/// the ids recorded so far (CR 702.16a, 613.1f).
pub(super) fn protection_part(
    table: &mut [u32],
    slot: usize,
    (op, arg, marks, kept): Prot,
) -> Result<(), DeriveError> {
    use crate::ce::part::Op;
    match op {
        Op::AddKeywords => match (super::keyword::granted_filter_id(arg), marks) {
            (Some(id), Some(m)) => grant_protection_chosen(table, slot, id, m, kept),
            (Some(id), None) => grant_protection(table, slot, id, kept),
            (None, _) => Ok(()),
        },
        _ => {
            revoke_protection(table, slot);
            Ok(())
        }
    }
}

/// A layer-6 keyword part naming landwalk or hexproof, whose quality is a byte of the part: its op
/// and argument.
pub(super) type Quality = (crate::ce::part::Op, u64);

/// `op` and `arg` as a [`Quality`], if they are one.
pub(super) fn quality(op: crate::ce::part::Op, arg: u64) -> Option<Quality> {
    use super::kw;
    use crate::ce::part::Op;
    let named = arg & (kw::LANDWALK | kw::HEXPROOF_FROM | kw::HEXPROOF) != 0;
    (named && matches!(op, Op::AddKeywords | Op::RemoveKeywords)).then_some((op, arg))
}

/// Set in a [`chars_spill_kind::GRANTED_HEXPROOF`] word when the object had no "hexproof from" as
/// the grant came: what its face prints was lost before, or is nothing (CR 613.1f).
const HEXPROOF_ANEW: u16 = 1 << 8;
/// Where such a word holds a card type, as its bit number plus one, 0 for none (CR 702.11d).
const HEXPROOF_TYPE: u32 = 9;

/// A [`Quality`] part applied to `slot`: an `AddKeywords` part records its landwalk or its hexproof
/// byte in walk order, a `RemoveKeywords` part drops the bytes recorded so far of the keyword it
/// names (CR 702.14a, 702.11e, 613.1f). `had`: whether the object had a "hexproof from" before.
fn quality_part(
    table: &mut [u32],
    slot: usize,
    (op, arg): Quality,
    had: bool,
) -> Result<(), DeriveError> {
    use super::kw;
    use crate::ce::part::Op;
    if op == Op::AddKeywords {
        let mut n = len(table);
        if let Some(byte) = super::keyword::granted_landwalk_byte(arg) {
            let k = chars_spill_kind::GRANTED_LANDWALK;
            push(table, &mut n, slot, (k, u16::from(byte)))?;
        }
        if let Some((byte, ty)) = super::keyword::granted_hexproof(arg) {
            // Engine point (wrong): a grant gives the lost printed quality back.
            let had = had || gx_state::mutant::on("granted-hexproof-restores-the-printed");
            let anew = if had { 0 } else { HEXPROOF_ANEW };
            let k = chars_spill_kind::GRANTED_HEXPROOF;
            let word = u16::from(byte) | u16::from(ty) << HEXPROOF_TYPE | anew;
            push(table, &mut n, slot, (k, word))?;
        }
        return Ok(());
    }
    if arg & kw::LANDWALK != 0 {
        drop_where(table, slot, |x| {
            kind_of(x) == chars_spill_kind::GRANTED_LANDWALK
        });
    }
    // CR 702.11e: losing hexproof loses every "hexproof from [quality]" too.
    if arg & (kw::HEXPROOF | kw::HEXPROOF_FROM) != 0 {
        drop_where(table, slot, |x| {
            kind_of(x) == chars_spill_kind::GRANTED_HEXPROOF
        });
    }
    Ok(())
}

/// Records what a member's part grants or removes, in the member's walk order:
/// a routine (`grants`, CR 113.10), a protection quality (`prot`, CR 702.16a),
/// and a landwalk or a hexproof byte (`named`, CR 702.14a, 702.11d) with whether it had a "hexproof
/// from" before the part.
pub(super) fn record(
    table: &mut [u32],
    o: usize,
    grants: Option<Option<(u16, Of)>>,
    prot: Option<Prot>,
    named: Option<(Quality, bool)>,
) -> Result<(), DeriveError> {
    match grants {
        Some(Some((routine, Of::None))) => grant(table, o, routine)?,
        Some(Some((routine, Of::Time(ts13)))) => {
            grant_with(
                table,
                o,
                (chars_spill_kind::GRANTED_ONCE_TRIGGER, routine, ts13),
            )?;
        }
        Some(Some((routine, Of::Giver(slot)))) => {
            grant_with(
                table,
                o,
                (chars_spill_kind::GRANTED_NAMED_TRIGGER, routine, slot),
            )?;
        }
        Some(None) => revoke(table, o),
        None => {}
    }
    if let Some(p) = prot {
        protection_part(table, o, p)?;
    }
    if let Some((part, had)) = named {
        quality_part(table, o, part, had)?;
    }
    Ok(())
}

/// Drops every grant recorded for `slot` so far in this walk (CR 113.10b).
/// The later grants, if any, keep their walk order (CR 113.10c).
pub(super) fn revoke(table: &mut [u32], slot: usize) {
    drop_where(table, slot, |_| true);
}

/// Whether the walk's grant table currently holds `(slot, routine)` in kind 1
/// (CR 113.10b, 113.10c): checked before applying a walk-made granted static.
pub(super) fn has_routine(table: &[u32], slot: usize, routine: u16) -> bool {
    let want = word(slot, chars_spill_kind::GRANTED_TRIGGER, routine);
    let n = len(table);
    table.get(1..1 + n).is_some_and(|recs| recs.contains(&want))
}

/// Records the base power and toughness of each member of `set` whose size in the walk, now that
/// layer 7b is through, is not what its copied face prints (CR 208.4b): the reader ([`base_size`])
/// takes the face's for the others.
#[cold]
#[inline(never)]
pub(super) fn note_sizes(
    table: &mut [u32],
    prog: &dyn crate::ce::part::Program,
    walk: &[ChEntry],
    set: &[u32],
) -> Result<(), DeriveError> {
    let mut n = len(table);
    for si in derive::members(set) {
        let Some(x) = walk.get(si) else { break };
        let face = super::copy::face_of(prog, x.copy);
        if (x.power, x.toughness) != (face.power, face.toughness) {
            for v in [x.power, x.toughness] {
                push(table, &mut n, si, (chars_spill_kind::BASE_SIZE, v as u16))?;
            }
        }
    }
    Ok(())
}

/// The base power and toughness kept by [`note_sizes`] among the records `recs`, each a kind and
/// a word.
pub(super) fn base_size(recs: impl Iterator<Item = (u8, u16)>) -> Option<(i16, i16)> {
    let mut kept = recs.filter(|r| r.0 == chars_spill_kind::BASE_SIZE);
    Some((kept.next()?.1 as i16, kept.next()?.1 as i16))
}

/// What the walk recorded for `slot` so far, in walk order: each record's kind and word.
pub(super) fn recorded(table: &[u32], slot: usize) -> impl Iterator<Item = (u8, u16)> + '_ {
    let keep = (slot as u32) << 16 & SLOT_MASK;
    let recs = table.get(1..1 + len(table)).unwrap_or(&[]);
    (recs.iter().filter(move |&&x| x & SLOT_MASK == keep)).map(|&x| (kind_of(x), x as u16))
}

/// Drops the records of `slot` that `gone` names, keeping the others in order.
fn drop_where(table: &mut [u32], slot: usize, gone: fn(u32) -> bool) {
    let n = len(table);
    let keep = (slot as u32) << 16 & SLOT_MASK;
    let mut w = 0;
    for r in 0..n {
        let Some(&x) = table.get(1 + r) else { break };
        if x & SLOT_MASK == keep && gone(x) {
            continue;
        }
        if let Some(d) = table.get_mut(1 + w) {
            *d = x;
        }
        w += 1;
    }
    for r in w..n {
        if let Some(d) = table.get_mut(1 + r) {
            *d = 0;
        }
    }
    if let Some(x) = table.first_mut() {
        *x = w as u32;
    }
}

/// Layer 6's grants: rewrites the pool when this walk recorded one, or when the
/// pool still holds a list the walk may have emptied (CR 113.10, 613.1f). A
/// game with no grant writes nothing. `pool` is whether the pool held a chain
/// before the walk; with no member walked and no chain, nothing can have
/// moved.
#[inline(never)]
pub(super) fn after_commit(r: &mut Refresh<'_, '_, '_>, pool: bool) -> Result<bool, DeriveError> {
    if len(r.work.grants) == 0 && !pool {
        return Ok(false);
    }
    commit(r)
}

/// Keeps the pool when no list of R changed ([`lists_kept`]). Otherwise
/// rewrites it canonically and writes each slot's head and count into
/// `chars` (CR 113.10, 613.1f). Called after `refresh` committed R: the list
/// of a slot in R is this walk's, and the list of every other slot stays in the
/// pool and moves with it. Returns whether any slot's list content changed.
///
/// The records are put in slot order once ([`sort`]), and each pass below
/// walks slots and records together ([`take_run`]): the work is the slots plus
/// the records, not their product.
pub(super) fn commit(r: &mut Refresh<'_, '_, '_>) -> Result<bool, DeriveError> {
    let hi = r.parts.dr.high();
    let cap = r.parts.chars_spill.len() / ENTRY;
    let old_hw = usize::from(high_water(r.parts.chars_spill));
    // Every list as it was: the pool is canonical, so a rewrite would write
    // the bytes it holds (D11), and R's entries kept their links.
    if !r.full && lists_kept(r, hi, old_hw)? {
        return Ok(false);
    }
    // The table holds the walk's records only: a slot outside R keeps its
    // chain in the pool and moves with it (`write_pool`), so a game's grants
    // are bounded by the pool and a walk's by the table (#4865).
    sort(r.work.grants)?;
    let (changed, used) = account(r, hi, old_hw);
    // The header takes entry 0, so the pool holds one chain entry fewer than
    // its words: check before a byte moves (06 "Cost and allocation").
    if used + 1 > cap {
        return Err(DeriveError::Capacity(ID));
    }
    #[cfg(debug_assertions)]
    POOL_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    write_pool(r, hi, (old_hw, used));
    Ok(changed)
}

#[cfg(debug_assertions)]
static POOL_WRITES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

#[cfg(debug_assertions)]
static RECORDS_READ: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Rewrites of the grant pool since process start; compiled only under
/// `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn pool_writes() -> usize {
    POOL_WRITES.load(core::sync::atomic::Ordering::Relaxed)
}

/// Grant records the compare and the rewrite read (or moved, in a sort) since
/// process start; compiled only under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn records_read() -> usize {
    RECORDS_READ.load(core::sync::atomic::Ordering::Relaxed)
}

/// Whether the walk gave every slot of R the list the pool holds for it. The
/// records of R's slots are compared in one pass with the slots; a record left
/// over belongs to no slot of R, so a list changed.
fn lists_kept(r: &mut Refresh<'_, '_, '_>, hi: usize, hw: usize) -> Result<bool, DeriveError> {
    let words = r.work.sets.get(..hi.div_ceil(32)).unwrap_or(&[]);
    // A walk that recorded nothing leaves a slot's list only if it had none.
    if len(r.work.grants) == 0 {
        return Ok(derive::members(words).all(|si| grants_at(r.parts.chars, si).1 == 0));
    }
    sort(r.work.grants)?;
    let mut at = 0;
    for si in derive::members(words) {
        let (head, count) = grants_at(r.parts.chars, si);
        let run = take_run(r.work.grants, &mut at, si);
        if usize::from(count) != run.len()
            || !unchanged(r.parts.chars_spill, run, (hw, head, count))
        {
            return Ok(false);
        }
    }
    Ok(at == len(r.work.grants))
}

/// A slot whose list content moved: bumps its `gen`, marks the abilities bit
/// and owes every index a re-test, as `chars::commit` does for `LOST_ALL`. A
/// head id that moves only because another slot's chain grew is not a change,
/// and is written without any of this: no reader keeps a head id. Returns
/// whether any list moved, and the chain entries the pool will need. The
/// records are sorted.
fn account(r: &mut Refresh<'_, '_, '_>, hi: usize, old_hw: usize) -> (bool, usize) {
    let (mut changed, mut used, mut at) = (false, 0usize, 0);
    for si in 0..hi {
        let (head, count) = grants_at(r.parts.chars, si);
        if !derive::has(r.work.sets, si) {
            used += chain_entries(r.parts.chars_spill, (head, count));
            continue;
        }
        let run = take_run(r.work.grants, &mut at, si);
        used += Runs(run).count();
        let same = usize::from(count) == run.len().min(u8::MAX as usize)
            && unchanged(r.parts.chars_spill, run, (old_hw, head, count));
        if !same {
            changed = true;
            bump(r, si);
        }
    }
    (changed, used)
}

/// The entries of the committed chain from `head` that hold its `count`
/// grants: 0 for no grant, whatever `head` still names.
fn chain_entries(spill: &[u8], (head, count): (u16, u8)) -> usize {
    let (mut cur, mut n, mut left) = (usize::from(head), 0, usize::from(count));
    while cur != 0 && left != 0 && n < spill.len() / ENTRY {
        let Some(e) = spill.get(ENTRY * cur..ENTRY * cur + ENTRY) else {
            break;
        };
        n += 1;
        left = left.saturating_sub(usize::from(byte_at(e, 3)).max(1));
        cur = usize::from(word_at(e, 0));
    }
    n
}

/// Writes one slot's records from entry `at` on, one entry for each run of at
/// most six of one kind, and returns the id of the next free entry.
fn write_chain(spill: &mut [u8], run: &[u32], mut at: usize) -> usize {
    let mut runs = Runs(run).peekable();
    while let Some((kind, items, take)) = runs.next() {
        let next = if runs.peek().is_some() {
            (at + 1) as u16
        } else {
            0
        };
        if let Some(e) = spill.get_mut(ENTRY * at..ENTRY * at + ENTRY) {
            e.fill(0);
            put_word(e, 0, next);
            put_byte(e, 2, kind);
            put_byte(e, 3, take as u8);
            for (j, it) in items.iter().take(take).enumerate() {
                put_word(e, 4 + 2 * j, *it);
            }
        }
        at += 1;
    }
    at
}

/// The entries of a slot's records: runs of at most [`ITEMS`] grants of one
/// kind, in walk order.
struct Runs<'a>(&'a [u32]);

impl Iterator for Runs<'_> {
    type Item = (u8, [u16; ITEMS], usize);

    fn next(&mut self) -> Option<Self::Item> {
        let &first = self.0.first()?;
        let kind = kind_of(first);
        let (n, rest) = {
            let n = self
                .0
                .iter()
                .take(ITEMS)
                .take_while(|&&x| kind_of(x) == kind)
                .count();
            self.0.split_at(n)
        };
        let mut items = [0u16; ITEMS];
        for (d, &x) in items.iter_mut().zip(n) {
            *d = x as u16;
        }
        let taken = n.len();
        self.0 = rest;
        Some((kind, items, taken))
    }
}

/// Whether `slot`'s committed chain and the walk's records for it (`run`) hold
/// the same routines in the same order. `(hw, head, count)` describes the
/// chain: the pool's high-water mark, its head and its count.
fn unchanged(b: &[u8], run: &[u32], (hw, head, count): (usize, u16, u8)) -> bool {
    let chain = Chain {
        b,
        cur: usize::from(head),
        next: 0,
        left: usize::from(count),
        i: 0,
        k: 0,
        kind: 0,
        hw,
    };
    chain.eq(run.iter().map(|&x| (kind_of(x), x as u16)))
}

/// The records of the committed chain at `head` holding `count`, in walk order: each one's kind and
/// word.
pub(super) fn records(spill: &[u8], head: u16, count: u8) -> impl Iterator<Item = (u8, u16)> + '_ {
    chain(spill, head, count)
}

/// The routines of the committed chain at `head` holding `count`, in walk
/// order: granted triggers, activated abilities and statics alike, told
/// apart by the routine window the program serves them from.
pub fn routines(spill: &[u8], head: u16, count: u8) -> impl Iterator<Item = u16> + '_ {
    chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_TRIGGER)
        .map(|(_, r)| r)
}

/// The protection filter ids, each with what it keeps, of the committed chain at `head` holding `count`,
/// in walk order (CR 702.16a, 613.1f): what `Program::granted_protection_filter`
/// serves.
pub fn protections(spill: &[u8], head: u16, count: u8) -> impl Iterator<Item = (u8, Kept)> + '_ {
    let mut it = chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_PROTECTION)
        .map(|(_, w)| w);
    core::iter::from_fn(move || {
        let w = it.next()?;
        Some((w as u8, Kept::read(w, &mut it)))
    })
}

/// Chosen-choice protection `(id, marks, kept)` in the chain (CR 607.2d, 702.16a).
pub fn protections_chosen(
    spill: &[u8],
    head: u16,
    count: u8,
) -> impl Iterator<Item = (u8, super::chosen::Marks, Kept)> + '_ {
    use gx_prog::chosen::kind;
    let mut it = chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_PROTECTION_CHOSEN)
        .map(|(_, w)| w);
    core::iter::from_fn(move || {
        let (w0, ty) = (it.next()?, it.next()?);
        let mut m = with_quality(super::chosen::Marks::EMPTY, ty);
        let (col, seat) = choice_of(w0 >> 8 & 0x3f);
        if let Some(col) = col {
            m = m.with(kind::COLOUR, u16::from(col));
        }
        if let Some(seat) = seat {
            m = m.with(kind::PLAYER, u16::from(seat));
        }
        Some((w0 as u8, m, Kept::read(w0, &mut it)))
    })
}

/// The landwalk bytes of the committed chain at `head` holding `count`, in
/// walk order (CR 702.14a, 702.14b, 613.1f).
pub fn landwalks(spill: &[u8], head: u16, count: u8) -> impl Iterator<Item = u8> + '_ {
    chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_LANDWALK)
        .map(|(_, byte)| byte as u8)
}

/// The landwalk bytes of the abilities that the object of `e` has now, added up by `f` ([`each_landwalk`]).
/// `spill` is the view's `chars_spill`; the patches name the cards under a merged one.
#[inline]
pub fn landwalks_now(
    prog: &dyn derive::Program,
    (spill, patches): (&[u8], &[Patch]),
    e: &ChEntry,
    f: impl FnMut(u8),
) {
    each_landwalk(prog, (super::abilities::Given::Pool(spill), patches), e, f);
}

/// Hands `f` the landwalk byte of each ability of the object of `e`: the one of each face it has while it has its
/// abilities, and those it was given, which stay when they came after it lost the others (CR 702.14a, 702.140e, 613.1f,
/// 613.7, 113.10c).
/// None once it lost landwalk. What blocks it and what asks whether it has one read them here.
pub(super) fn each_landwalk(
    prog: &dyn derive::Program,
    (given, patches): (super::abilities::Given<'_>, &[Patch]),
    e: &ChEntry,
    mut f: impl FnMut(u8),
) {
    use super::{ch_flag, kw};
    let lost = super::abilities::lost_words(e);
    // The keyword bit is gone too where every ability is.
    if super::keywords(e) & kw::LANDWALK == 0 && (lost || e.flags & ch_flag::LOST_ALL == 0) {
        return;
    }
    if !lost {
        for (card, face) in super::value_faces(prog, patches, e.copy) {
            let walk = prog.face(card, face).landwalk;
            if walk != 0 {
                f(walk);
            }
        }
    }
    if gx_state::mutant::on("granted-landwalk-ignored") {
        return;
    }
    given.each(e, |(kind, byte)| {
        if kind == chars_spill_kind::GRANTED_LANDWALK {
            f(byte as u8);
        }
    });
}

/// The colour byte and the card types of every "hexproof from [quality]" granted in the committed
/// chain at `head` holding `count` (CR 702.11d, 613.1f), as `Program::hexproof_from` has them, and
/// whether what the face prints counts beside them.
#[cold]
pub fn hexproofs(spill: &[u8], head: u16, count: u8) -> ((u8, u16), bool) {
    // Engine point (wrong): a granted quality bars nothing.
    if gx_state::mutant::on("granted-hexproof-from-ignored") {
        return ((0, 0), true);
    }
    // Engine point (CR 702.11d): wrong, a granted card type bars nothing.
    let of_type = !gx_state::mutant::on("granted-hexproof-type-unread");
    chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_HEXPROOF)
        .fold(((0, 0), true), |((all, types), printed), (_, w)| {
            let ty = u32::from(w >> HEXPROOF_TYPE).checked_sub(1);
            let ty = ty.filter(|_| of_type).and_then(|t| 1u16.checked_shl(t));
            let all = (all | w as u8, types | ty.unwrap_or(0));
            (all, printed && w & HEXPROOF_ANEW == 0)
        })
}

/// Every grant of the chain, with its kind.
fn chain(spill: &[u8], head: u16, count: u8) -> Chain<'_> {
    Chain {
        b: spill,
        cur: usize::from(head),
        next: 0,
        left: usize::from(count),
        i: 0,
        k: 0,
        kind: 0,
        hw: usize::from(high_water(spill)),
    }
}

/// One slot's committed chain, read a routine at a time.
struct Chain<'a> {
    /// The `chars_spill` region.
    b: &'a [u8],
    /// The entry the next routine is in.
    cur: usize,
    /// The entry after `cur`, or 0 at the end of the chain.
    next: usize,
    /// Routines left in the chain.
    left: usize,
    /// The next routine of `cur`.
    i: usize,
    /// Grants `cur` holds.
    k: usize,
    /// The kind of grant `cur` holds.
    kind: u8,
    /// One past the pool's last used entry.
    hw: usize,
}

impl Chain<'_> {
    /// Moves into `cur`: its routine count and its link. None when the chain
    /// names an entry outside the pool or an empty one (a stale link).
    fn enter(&mut self) -> Option<()> {
        if self.cur == 0 || self.cur >= self.hw {
            return None;
        }
        let e = self.b.get(ENTRY * self.cur..ENTRY * self.cur + ENTRY)?;
        self.k = usize::from(byte_at(e, 3));
        self.kind = byte_at(e, 2);
        self.next = usize::from(word_at(e, 0));
        self.i = 0;
        (self.k != 0).then_some(())
    }
}

impl Iterator for Chain<'_> {
    type Item = (u8, u16);

    fn next(&mut self) -> Option<(u8, u16)> {
        while self.left != 0 {
            if self.i == self.k {
                // The first entry is `head` itself; later ones follow `next`.
                if self.k != 0 {
                    self.cur = self.next;
                }
                self.enter()?;
                continue;
            }
            let at = ENTRY * self.cur + 4 + 2 * self.i;
            self.i += 1;
            self.left -= 1;
            let kind = self.kind;
            return self.b.get(at..at + 2).map(|x| {
                (
                    kind,
                    <[u8; 2]>::try_from(x).map(u16::from_le_bytes).unwrap_or(0),
                )
            });
        }
        None
    }
}

/// Bumps `slot`'s `gen` and marks the abilities field, as `commit` does for a
/// `LOST_ALL` flip.
fn bump(r: &mut Refresh<'_, '_, '_>, si: usize) {
    let mut e = entry_at(r.parts.chars, si);
    let (g, wrapped) = e.r#gen.overflowing_add(1);
    e.r#gen = if wrapped { 0 } else { g };
    e.changed |= cf::CHARS_ABILITIES;
    put_entry(r.parts.chars, si, &e);
    if wrapped {
        r.parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    if !r.full {
        r.parts.dr.set_chars_moved(si);
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_owed(which, si);
        }
    }
}
