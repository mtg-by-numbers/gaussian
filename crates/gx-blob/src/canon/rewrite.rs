//! `gx-blob::canon::rewrite`: step 6 of canonical order, the rewrite of
//! every stored reference to CIx and every timestamp to its rank (12
//! "Algorithms": the order hook), over the copy `canon` writes.

use super::{Item, Parts, PartsMut, W, item, live_excl, until_is_obj, used};
use gx_state::event::emit::{
    ce_scope, lki_row_attacked_retarget, lki_row_objects_retarget, lki_row_spell_retarget,
};
use gx_state::facts;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::LkiSpill;
use gx_state::store::d08_triggers::Pending;
use gx_state::zone::{self, END};

/// Highest CR 607 card-ability link id (`gx_core::marks::link::CARD`,
/// `0x0000..=0x00FF`): `LINK` (CR 607.1) and `HIDEAWAY` (CR 702.75a) both
/// store a 16-bit object tag in `LinkedAbilityRecord.value`.
const CARD_LINK_MAX: u16 = 0x00FF;

/// `gx_core::marks::link::PREPARED_COPY`: the copy of a prepared permanent's
/// prepare spell holds the permanent's tag (CR 723.3c).
const PREPARED_COPY_LINK: u16 = 0x7F70;

/// `gx_core::marks::link::GAME_RULE` and `UNTAP_SKIP`: a row says something of a seat for the rest of the
/// game or until its next untap step (CR 611.2a), nothing of its owner, the object that wrote it as it
/// resolved.
const SEAT_RULE_LINKS: [u16; 2] = [0x7C00, 0x7C02];

/// Whether the owner of a link row with id `link` is no part of the game's state: no reader asks it (mirror
/// of `gx_core::marks::link`, pinned equal by `crates/gx-scenario/tests/blob_link_tag.rs`).
#[inline]
pub const fn is_seat_rule_link(link: u16) -> bool {
    link == SEAT_RULE_LINKS[0] || link == SEAT_RULE_LINKS[1]
}

/// `gx_core::marks::link::CONVOKED`: each row holds the tag of a creature that
/// convoked the owner spell (CR 702.51c).
const CONVOKED_LINK: u16 = 0x7F77;

/// `gx_core::marks::link::TAP_PAID`: each row holds the tag of a noncreature
/// permanent tapped to pay the owner spell's cost (CR 702.126a).
const TAP_PAID_LINK: u16 = 0x7F7F;

/// `gx_core::marks::link::PAID_OBJECT`: each row holds the tag of an object a cost
/// took that the owner's text refers to (CR 400.7j).
const PAID_OBJECT_LINK: u16 = 0x7F82;

/// `gx_core::marks::link::PAIRED`: the row of a paired creature holds the tag of the other
/// (CR 702.95b).
const PAIRED_LINK: u16 = 0x7FA8;
/// `gx_core::marks::link::PILE_FIRST`: each row holds the tag of the first card of
/// the melded permanent its owner left as part of (CR 713.8c).
const PILE_FIRST_LINK: u16 = 0x7F85;

/// `gx_core::marks::link::LATER_OBJECT`: each row holds the tag of a target of the
/// text a spell gone from the stack still runs (CR 608.2m).
const LATER_OBJECT_LINKS: (u16, u16) = (0x7F88, 0x7F8F);

/// `gx_core::marks::link::ONCE_TAKEN` and the last id of its 64-id
/// `(ability index, controller seat)` block: the once-each-turn action marks
/// hold their source's tag (CR 603.2h, 109.5).
const ONCE_TAKEN_LINKS: (u16, u16) = (0x7E40, 0x7E7F);

/// `gx_core::marks::link::DAMAGE_PAIR`: per-turn (source, recipient) damage
/// pair row holding the recipient's tag (CR 120.3, 603.10a).
const DAMAGE_PAIR_LINK: u16 = 0x7E0B;

/// `gx_core::marks::link::ENLISTED_BY`: the creature tapped to enlist, its
/// row holding the enlisting attacker's tag (CR 702.154a).
const ENLISTED_BY_LINK: u16 = 0x7E0D;

/// `gx_core::marks::link::CREWED` and `SADDLED`: the permanent tapped to crew or saddle, its row
/// holding the tag of what it was tapped for (CR 702.122c, 702.171c).
const CREWED_LINKS: (u16, u16) = (0x7E98, 0x7E99);

/// `gx_core::marks::link::RESOLVED` and the id of its eighth ability index:
/// the resolution marks hold their source's tag (CR 603.7h).
const RESOLVED_LINKS: (u16, u16) = (0x7E30, 0x7E37);

/// Whether a link row with id `link` carries a 16-bit object tag in `value`
/// (mirror of `gx_core::marks::link::is_tag_valued`, pinned equal by
/// `crates/gx-scenario/tests/blob_link_tag.rs`).
#[inline]
pub const fn is_tag_valued_link(link: u16) -> bool {
    link <= CARD_LINK_MAX
        || link == PREPARED_COPY_LINK
        || link == DAMAGE_PAIR_LINK
        || link == ENLISTED_BY_LINK
        || (link >= CREWED_LINKS.0 && link <= CREWED_LINKS.1)
        || link == CONVOKED_LINK
        || link == TAP_PAID_LINK
        || link == PAID_OBJECT_LINK
        || link == PAIRED_LINK
        || link == PILE_FIRST_LINK
        || (link >= LATER_OBJECT_LINKS.0 && link <= LATER_OBJECT_LINKS.1)
        || (link >= ONCE_TAKEN_LINKS.0 && link <= ONCE_TAKEN_LINKS.1)
        || (link >= RESOLVED_LINKS.0 && link <= RESOLVED_LINKS.1)
}

/// `gx_core::marks::link::ACT_ONCE_GRANT`: the mark of a granted "activate only
/// once" ability, `value` a place in its top three bits and a timestamp in the
/// low 13 (CR 602.5c, 613.7).
const ACT_ONCE_GRANT_LINK: u16 = 0x7F73;

/// `gx_core::marks::link::TRIG_ONCE_GRANT`: the per-turn mark of a granted
/// once-each-turn triggered ability, `value` a place in its top three bits and
/// a timestamp in the low 13 (CR 113.2c, 602.5c, 613.7).
const TRIG_ONCE_GRANT_LINK: u16 = 0x7E0E;

/// `gx_core::marks::link::ACT_ONCE_TURN_GRANT`: the per-turn mark of a granted
/// "activate only once each turn" ability, `value` a place in its top three
/// bits and a timestamp in the low 13 (CR 113.2c, 602.5c, 613.7).
const ACT_ONCE_TURN_GRANT_LINK: u16 = 0x7E0F;

/// `gx_core::marks::link::ACT_COUNT_GRANT` and the last id of its eight-id
/// block: per-turn marks of a granted fixed "activate no more than N times
/// each turn" ability (CR 113.2c, 602.5c, 613.7).
const ACT_COUNT_GRANT_LINKS: (u16, u16) = (0x7E28, 0x7E2F);

/// `gx_core::marks::link::ACT_TALLY_GRANT_KEY` and the last id of its four-id
/// block: per-turn key rows of a granted count-limited "activate no more than
/// N times each turn" ability (CR 113.2c, 602.5c, 613.7).
const ACT_TALLY_GRANT_KEY_LINKS: (u16, u16) = (0x7E18, 0x7E1B);

/// The timestamp bits of a timestamp-valued grant mark's `value`.
pub(super) const TS_MASK: u16 = 0x1FFF;

/// Whether a link row with id `link` holds a timestamp in `value`'s low 13 bits
/// (mirror of `gx_core::marks::link::is_ts_valued`, pinned equal by
/// `crates/gx-scenario/tests/blob_link_tag.rs`).
#[inline]
pub const fn is_ts_valued_link(link: u16) -> bool {
    link == ACT_ONCE_GRANT_LINK
        || link == TRIG_ONCE_GRANT_LINK
        || link == ACT_ONCE_TURN_GRANT_LINK
        || (link >= ACT_COUNT_GRANT_LINKS.0 && link <= ACT_COUNT_GRANT_LINKS.1)
        || (link >= ACT_TALLY_GRANT_KEY_LINKS.0 && link <= ACT_TALLY_GRANT_KEY_LINKS.1)
}

/// A ts-valued `value` with its timestamp bits replaced by the rank of the
/// effect or object that has them (the oldest, if a wrap gives two); a row no
/// item matches names a grant that ended, which no timestamp is reused for, so
/// its bits are cleared.
fn re_ts(v: u16, items: &[Item]) -> u16 {
    let at = items.iter().position(|it| {
        matches!(it.tag(), item::CE | item::SLOT) && it.ts() as u16 & TS_MASK == v & TS_MASK
    });
    (v & !TS_MASK) | at.map_or(0, |r| (r as u16 + 1) & TS_MASK)
}

/// Packs an `ObjRef` into the 16-bit link tag held in `LinkedAbilityRecord.value`:
/// slot in bits 0..12, low four incarnation bits in 12..16; `0` encodes to `0`
/// (mirror of `gx_core::trigger::link::tag`, pinned equal by
/// `crates/gx-scenario/tests/blob_link_tag.rs`).
#[inline]
pub const fn link_tag(obj: u32) -> u16 {
    if obj == 0 {
        return 0;
    }
    let o = ObjRef::from_u32(obj);
    (o.slot & 0x0FFF) | ((o.incarnation & 0x000F) << 12)
}

/// Decodes a non-zero 16-bit link tag into `(slot, low_4_incarnation_bits)`.
/// `0` means no tagged object (`None`).
#[inline]
pub(super) const fn decode_link_tag(tag: u16) -> Option<(u16, u16)> {
    if tag == 0 {
        None
    } else {
        Some((tag & 0x0FFF, tag >> 12))
    }
}

/// A 16-bit link tag with its 12-bit slot replaced by that slot's CIx,
/// keeping its 4-bit incarnation; `0` and out-of-range slots are unchanged.
#[inline]
fn re_tag(v: u16, inv: &[u16]) -> u16 {
    let Some((slot, inc)) = decode_link_tag(v) else {
        return 0;
    };
    match inv.get(usize::from(slot)) {
        Some(&c) => (c & 0x0FFF) | (inc << 12),
        None => v,
    }
}

/// An ObjRef-form value with its slot replaced by that slot's CIx;
/// incarnation-0 values (none, a seat, a set id) unchanged.
fn re(v: u32, inv: &[u16]) -> u32 {
    let r = ObjRef::from_u32(v);
    match (r.incarnation, inv.get(usize::from(r.slot))) {
        (0, _) | (_, None) => v,
        (inc, Some(&c)) => ObjRef {
            slot: c,
            incarnation: inc,
        }
        .to_u32(),
    }
}

/// A `slot + 1` link (0 none) through `inv`.
fn re1(v: u16, inv: &[u16]) -> u16 {
    match v.checked_sub(1).and_then(|s| inv.get(usize::from(s))) {
        Some(&c) => c.saturating_add(1),
        None => v,
    }
}

/// A bitmap indexed by slot, re-indexed by CIx: bit `inv[s]` of `out` is
/// bit `s` of `src`. Walks the set bits only.
fn permute_bits(src: &[u32], inv: &[u16], out: &mut [u32]) {
    out.fill(0);
    for (i, word) in src.iter().enumerate() {
        let mut b = *word;
        while b != 0 {
            let s = i * 32 + b.trailing_zeros() as usize;
            b &= b - 1;
            let c = usize::from(inv.get(s).copied().unwrap_or(s as u16));
            if let Some(w) = out.get_mut(c / 32) {
                *w |= 1 << (c % 32);
            }
        }
    }
}

/// Rewrites the slot records' references and timestamps, the free bitmap
/// and the zone order (unordered segments sorted by CIx: their order is
/// engine noise, 12 "Decisions": zone order).
pub(super) fn rewrite_slots(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let inv = &*w.inv;
    // The trigger-record sweep's hint is engine bookkeeping, not game state:
    // game-equal stores give one blob (08 "Lifetimes").
    for x in o.facts.iter_mut() {
        *x &= !facts::MARK_SRC.mask();
    }
    for (s, r) in o.slots.iter_mut().zip(w.rank.iter()) {
        s.attached = re(s.attached, inv);
        s.stack_source = re(s.stack_source, inv);
        s.attach_head = re1(s.attach_head, inv);
        s.attach_next = re1(s.attach_next, inv);
        if s.timestamp != 0 && s.zone != zone::NONE {
            s.timestamp = *r;
        }
    }
    permute_bits(p.free, inv, o.free);
    for x in o.order.iter_mut().filter(|x| **x != END) {
        *x = inv.get(usize::from(*x)).copied().unwrap_or(*x);
    }
    for z in 0..=u8::MAX {
        if zone::repositions(z, p.n) {
            continue;
        }
        let Some(h) = zone::header_of(p.index, z).and_then(|h| p.zones.get(h)) else {
            continue;
        };
        let s = usize::from(h.start);
        if let Some(seg) = o.order.get_mut(s..s + usize::from(h.len)) {
            seg.sort_unstable();
        }
    }
}

/// Rewrites the named ObjRef fields of every row of a pool.
macro_rules! rw {
    ($pool:expr, $inv:ident: $($f:ident),+) => {
        for r in $pool.iter_mut() {
            $( r.$f = re(r.$f, $inv); )+
        }
    };
}

/// Rewrites every pool's references to CIx.
pub(super) fn rewrite_pools(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let inv = &*w.inv;
    rw!(o.lki, inv: old, new_ref, attached);
    rewrite_held_images(p, inv, o.lki_spill);
    canonicalize_pending(p, inv, o.pending, o.pending_free);
    rw!(o.delayed, inv: source, named);
    rw!(o.trig, inv: source);
    rw!(o.shields, inv: source, recipient);
    rw!(o.combatants, inv: obj, target, declared_target);
    for (i, r) in o.links.iter_mut().enumerate() {
        // The slot of a gone writer names nothing: two games that differ only in it are one game.
        r.owner = if is_seat_rule_link(r.link) && used(p.links.1, i) {
            ObjRef::NONE.to_u32()
        } else {
            re(r.owner, inv)
        };
        if used(p.links.1, i) && is_tag_valued_link(r.link) {
            r.value = re_tag(r.value, inv);
        }
    }
    rw!(o.piles, inv: obj);
    rw!(o.stickers, inv: obj);
    for r in o.ce.iter_mut() {
        (r.src, r.scope) = (re(r.src, inv), re(r.scope, inv));
        if until_is_obj(r) {
            r.until = re(r.until, inv);
        }
        let excl = live_excl(r);
        if excl != 0 {
            let mapped = re(excl, inv);
            // Fits: repack a rewritten 32-bit ObjRef into two 16-bit cells.
            r.regs[0] = mapped as u16 as i16;
            r.regs[1] = (mapped >> 16) as u16 as i16;
        }
    }
    for t in o.targets.iter_mut() {
        *t = ObjRef::from_u32(re(t.to_u32(), inv));
    }
    rewrite_activated_choices(p.slots, inv, o.choices);
}

/// Canonical sort key for a pending trigger row after CIx rewrite.
fn pending_key(p: &Pending) -> (u32, u32, u16, u16, u16, u16, u16, u8, u8, u16, u16) {
    (
        p.source,
        p.subject,
        p.ability,
        p.amount,
        p.batch,
        p.source_lki,
        p.subject_lki,
        p.controller,
        p.flags,
        p.group_at,
        p.reserve,
    )
}

/// Rewrites pending triggers' object references to CIx, packs all live rows into
/// `0..n` in canonical sorted order, zeroes the remaining rows, and sets
/// `pending_free` to one fixed free-list pattern (rows `0..n` used, `n..len` free).
fn canonicalize_pending(p: &Parts<'_>, inv: &[u16], out: &mut [Pending], free_out: &mut [u32]) {
    let mut n = 0usize;
    for (i, row) in p.pending.0.iter().enumerate() {
        if !used(p.pending.1, i) {
            continue;
        }
        let mut r = *row;
        r.source = re(r.source, inv);
        r.subject = re(r.subject, inv);
        if let Some(dst) = out.get_mut(n) {
            *dst = r;
            n += 1;
        }
    }
    if let Some(live) = out.get_mut(..n) {
        live.sort_unstable_by_key(pending_key);
    }
    if let Some(rest) = out.get_mut(n..) {
        rest.fill(Pending::ZERO);
    }
    free_out.fill(0);
    for i in n..out.len() {
        zone::set_bit(free_out, i, true);
    }
}

/// Rewrites the targets of every spell an LKI row holds, as it last was on
/// the stack (CR 608.2h), and every object that was attached to, blocked or attacked by an
/// object that has left; a player is a small number and stays.
fn rewrite_held_images(p: &Parts<'_>, inv: &[u16], spill: &mut [LkiSpill]) {
    for (i, l) in p.lki.0.iter().enumerate() {
        if used(p.lki.1, i) {
            lki_row_spell_retarget(l, spill, |v| re(v, inv));
            lki_row_objects_retarget(l, spill, |v| re(v, inv));
            lki_row_attacked_retarget(l, spill, |v| re(v, inv));
        }
    }
}

/// Rewrites any bound `ObjRef` held in an activated ability's `choices` run
/// (CR 702.49c: the returned attacker's defender); seats (`incarnation == 0`)
/// are unchanged by [`re`].
fn rewrite_activated_choices(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    inv: &[u16],
    choices: &mut [u32],
) {
    for s in slots {
        if s.stack_source != 0
            && s.cast_flags & gx_state::event::push_ability::ACTIVATED != 0
            && let Some((first, n)) = gx_state::event::emit::stack_word::run(s.choice_at)
            && let Some(run) = choices.get_mut(first..first + n)
        {
            for v in run.iter_mut() {
                *v = re(*v, inv);
            }
        }
    }
}

/// Rewrites seat ring-bearer links, counter cells' owners, locked sets, and
/// every ranked timestamp; `next_ts` follows the last rank.
pub(super) fn rewrite_rest(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let inv = &*w.inv;
    for sf in o.seat_facts.iter_mut() {
        sf.ring_bearer = re1(sf.ring_bearer, inv);
    }
    for (i, c) in o.counters.iter_mut().enumerate() {
        if used(p.counters.1, i) {
            c.slot = inv.get(usize::from(c.slot)).copied().unwrap_or(c.slot);
        }
    }
    let words = p.locked.len() / ce_scope::SETS as usize;
    if words > 0 {
        for (src, out) in p.locked.chunks(words).zip(o.locked.chunks_mut(words)) {
            permute_bits(src, inv, out);
        }
    }
    let items = w.items.get(..w.n_items).unwrap_or(&[]);
    for (r, it) in items.iter().enumerate() {
        let rank = r as u32 + 1;
        let i = it.idx();
        match it.tag() {
            item::CE => o.ce.get_mut(i).map(|x| x.ts = rank),
            item::COUNTER => o.counters.get_mut(i).map(|x| x.stamp = rank),
            item::STICKER => o.stickers.get_mut(i).map(|x| x.ts = rank),
            _ => None,
        };
    }
    for (i, r) in o.links.iter_mut().enumerate() {
        if used(p.links.1, i) && is_ts_valued_link(r.link) {
            r.value = re_ts(r.value, items);
        }
    }
    o.header.next_ts = w.n_items as u32 + 1;
}
