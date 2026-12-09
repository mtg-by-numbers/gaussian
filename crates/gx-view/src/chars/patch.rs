//! Status-only refreshes (06 "Incremental behaviour").

use super::base::stack_mana_value;
use super::{ChEntry, ce, cf, field, set_field, sig, sig_of};
use crate::ce::part::{copy_val, zone_bit};
use crate::derive::{self, Refresh};
use gx_state::event::facet::{self, FacetSet};

/// Facets whose change moves only a signature status bit (tapped, attacking
/// or blocking, summoning sick, ability or spell on the stack): no layer, ce
/// filter or other slot reads them, so a slot dirty in these alone needs its
/// status field rewritten, not a walk.
pub(super) const STATUS_ONLY: FacetSet =
    facet::TAPPED | facet::COMBAT | facet::CONTROL_SINCE | facet::STACK;

/// Rewrites slot `si`'s signature status field from the store (the one field
/// a [`STATUS_ONLY`] facet moves; a spell on the stack also its mana value,
/// CR 202.3e) and commits it as `commit` does: a status-only change moves no
/// other chars field, so only `gen` advances. Cost: the entry's signature,
/// `gen` and mana value are read and written at their generated offsets
/// (06-ch-entry), never the 56 bytes decoded, compared and encoded.
pub(super) fn patch_status(r: &mut Refresh<'_, '_, '_>, si: usize) {
    let Some(slot) = r.facts.slots.get(si) else {
        return;
    };
    let zb = ce::zone_bit_of(slot.zone, r.facts.n);
    // `emblem::status_bits` reads `types` only in the command zone without a
    // commander mark, and stack mana value reads `mana_value` only on the stack.
    let own = (zb == zone_bit::STACK || (zb == zone_bit::COMMAND && slot.cmdr & 3 == 0))
        .then(|| r.prog.face(slot.card, slot.face));
    let status = crate::emblem::status_bits(slot, zb, own.map_or(1, |f| f.types));
    let entry = r
        .parts
        .chars
        .get_mut(ChEntry::SIZE * si..)
        .and_then(|b| b.first_chunk_mut::<{ ChEntry::SIZE }>());
    let (mut wrapped, mut moved) = (false, false);
    if let Some(x) = entry {
        let old_sig = u128::from_le_bytes(read(x, SIGNATURE));
        let mut sig = old_sig;
        set_field(&mut sig, sig::STATUS, 16, status);
        let [old_mv] = read(x, MANA_VALUE);
        // A spell's X is a `STACK` input too: its mana value is the face's
        // plus X, read only for a spell on the stack, so every other
        // status-only slot pays one zone test. The face is the slot's own
        // (read above) unless the copiable values name another.
        let mv = if zb == zone_bit::STACK {
            let copy = u32::from_le_bytes(read(x, COPY));
            let face = if copy_val::pack(slot.card, slot.face, 0) == copy
                && slot.face & copy_val::PROFILE == 0
            {
                own.map_or(0, |f| f.mana_value)
            } else {
                super::copy::face_patched(r.facts.patches, r.prog, copy)
                    .0
                    .mana_value
            };
            stack_mana_value(face, slot, zb)
        } else {
            old_mv
        };
        moved = mv != old_mv;
        if sig != old_sig || moved {
            let (g, wrap) = u16::from_le_bytes(read(x, GEN)).overflowing_add(1);
            wrapped = wrap;
            let changed = if moved { cf::CHARS_NAME } else { 0 };
            write(x, SIGNATURE, sig.to_le_bytes());
            write(x, GEN, (if wrap { 0 } else { g }).to_le_bytes());
            write(x, CHANGED, changed.to_le_bytes());
            write(x, MANA_VALUE, [mv]);
        }
    }
    if wrapped {
        r.parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    if moved {
        r.parts.dr.set_chars_moved(si);
    }
    r.parts.dr.take_slot(si, r.take_slot);
    if r.facts.slots.get(si).is_some_and(|s| s.attach_head != 0) {
        host_status(r, si);
    }
}

/// A host's status moved: what is attached to it re-tests its enchant filter
/// ("enchant tapped creature", CR 702.5a, 704.5m), so `sba_cand` must see the
/// slot move and `chars`' output with it. Only a program with an enchant
/// filter asks; a host with no such Aura pays one test of its chain head.
#[cold]
#[inline(never)]
fn host_status(r: &mut Refresh<'_, '_, '_>, si: usize) {
    if r.prog.has_enchant_filters() {
        r.parts.dr.set_chars_moved(si);
        r.parts.dr.bump_view(derive::CHARS_OUT);
    }
}

/// Byte offsets of the entry fields a status-only refresh touches (06-ch-entry).
const SIGNATURE: usize = core::mem::offset_of!(ChEntry, signature);
const COPY: usize = core::mem::offset_of!(ChEntry, copy);
const GEN: usize = core::mem::offset_of!(ChEntry, r#gen);
const CHANGED: usize = core::mem::offset_of!(ChEntry, changed);
const MANA_VALUE: usize = core::mem::offset_of!(ChEntry, mana_value);

/// The `N` bytes at `at` of entry `x`; zeros past its end.
fn read<const N: usize>(x: &[u8; ChEntry::SIZE], at: usize) -> [u8; N] {
    x.get(at..at + N)
        .and_then(|b| b.try_into().ok())
        .unwrap_or([0; N])
}

/// Writes `v` at `at` of entry `x`; nothing past its end.
fn write<const N: usize>(x: &mut [u8; ChEntry::SIZE], at: usize, v: [u8; N]) {
    if let Some(d) = x.get_mut(at..at + N) {
        d.copy_from_slice(&v);
    }
}

/// The chars fields where `a` and `b` differ (06-ch-entry `changed`).
pub(super) fn diff(a: &ChEntry, b: &ChEntry) -> u16 {
    const SUBTYPE_FLAGS: u8 = super::ch_flag::SUBTYPES | super::ch_flag::ALL_CREATURE_TYPES;
    let (sa, sb) = (sig_of(a), sig_of(b));
    let mut m = 0;
    let fields = [
        (
            field(sa, sig::TYPES, 24) != field(sb, sig::TYPES, 24),
            cf::CHARS_TYPES,
        ),
        (
            field(sa, sig::COLOURS, 8) != field(sb, sig::COLOURS, 8),
            cf::CHARS_COLORS,
        ),
        (
            field(sa, sig::KEYWORDS, 48) != field(sb, sig::KEYWORDS, 48)
                || (a.flags ^ b.flags) & !SUBTYPE_FLAGS != 0
                || a.protection != b.protection,
            cf::CHARS_ABILITIES,
        ),
        (
            (a.power, a.toughness) != (b.power, b.toughness),
            cf::CHARS_PT,
        ),
        (a.controller() != b.controller(), cf::CHARS_CONTROLLER),
        (
            a.name != b.name || a.mana_value != b.mana_value,
            cf::CHARS_NAME,
        ),
        (a.copy != b.copy, cf::CHARS_COPY),
        (
            a.subtypes != b.subtypes || (a.flags ^ b.flags) & SUBTYPE_FLAGS != 0,
            cf::CHARS_SUBTYPES,
        ),
        (
            field(sa, sig::SPARE, 8) != field(sb, sig::SPARE, 8),
            cf::CHARS_RULES,
        ),
    ];
    for (d, bit) in fields {
        if d {
            m |= bit;
        }
    }
    // Zone, owner and status bits of the signature change no chars field;
    // the entry still commits them.
    m
}

/// Like [`diff`], comparing two raw 56-byte [`ChEntry`] encodings directly
/// without decoding either struct (used by `adopt::adopt_row`).
#[inline]
pub(super) fn diff_bytes(a: &[u8; ChEntry::SIZE], b: &[u8; ChEntry::SIZE]) -> u16 {
    const SUBTYPE_FLAGS: u8 = super::ch_flag::SUBTYPES | super::ch_flag::ALL_CREATURE_TYPES;
    let sa = u128::from_le_bytes([
        a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9], a[10], a[11], a[12], a[13],
        a[14], a[15],
    ]);
    let sb = u128::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15],
    ]);
    let sx = sa ^ sb;
    let mut m = 0u16;
    if field(sx, sig::TYPES, 24) != 0 {
        m |= cf::CHARS_TYPES;
    }
    if field(sx, sig::COLOURS, 8) != 0 {
        m |= cf::CHARS_COLORS;
    }
    if field(sx, sig::KEYWORDS, 48) != 0 || (a[52] ^ b[52]) & !SUBTYPE_FLAGS != 0 || a[55] != b[55]
    {
        m |= cf::CHARS_ABILITIES;
    }
    if a[24..28] != b[24..28] {
        m |= cf::CHARS_PT;
    }
    if (a[51] ^ b[51]) & 0x0f != 0 {
        m |= cf::CHARS_CONTROLLER;
    }
    if a[20..24] != b[20..24] || a[50] != b[50] {
        m |= cf::CHARS_NAME;
    }
    if a[16..20] != b[16..20] {
        m |= cf::CHARS_COPY;
    }
    if a[32..48] != b[32..48] || (a[52] ^ b[52]) & SUBTYPE_FLAGS != 0 {
        m |= cf::CHARS_SUBTYPES;
    }
    if field(sx, sig::SPARE, 8) != 0 {
        m |= cf::CHARS_RULES;
    }
    m
}
