//! `gx-blob::canon::rewrite`: step 6 of canonical order, the rewrite of
//! every stored reference to CIx and every timestamp to its rank (12
//! "Algorithms": the order hook), over the copy `canon` writes.

use super::{Item, Parts, PartsMut, W, frames, item, live_excl, rows, until_is_obj, used};
use gx_state::event::emit::{
    GROUP_TAG, GROUP_TAG_MASK, MODE_TAG, ce_scope, lki_row_attacked_retarget,
    lki_row_objects_retarget, lki_row_spell_retarget, stack_word,
};
use gx_state::facts;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Lki, SeatFacts, Slot};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeRecord, LkiSpill};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigMark};
use gx_state::store::d10_combat::Combatant;
use gx_state::store::d11_copy_faces::Pile;
use gx_state::store::d15_everything_in::Sticker;
use gx_state::zone::{self, END, HIDDEN_INCARNATION};

/// `gx_prog::casting::alt::SNEAK`: alternative cost id of sneak (CR 702.190a;
/// mirror of `gx_prog::casting::alt::SNEAK`, pinned equal by
/// `crates/gx-scenario/tests/blob_link_tag.rs`).
pub const SNEAK_ALT_COST: u64 = 7;

/// Highest CR 607 card-ability link id (`gx_core::marks::link::CARD`,
/// `0x0000..=0x00FF`): `LINK` (CR 607.1) and `HIDEAWAY` (CR 702.75a) both
/// store a 16-bit object tag in `LinkedAbilityRecord.value`.
const CARD_LINK_MAX: u16 = 0x00FF;

/// `gx_core::marks::link::PREPARED_COPY`: the copy of a prepared permanent's
/// prepare spell holds the permanent's tag (CR 723.3c).
const PREPARED_COPY_LINK: u16 = 0x7F70;

/// `gx_core::marks::link::UNTAP_SKIP`: a row says something of a seat until its next untap step (CR
/// 611.2a), nothing of its owner, the object that wrote it as it resolved.
const SEAT_RULE_LINK: u16 = 0x7C02;

/// Whether the owner of a link row with id `link` is no part of the game's state: no reader asks it (mirror
/// of `gx_core::marks::link`, pinned equal by `crates/gx-scenario/tests/blob_link_tag.rs`).
#[inline]
pub const fn is_seat_rule_link(link: u16) -> bool {
    link == SEAT_RULE_LINK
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

/// `gx_core::marks::link::CREATED_WITH`: the row of a token holds the tag of what created it (CR 607.2c).
const CREATED_WITH_LINK: u16 = 0x7FC4;

/// `gx_core::marks::link::CHOSEN_OBJECT`: the tag of the object a source chose and keeps (CR 607.2d).
const CHOSEN_OBJECT_LINK: u16 = 0x7FCA;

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

/// `gx_core::marks::link::BLOCKED_PAIR`: the creature that blocked, its row holding the tag of the attacker
/// (CR 509.1g), an id for each combat phase of the turn.
const BLOCKED_PAIR_LINKS: (u16, u16) = (0x7E80, 0x7E8F);

/// `gx_core::marks::link::RESOLVED` and the id of its eighth ability index:
/// the resolution marks hold their source's tag (CR 603.7h).
const RESOLVED_LINKS: (u16, u16) = (0x7E30, 0x7E37);

/// `gx_core::marks::link::LINK_ORIGIN` and `RESOLVED_ORIGIN`: the tag of the card a gained ability is of
/// (CR 607.5).
const ORIGIN_LINKS: [u16; 2] = [0x7FBD, 0x7E9A];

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
        || (link >= BLOCKED_PAIR_LINKS.0 && link <= BLOCKED_PAIR_LINKS.1)
        || link == CONVOKED_LINK
        || link == TAP_PAID_LINK
        || link == PAID_OBJECT_LINK
        || link == PAIRED_LINK
        || link == CREATED_WITH_LINK
        || link == CHOSEN_OBJECT_LINK
        || link == PILE_FIRST_LINK
        || link == ORIGIN_LINKS[0]
        || link == ORIGIN_LINKS[1]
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

/// `gx_core::marks::link::ACT_TALLY_GRANT` and `ACT_TALLY_OF`, the id after its sixteen: the rows
/// that count the uses this turn of a given ability, and the note of which one an ability on the
/// stack is (CR 113.2c, 602.5c, 613.7).
const ACT_TALLY_GRANT_LINKS: (u16, u16) = (0x7EB0, 0x7EC0);

/// Whether `link` is one of [`ACT_TALLY_GRANT_LINKS`].
const fn counts_uses(link: u16) -> bool {
    link >= ACT_TALLY_GRANT_LINKS.0 && link <= ACT_TALLY_GRANT_LINKS.1
}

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
        || counts_uses(link)
}

/// A ts-valued `value` with its timestamp bits replaced by the rank of the
/// effect or object that has them (the oldest, if a wrap gives two); a row no
/// item matches names a grant that ended, which no timestamp is reused for, so
/// its bits are cleared; but for a count of uses ([`gone_rank`]).
fn re_ts(v: u16, items: &[Item]) -> u16 {
    (v & !TS_MASK) | ts_rank(v, items).unwrap_or(0)
}

/// The rank of the effect or object whose timestamp the bits of `v` are.
fn ts_rank(v: u16, items: &[Item]) -> Option<u16> {
    let at = items.iter().position(|it| {
        matches!(it.tag(), item::CE | item::SLOT) && it.ts() as u16 & TS_MASK == v & TS_MASK
    })?;
    Some((at as u16 + 1) & TS_MASK)
}

/// The timestamp bits of a row that counts the uses of an ability whose grant ended: abilities on the stack still
/// read it (CR 602.2, 113.7a), so two of them stay apart. The youngest gets the highest number, which no rank
/// reaches, the next one the number below. Their age is what tells them apart, as the bits wrap.
fn gone_rank(v: u16, p: &Parts<'_>, items: &[Item]) -> u16 {
    let next = p.header.next_ts as u16;
    let age = |v: u16| next.wrapping_sub(v) & TS_MASK;
    let gone = |v: u16| ts_rank(v, items).is_none();
    let counts = || {
        rows(p.links)
            .filter(|(_, r)| counts_uses(r.link))
            .map(|(_, r)| r.value)
    };
    let younger = counts().enumerate().filter(|&(i, x)| {
        // Each timestamp once: at its first row.
        age(x) < age(v) && gone(x) && !counts().take(i).any(|y| age(y) == age(x))
    });
    TS_MASK - younger.count() as u16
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

/// What a `LinkedAbilityRecord`'s `value` holds (CR 607.2a; 12 "Redact"; #7825).
/// One rule shared by `hidden_refs::stand_in` (both passes), `incarnation::tag_full`,
/// `canon::link_edges`, and [`To::tag`]:
/// - non-tag links are [`LinkValue::NotATag`];
/// - rows with no live owner (`owner.incarnation == 0`) or non-public rows whose `value` was
///   blanked to `0` by `blank_links_section` / `redact_links` because `owner` is hidden from the
///   viewing seat are [`LinkValue::Blank`];
/// - every other tag-valued row is [`LinkValue::Tag(slot, inc4)`], including `value == 0`
///   (`slot 0, inc 0 mod 16`, e.g. incarnation 16) when `owner` is public.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinkValue {
    Tag(u16, u16),
    Blank,
    NotATag,
}

/// Classifies a link row's `value` using the single rule of [`LinkValue`].
#[inline]
pub(super) fn link_value(link: u16, owner: u32, value: u16, owner_hidden: bool) -> LinkValue {
    if !is_tag_valued_link(link) {
        return LinkValue::NotATag;
    }
    if value == 0
        && (ObjRef::from_u32(owner).incarnation == 0
            || (owner_hidden && !crate::redact::PUBLIC_LINKS.contains(&link)))
    {
        return LinkValue::Blank;
    }
    LinkValue::Tag(value & 0x0FFF, value >> 12)
}

/// Whether `owner` is hidden from `view` (`Some((seat, n))`): true when `owner`'s slot is hidden
/// from `seat` now, or was already rewritten to a stand-in (`slot >= STAND_IN_BASE`).
#[inline]
pub(super) fn link_owner_hidden(owner: u32, slots: &[Slot], view: Option<(u8, usize)>) -> bool {
    let Some((seat, n)) = view else {
        return false;
    };
    let o = ObjRef::from_u32(owner);
    o.incarnation != 0
        && slots
            .get(usize::from(o.slot))
            .map_or(o.slot >= super::hidden_refs::STAND_IN_BASE, |s| {
                crate::redact::hidden_from(s.zone, s.known, seat, n)
            })
}

/// Where each slot's object goes: how every place that names one is rewritten.
#[derive(Clone, Copy)]
pub(super) struct To<'a> {
    /// The new number of each slot.
    pub(super) inv: &'a [u16],
    /// Empty for the canonical form, where a reference follows its slot's number whether or not the
    /// object is still there. For a seat's copy, the incarnation of each hidden card that gets a new
    /// number (0: it keeps its own): a reference to that object follows it as [`HIDDEN_NAMED`], and one to
    /// an object that is gone stays as it is, or it would tell that the two are one card (CR 400.7).
    /// With [`WAS_SPELL`] the spell that became the permanent follows it too, as [`HIDDEN_SPELL`]: all saw
    /// that the two are one card. [`HIDDEN_INCARNATION`] marks a card of a library or hand, which only its
    /// zone names.
    pub(super) was: &'a [u16],
}

/// The incarnation, in a seat's copy, of the face-down spell that a card with a new number was before.
/// No object of a game reaches it, and unlike [`HIDDEN_INCARNATION`] its link tag is never 0.
pub(super) const HIDDEN_SPELL: u16 = HIDDEN_INCARNATION + 1;

/// The incarnation of a face-down card with a new number in a seat's copy: the one after the spell's.
pub(super) const HIDDEN_NAMED: u16 = HIDDEN_SPELL + 1;

/// Beside an incarnation in [`To::was`]: the permanent was a spell, and its spell is named too.
pub(super) const WAS_SPELL: u16 = 0x8000;

impl To<'_> {
    /// The new number of `slot`.
    fn slot(self, slot: u16) -> u16 {
        self.inv.get(usize::from(slot)).copied().unwrap_or(slot)
    }

    /// The incarnation that a reference to `slot` at `inc` gets, of which `bits` are stored; `None` if it
    /// stays as it is.
    fn follows(self, slot: u16, inc: u16, bits: u16) -> Option<u16> {
        if self.was.is_empty() {
            return Some(inc);
        }
        let was = self.was.get(usize::from(slot)).copied().unwrap_or(0);
        let own = was & !WAS_SPELL;
        if own == 0 || own == HIDDEN_INCARNATION {
            None
        } else if own & bits == inc {
            Some(HIDDEN_NAMED & bits)
        } else if was & WAS_SPELL != 0 && (own - 1) & bits == inc {
            Some(HIDDEN_SPELL & bits)
        } else {
            None
        }
    }

    /// An ObjRef-form value; one of incarnation 0 (none, a seat, a set id) stays.
    pub(super) fn obj(self, v: u32) -> u32 {
        let r = ObjRef::from_u32(v);
        if r.incarnation == 0 || usize::from(r.slot) >= self.inv.len() {
            return v;
        }
        match self.follows(r.slot, r.incarnation, u16::MAX) {
            Some(incarnation) => ObjRef {
                slot: self.slot(r.slot),
                incarnation,
            }
            .to_u32(),
            None => v,
        }
    }

    /// A 16-bit link tag; blanked rows, non-tag rows, and out-of-range slots stay.
    pub(super) fn tag(self, link: u16, owner: u32, v: u16, owner_hidden: bool) -> u16 {
        let LinkValue::Tag(slot, inc) = link_value(link, owner, v, owner_hidden) else {
            return v;
        };
        if usize::from(slot) >= self.inv.len() {
            return v;
        }
        match self.follows(slot, inc, 0x000F) {
            Some(inc) => (self.slot(slot) & 0x0FFF) | (inc << 12),
            None => v,
        }
    }

    /// A `slot + 1` link (0 none).
    fn next(self, v: u16) -> u16 {
        match v.checked_sub(1) {
            Some(s) if usize::from(s) < self.inv.len() => self.slot(s).saturating_add(1),
            _ => v,
        }
    }

    /// Whether a set of slots may name `slot`: not a card of a hidden library or hand.
    fn in_sets(self, slot: usize) -> bool {
        self.was.get(slot) != Some(&HIDDEN_INCARNATION)
    }
}

/// Rewrites the named ObjRef fields of every row of a pool through `f`. The other fields of the
/// record are listed too, so a record that gets a new one is not built until it is said here
/// whether it names an object.
macro_rules! rw {
    ($pool:expr, $f:ident, $t:ident: $($field:ident),+; $($plain:ident),+ $(,)?) => {
        for r in $pool.iter_mut() {
            let $t { $($field,)+ $($plain: _),+ } = r;
            $( *$field = $f(*$field); )+
        }
    };
}

/// Destructures every field of `$r: &mut $t`, binding the fields before the semicolon as `&mut`
/// and ignoring the rest by name so a new field on `$t` fails to compile at the visit site.
macro_rules! visit_fields {
    ($r:expr, $t:ident: $($f:ident),+; $($plain:ident),+ $(,)?) => {
        let $t { $($f,)+ $($plain: _),+ } = $r;
    };
}

/// Fails to build when a record has a field that is not listed: those before the semicolon name slots
/// and are rewritten by hand in this module, the others name none.
macro_rules! fields {
    ($t:ident: $($f:ident),+; $($plain:ident),+ $(,)?) => {
        const _: fn($t) = |r| {
            let $t { $($f: _,)+ $($plain: _),+ } = r;
        };
    };
}

fields!(Slot: attached, stack_source, attach_head, attach_next;
    incarnation, card, face, zone, bits_owner, known, status, damage, timestamp, counters_0, counters_1,
    counters_2, spill, cast_x, cast_flags, stack_ability, targets_at, choice_at, pile, cast_as, down, base,
    origin, cmdr, ctl_base);
fields!(SeatFacts: ring_bearer;
    turns_taken, ring_level, room, dungeon, dungeons_done, start_life, experience, tickets, ctl_by, reserve);
fields!(CounterCell: slot; cell, stamp, next);
// By their kind (`gx_state::facts::lki_spill_kind`), in `gx-state`'s `lki_row_*_retarget`.
fields!(LkiSpill: items; next, kind, count);

/// A bitmap indexed by slot, re-indexed by CIx: bit `inv[s]` of `out` is
/// bit `s` of `src`. Walks the set bits only.
fn permute_bits(src: &[u32], to: To<'_>, out: &mut [u32]) {
    out.fill(0);
    for (i, word) in src.iter().enumerate() {
        let mut b = *word;
        while b != 0 {
            let s = i * 32 + b.trailing_zeros() as usize;
            b &= b - 1;
            let c = usize::from(to.slot(s as u16));
            if to.in_sets(s)
                && let Some(w) = out.get_mut(c / 32)
            {
                *w |= 1 << (c % 32);
            }
        }
    }
}

/// Rewrites the slot records' references and timestamps, the free bitmap
/// and the zone order (unordered segments sorted by CIx: their order is
/// engine noise, 12 "Decisions": zone order).
pub(super) fn rewrite_slots(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let to = w.to();
    // The trigger-record sweep's hint is engine bookkeeping, not game state:
    // game-equal stores give one blob (08 "Lifetimes").
    for x in o.facts.iter_mut() {
        *x &= !facts::MARK_SRC.mask();
    }
    for (s, r) in o.slots.iter_mut().zip(w.rank.iter()) {
        s.attached = to.obj(s.attached);
        s.stack_source = to.obj(s.stack_source);
        s.attach_head = to.next(s.attach_head);
        s.attach_next = to.next(s.attach_next);
        if s.timestamp != 0 && s.zone != zone::NONE {
            s.timestamp = *r;
        }
    }
    permute_bits(p.free, to, o.free);
    for x in o.order.iter_mut().filter(|x| **x != END) {
        *x = to.slot(*x);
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

/// Visits every `ObjRef` stored in a continuous-effect record.
pub(super) fn visit_ce_record(r: &mut CeRecord, f: &mut impl FnMut(u32) -> u32) {
    let (has_until, excl) = (until_is_obj(r), live_excl(r));
    visit_fields!(r, CeRecord: src, scope, until, regs;
        ts, routine, part, layer, bits_controller, dur_kind);
    (*src, *scope) = (f(*src), f(*scope));
    if has_until {
        *until = f(*until);
    }
    if excl != 0 {
        let m = f(excl);
        (regs[0], regs[1]) = (m as u16 as i16, (m >> 16) as u16 as i16);
    }
}

/// Per-class skip flags used only by `hidden_refs` wrong-engine mutants.
#[derive(Clone, Copy, Default)]
pub(super) struct Skip {
    pub(super) pending: bool,
    pub(super) stack_source: bool,
    pub(super) delayed: bool,
    pub(super) shields: bool,
    pub(super) ce: bool,
    pub(super) links: bool,
}

impl Skip {
    const NONE: Self = Self {
        pending: false,
        stack_source: false,
        delayed: false,
        shields: false,
        ce: false,
        links: false,
    };
}

/// Visits every `ObjRef` and 16-bit link tag in every pool of `o`: shared by
/// canonical order (`rewrite_pools`) and seat incarnation renumbering (`visit_all_refs`).
pub(super) fn visit_pool_refs(
    o: &mut PartsMut<'_>,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    visit_pool_refs_skip(o, Skip::NONE, f, tag);
}

fn visit_pool_refs_skip(
    o: &mut PartsMut<'_>,
    skip: Skip,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    visit_trigger_and_shield_refs(o, skip, f);
    visit_link_and_effect_refs(o, skip, f, tag);
}

fn visit_trigger_and_shield_refs(o: &mut PartsMut<'_>, skip: Skip, f: &mut impl FnMut(u32) -> u32) {
    rw!(o.lki, f, Lki: old, new_ref, attached; from, to, bits_owner, refs, chars_copy);
    visit_held_images(o.lki, o.lki_free, o.lki_spill, f);
    if !skip.pending {
        for (i, r) in o.pending.iter_mut().enumerate() {
            if used(o.pending_free, i) {
                visit_fields!(r, Pending: source, subject;
                    ability, amount, batch, source_lki, subject_lki, controller, flags, group_at, reserve);
                (*source, *subject) = (f(*source), f(*subject));
            }
        }
    }
    if !skip.delayed {
        rw!(o.delayed, f, Delayed: source, named;
            routine, subject_filter, named_lki, expires, kind, qualifier, controller, flags, player, reserve, number);
    }
    if !skip.links {
        rw!(o.trig, f, TrigMark: source; ability, bits_last_turn);
    }
    if !skip.shields {
        rw!(o.shields, f, Shield: source, recipient; remaining, source_filter, rider, bits_controller, flags);
    }
    rw!(o.combatants, f, Combatant: obj, target, declared_target; flags, bits_band, defending, reserve);
}

fn visit_link_and_effect_refs(
    o: &mut PartsMut<'_>,
    skip: Skip,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    if !skip.links {
        for (i, r) in o.links.iter_mut().enumerate() {
            let LinkedAbilityRecord { owner, value, link } = r;
            let orig_owner = *owner;
            *owner = f(*owner);
            if used(o.links_free, i) && is_tag_valued_link(*link) {
                *value = tag(*link, orig_owner, *value);
            }
        }
    }
    rw!(o.piles, f, Pile: obj;
        len, flags, refs, comp_0_top, comp_1, comp_2, comp_3, comp_4, comp_5, comp_6, comp_7, comp_8, comp_9);
    rw!(o.stickers, f, Sticker: obj; sticker, owner, sticker_kind, value, ts);
    if !skip.ce {
        for r in o.ce.iter_mut() {
            visit_ce_record(r, f);
        }
    }
    if !skip.pending {
        for t in o.targets.iter_mut() {
            *t = ObjRef::from_u32(f(t.to_u32()));
        }
    }
    visit_choices(o.slots, o.facts, o.choices, f);
}

/// Visits every `ObjRef` and 16-bit link tag in the whole store: slot links,
/// every pool ([`visit_pool_refs`]), and every live control frame.
pub(super) fn visit_all_refs(
    o: &mut PartsMut<'_>,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    visit_all_refs_skip(o, Skip::NONE, f, tag);
}

pub(super) fn visit_all_refs_skip(
    o: &mut PartsMut<'_>,
    skip: Skip,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    for s in o.slots.iter_mut() {
        visit_fields!(s, Slot: attached, stack_source;
            attach_head, attach_next, incarnation, card, face, zone, bits_owner, known, status, damage,
            timestamp, counters_0, counters_1, counters_2, spill, cast_x, cast_flags, stack_ability,
            targets_at, choice_at, pile, cast_as, down, base, origin, cmdr, ctl_base);
        *attached = f(*attached);
        if !skip.stack_source {
            *stack_source = f(*stack_source);
        }
    }
    visit_pool_refs_skip(o, skip, f, tag);
    frames::visit_frames(o.frames, o.control, o.slots.len(), f, tag);
}

/// Rewrites every pool's references to CIx.
pub(super) fn rewrite_pools(
    p: &Parts<'_>,
    w: &W<'_>,
    o: &mut PartsMut<'_>,
    view: Option<(u8, usize)>,
) {
    let to = w.to();
    visit_pool_refs(o, &mut |v| to.obj(v), &mut |link, owner, t| {
        let owner_hidden = link_owner_hidden(owner, p.slots, view);
        to.tag(link, owner, t, owner_hidden)
    });
    for (i, r) in o.links.iter_mut().enumerate() {
        if is_seat_rule_link(r.link) && used(p.links.1, i) {
            r.owner = ObjRef::NONE.to_u32();
        }
    }
    canonicalize_pending(o.pending, o.pending_free);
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

/// Packs all live pending trigger rows into `0..n` in canonical sorted order,
/// zeroes the remaining rows, and sets `pending_free` to one fixed free-list
/// pattern (rows `0..n` used, `n..len` free).
fn canonicalize_pending(out: &mut [Pending], free_out: &mut [u32]) {
    let mut n = 0usize;
    for i in 0..out.len() {
        if !used(free_out, i) {
            continue;
        }
        out[n] = out[i];
        n += 1;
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

/// Visits the targets of every spell an LKI row holds, as it last was on
/// the stack (CR 608.2h), and every object that was attached to, blocked or attacked by an
/// object that has left; a player is a small number and stays.
fn visit_held_images(
    lki: &[Lki],
    lki_free: &[u32],
    spill: &mut [LkiSpill],
    f: &mut impl FnMut(u32) -> u32,
) {
    let cell = core::cell::RefCell::new(f);
    let call = |v| (cell.borrow_mut())(v);
    for (i, l) in lki.iter().enumerate() {
        if used(lki_free, i) {
            lki_row_spell_retarget(l, spill, |v| {
                if v & GROUP_TAG_MASK == MODE_TAG || v & GROUP_TAG_MASK == GROUP_TAG {
                    v
                } else {
                    call(v)
                }
            });
            lki_row_objects_retarget(l, spill, call);
            lki_row_attacked_retarget(l, spill, call);
        }
    }
}

/// Visits any bound `ObjRef` held in a 1-word `choices` run:
/// - activated abilities (CR 702.49c: returned attacker's defender, paid objects, ability givers),
///   leaving mode/group tags, divided shares (`n > 1`), and seats (`incarnation == 0`) untouched. Shares take two
///   words or more and an object is written as a run of one, which the fold refuses beside them;
/// - spells cast for their sneak cost (CR 702.190b), which keep what the returned creature
///   attacked as `target + 1` in word 0 (seats and mode masks have `incarnation == 0` and stay).
fn visit_choices(
    slots: &[Slot],
    facts_words: &[u64],
    choices: &mut [u32],
    f: &mut impl FnMut(u32) -> u32,
) {
    for (i, s) in slots.iter().enumerate() {
        let Some((first, 1)) = stack_word::run(s.choice_at) else {
            continue;
        };
        let Some(v) = choices.get_mut(first) else {
            continue;
        };
        if s.stack_source != 0 {
            if s.cast_flags & gx_state::event::push_ability::ACTIVATED != 0
                && *v & GROUP_TAG_MASK != MODE_TAG
                && *v & GROUP_TAG_MASK != GROUP_TAG
            {
                *v = f(*v);
            }
        } else if facts_words
            .get(i)
            .is_some_and(|&w| facts::cast_for(w, SNEAK_ALT_COST))
            && !gx_state::mutant::on("seat-copy-skips-sneak-choice")
            && let Some(target) = v.checked_sub(1)
            && ObjRef::from_u32(target).incarnation != 0
        {
            *v = f(target).saturating_add(1);
        }
    }
}

/// Rewrites seat ring-bearer links, counter cells' owners and locked sets.
pub(super) fn rewrite_rest(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let to = w.to();
    for sf in o.seat_facts.iter_mut() {
        sf.ring_bearer = to.next(sf.ring_bearer);
    }
    for (i, c) in o.counters.iter_mut().enumerate() {
        if used(p.counters.1, i) {
            c.slot = to.slot(c.slot);
        }
    }
    let words = p.locked.len() / ce_scope::SETS as usize;
    if words > 0 {
        for (src, out) in p.locked.chunks(words).zip(o.locked.chunks_mut(words)) {
            permute_bits(src, to, out);
        }
    }
}

/// Rewrites every timestamp but the slots' to its rank; `next_ts` follows the last one.
pub(super) fn rank_rest(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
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
            r.value = match r.value {
                v if counts_uses(r.link) && ts_rank(v, items).is_none() => {
                    v & !TS_MASK | gone_rank(v, p, items)
                }
                v => re_ts(v, items),
            };
        }
    }
    o.header.next_ts = w.n_items as u32 + 1;
}
