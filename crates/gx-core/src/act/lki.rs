//! `gx-core::act::lki`: last-known-information rows for stack abilities whose
//! source leaves its zone while the ability is on the stack (CR 113.7a,
//! 608.2h), for departed members of a resolving batch trigger's event group
//! (CR 603.10a, 608.2h, 702.15c, 702.2e), and for a resolving stack object's
//! targets that leave their zone while it resolves (CR 608.2h, 400.7; the
//! frame's tail, `act::lki::target`).
//!
//! A triggered ability whose source had already left before `TriggerPut` holds
//! an `Lki` row in `cast_flags & LKI_MASK` (D17). An activated ability—or a
//! triggered ability whose source was still on the battlefield when it went on
//! the stack—has no `Lki` row yet; when a `ZoneMove` moves its `stack_source`
//! (whether as an activation cost such as `Sacrifice this` or by removal in
//! response), [`commit_watching`] pulls pre-batch `chars` and emits one
//! `SourceLki` per holder with the same staged image a pending trigger gets, so
//! `lki_find` shares one row per departure between every holder of it
//! (CR 113.7a, 608.2h, 400.7). The row, not a run of the `choices` pool, is
//! the unit of storage: a seat's eleven abilities from eleven departures cost
//! eleven rows of a 96-row pool, never ten 15-word runs of a 160-word pool.
//!
//! A source that phases out is captured the same way, and again if it departs after it phased in (CR 702.26b,
//! 702.26d): the new image takes the place of the old one.
//!
//! Cost: [`watching`] returns `false` on one empty-stack check when the stack
//! is empty and one `stack_source` compare per stack object when only spells
//! are on the stack; a target's capture is one frame-header read once a batch
//! moves an object and no source LKI is owed. The snapshot buffer lives only
//! in the cold capture path.

use gx_prog::filter::atom::worn;
use gx_state::event::emit::{FIGHTS, KeptCells, ability_host_row, kind_of, source_lki_cause};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, push_ability};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

mod group;
use group::{GroupSnap, MAX_GROUP_SNAPS};

mod pending;
use pending::{
    Asks, PendingImage, PendingSnaps, PendingStage, emit_pending_snaps, has_pending,
    pack_pending_lki, pending_awaiting,
};

mod rest;

mod left;
pub(crate) use left::{KEPT_TAIL, LeftRows};
pub(super) use left::{any_heard, any_kept, with_left};

mod card;
pub(crate) use card::lki_card_slot;

mod read;
pub(crate) use read::*;

mod set;
pub use set::moved_lki;
use set::{MAX_SET_SNAPS, SetSnap, SetStage, emit_set_snaps};

mod target;
#[cfg(test)]
mod tests;
use target::{MAX_TARGETS, TargetSnap, target_watching};

use super::ActError;
use crate::replace::ReplError;

/// The departing sources staged before a batch, one image each, however many abilities wait for one. Those past it
/// are captured one at a time as the batch is written ([`rest`]).
const MAX_SNAPS: usize = 24;

/// Stack-ability rows staged in one batch: one per ability (and per paid object)
/// awaiting a moved source, up to half the slots at eight seats. The images
/// are kept once per moved source ([`MAX_SNAPS`]); more rows than this of one source are a
/// capacity stall, never a drop.
const MAX_SNAP_ROWS: usize = gx_state::store::n8::S / 2;

/// Byte offsets of `ChEntry.gen` and `ChEntry.changed`: derived dirty counters, unused as such in an
/// LKI copy, which holds there how often the permanent had mutated ([`kept_mutated`]), and the
/// object's `cast_flags & kick::MASK` (CR 702.33d) with its [`kept_worn`] bits. The bytes are canonical.
const DIRTY_START: usize = core::mem::offset_of!(ChEntry, r#gen);
const DIRTY_END: usize = DIRTY_START + 4;
const _: () = assert!(core::mem::offset_of!(ChEntry, changed) == DIRTY_START + 2);

/// The kick bits of slot `s` (`cast_flags & kick::MASK` for a non-ability
/// object, `0` for a stack ability object; CR 702.33d).
#[inline]
pub(crate) fn slot_kicks(s: &gx_state::store::d01_store_identity_zones::Slot) -> u16 {
    gx_view::chars::paid_options(s)
}

/// Where the [`worn`] bits of a permanent stand in the `changed` field of its LKI copy, past the kick bits.
const WORN_SHIFT: u32 = 10;
/// What such a copy tells of the permanent as it left: that it was equipped, enchanted, modified (CR 700.9).
const WORN_KEPT: u8 = worn::EQUIPPED | worn::ENCHANTED | worn::MODIFIED;
const _: () = assert!(gx_prog::casting::kick::MASK >> WORN_SHIFT == 0);

/// What [`packed`] reads of an object: the view, the program and the piles.
type Read<'a> = (
    &'a gx_view::derive::View<'a>,
    &'a dyn Program,
    &'a [gx_state::store::d11_copy_faces::Pile],
);

/// What the `changed` field of the LKI copy of the permanent in slot `s` keeps, before the batch that takes it
/// away: its kick bits, and whether it is equipped, enchanted, modified (CR 608.2h); past those, how often it had
/// mutated ([`MUTATED_SHIFT`]) and how many a waiting ability counts on it ([`ATTACHED_SHIFT`]). What was
/// attached to it may be gone, or be something else, by the time that is asked.
fn kept_word<B: ?Sized>(
    r: &emit::Regions<'_, B>,
    (v, prog, piles): Read<'_>,
    (si, s, ctl): (usize, &gx_state::store::d01_store_identity_zones::Slot, u8),
) -> u32 {
    let mut kicks = u32::from(slot_kicks(s)) | emit::pile::times_mutated(piles, s) << MUTATED_SHIFT;
    if s.attach_head != 0 {
        kicks |= left::attached_asked(r, (v, prog), (si, s, ctl)) << ATTACHED_SHIFT;
    }
    let asked = prog.side_flags() & gx_prog::side::flag(gx_prog::side::WORN_KEPT) != 0;
    if !asked || s.zone != zone::battlefield(r.n) {
        return kicks;
    }
    let bits = chars::worn_now((v, prog), (r.slots, r.counter_spill), (si, ctl)) & WORN_KEPT;
    kicks | u32::from(bits) << WORN_SHIFT
}

/// Where the word of [`kept_word`] holds what the `gen` field of the copy keeps: how often the
/// permanent had mutated as it left (CR 702.140c, 608.2h).
const MUTATED_SHIFT: u32 = 16;
/// Where it holds, past that, [`left::attached_asked`]: the high 12 bits of `gen`, more than a store has slots.
const ATTACHED_SHIFT: u32 = 20;
const _: () = assert!(gx_state::store::n8::S + 1 < 1 << (u32::BITS - ATTACHED_SHIFT));

/// How many objects attached to the permanent with the LKI copy `e` its waiting abilities count, as it left
/// (CR 113.7a, 608.2h); `None` when none was kept.
pub(crate) fn kept_attached(e: &ChEntry) -> Option<u32> {
    u32::from(e.r#gen >> (ATTACHED_SHIFT - MUTATED_SHIFT)).checked_sub(1)
}

/// How often the permanent with the LKI copy `e` had mutated as it left.
pub(crate) fn kept_mutated(e: &ChEntry) -> u32 {
    // Engine point (CR 608.2h): wrong, what has left never mutated.
    if gx_state::mutant::on("left-creature-never-mutated") {
        return 0;
    }
    u32::from(e.r#gen) & ((1 << (ATTACHED_SHIFT - MUTATED_SHIFT)) - 1)
}

/// The [`worn`] bits the LKI copy `e` of a permanent that left keeps (CR 608.2h).
pub(crate) fn kept_worn(e: &ChEntry) -> u8 {
    // Engine point (CR 608.2h): wrong, nothing was attached to what has left.
    if gx_state::mutant::on("left-source-was-bare") {
        return 0;
    }
    (e.changed >> WORN_SHIFT) as u8 & WORN_KEPT
}

/// Makes a 56-byte `ChEntry` LKI copy canonical: writes `kept` ([`kept_word`], or the kick bits
/// alone) over the derived dirty counters, its low half into `changed`, its high half into `gen`
/// (CR 608.2h, 702.33d).
#[inline]
pub(crate) fn canon_chars(copy: &mut [u8], kept: u32) {
    if let Some(dst) = copy.get_mut(DIRTY_START..DIRTY_END) {
        dst.copy_from_slice(&kept.rotate_left(16).to_le_bytes());
    }
}

/// Pre-batch slot state recorded in phase 2 for one batch row: zone, owner
/// byte (F10: a cease-to-exist move wipes the slot), kick bits (CR 702.33d:
/// `ZoneMove` resets `cast_flags`) and facts word (D-ARCH1: `ZoneMove` clears
/// it, CR 400.7). Twelve bytes a row: the batch keeps one a row, so the whole
/// match list stays under the copy the compiler inlines. The zone byte is
/// kept XOR `zone::NONE`, so [`Self::NONE`] is all zero bytes and a full
/// pre-batch array (`Matches`) is one zero fill, not a copy of a constant
/// image.
#[derive(Clone, Copy)]
pub(crate) struct BeforeRow {
    /// The zone byte XOR `zone::NONE`, the owner byte and the kick bits.
    meta: u32,
    /// The facts word, low then high.
    lo: u32,
    hi: u32,
}

impl BeforeRow {
    pub(crate) const NONE: Self = Self {
        meta: 0,
        lo: 0,
        hi: 0,
    };

    const fn of(zone: u8, owner: u8, kicks: u16, facts: u64) -> Self {
        Self {
            meta: (zone ^ zone::NONE) as u32 | (owner as u32) << 8 | (kicks as u32) << 16,
            lo: facts as u32,
            hi: (facts >> 32) as u32,
        }
    }

    /// Bit of `meta` that marks a `Draw` row naming no card (CR 121.4). Only
    /// `ZoneMove` rows carry an owner byte (`find` reads those alone), so a
    /// `Draw` row's owner byte is free and its zone, kick and facts reads stay
    /// zero.
    const NO_CARD: u32 = 1 << 8;

    /// This row, marked as a `Draw` that names no card: the library was empty.
    pub(crate) const fn with_no_card(mut self) -> Self {
        self.meta |= Self::NO_CARD;
        self
    }
    /// Whether the row is a `Draw` that names no card (CR 121.4).
    pub(crate) const fn no_card(self) -> bool {
        self.meta & Self::NO_CARD != 0
    }

    /// The zone before the batch.
    pub(crate) const fn zone(self) -> u8 {
        self.meta as u8 ^ zone::NONE
    }
    /// The owner byte before the batch.
    pub(crate) const fn owner(self) -> u8 {
        (self.meta >> 8) as u8
    }
    /// The kick bits before the batch (`cast_flags & kick::MASK`); of a discard's
    /// row, [`Self::discarded`].
    pub(crate) const fn kicks(self) -> u16 {
        (self.meta >> 16) as u16
    }
    /// The card a discard's row discards (CR 701.9a) or a land play's row plays (305.1): neither
    /// has kick bits, and a shuffle may move the card to another slot before it is read.
    pub(crate) const fn discarded(self) -> u16 {
        self.kicks()
    }
    /// This damage row, with the toughness of what it is dealt to before the batch ([`Self::discarded`] reads it):
    /// one more than that toughness, so that 0 is a row that says nothing (CR 120.3). A negative one is 0.
    pub(crate) fn with_toughness(mut self, n: i64) -> Self {
        let kept = n.clamp(0, i64::from(u16::MAX) - 1) as u32 + 1;
        self.meta = self.meta & 0xFFFF | kept << 16;
        self
    }
    /// The facts word before the batch (D-ARCH1).
    pub(crate) const fn facts(self) -> u64 {
        self.lo as u64 | (self.hi as u64) << 32
    }

    /// Captures the pre-batch zone, owner byte, kick bits and facts word of
    /// `ev`'s subject from one slot lookup, and reports whether that slot has
    /// an attachment link (`attached != ObjRef::NONE`) and whether it holds a counter
    /// or fights (nonzero), for a move.
    pub(crate) fn capture<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> (Self, bool, u32) {
        match kind_of(ev.kind) {
            Some(K::ZoneMove) => {
                let r = g.regions();
                gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                    .and_then(|si| {
                        let facts = r.facts.get(usize::from(si)).copied().unwrap_or(0);
                        r.slots.get(usize::from(si)).map(|s| (s, facts))
                    })
                    .map_or((Self::NONE, false, 0), |(s, facts)| {
                        let word = match names_its_card(ev) {
                            true => s.card,
                            false => slot_kicks(s),
                        };
                        (
                            Self::of(s.zone, s.bits_owner, word, facts),
                            s.attached != ObjRef::NONE.to_u32(),
                            KeptCells::bits(s) | u32::from(s.status & FIGHTS),
                        )
                    })
            }
            // CR 601.2a, 603.10a: a card put on the stack to be cast left this zone.
            Some(K::PushSpell) => {
                let r = g.regions();
                let s = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                    .and_then(|si| r.slots.get(usize::from(si)));
                (
                    s.map_or(Self::NONE, |s| Self::of(s.zone, 0, 0, 0)),
                    false,
                    0,
                )
            }
            Some(K::Unattach | K::Attach) => {
                let r = g.regions();
                let att = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                    .and_then(|si| r.slots.get(usize::from(si)))
                    .is_some_and(|s| s.attached != ObjRef::NONE.to_u32());
                (Self::NONE, att, 0)
            }
            _ => (Self::NONE, false, 0),
        }
    }

    /// Finds the pre-batch record phase 2 saved for moving object `obj`; a discarded
    /// card's and a played land's has no kick bits.
    pub(crate) fn find(before: &[Self], rows: &[Event], obj: u32) -> Option<Self> {
        rows.iter()
            .zip(before.iter())
            .find(|(ev, _)| kind_of(ev.kind) == Some(K::ZoneMove) && ev.a == obj)
            .map(|(ev, &b)| match names_its_card(ev) {
                true => Self {
                    meta: b.meta & 0xFFFF,
                    ..b
                },
                false => b,
            })
    }
}

/// Whether the record of the move `ev` keeps the card in place of the kick bits
/// ([`BeforeRow::discarded`]): of a discard and of a land play, whose cards have none (CR 701.9a,
/// 305.1, 702.33d).
pub(crate) fn names_its_card(ev: &Event) -> bool {
    ev.cause == zone::Cause::Discard as u8 || ev.cause == zone::Cause::Play as u8
}

/// The pre-batch copy of the object `ev` moves (D4 phase 2, D17).
pub(super) fn lki_of<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
) -> Option<gx_state::store::d01_store_identity_zones::Slot> {
    if kind_of(ev.kind) != Some(K::ZoneMove) {
        return None;
    }
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))?;
    r.slots.get(si as usize).copied()
}

/// One stack ability's staged source `Lki` image: the departure of the object
/// it names as its `stack_source`, in the same words a pending holder stages,
/// so `lki_find` gives both holders one row (CR 113.7a, 608.2h; D17).
#[derive(Clone, Copy)]
pub(super) struct Snap {
    stack_obj: u32,
    /// The index of the source's staged image, shared by every ability of it.
    image: u8,
    /// Whose image it is, as the `SourceLki` cause bit that says so: 0 for the source,
    /// `PAID` for the object the ability's cost named (CR 602.2b, 608.2h), `HOST` for the
    /// source's host (CR 303.4, 608.2h).
    of: u8,
}

impl Snap {
    const ZERO: Self = Self {
        stack_obj: 0,
        image: 0,
        of: 0,
    };
}

/// The stack abilities' staging: one image per moved source and one row per
/// ability awaiting it (CR 113.7a, 608.2h).
struct StackStage {
    images: [PendingImage; MAX_SNAPS],
    ni: usize,
    rows: [Snap; MAX_SNAP_ROWS],
    n: usize,
}

impl StackStage {
    const NEW: Self = Self {
        images: [PendingImage::ZERO; MAX_SNAPS],
        ni: 0,
        rows: [Snap::ZERO; MAX_SNAP_ROWS],
        n: 0,
    };

    /// The collected rows and images.
    fn view(&self) -> (&[Snap], &[PendingImage]) {
        (
            self.rows.get(..self.n).unwrap_or(&[]),
            self.images.get(..self.ni).unwrap_or(&[]),
        )
    }
}

/// Pre-batch LKI snapshots collected by [`with_snapshots`] for stack abilities,
/// pending triggers and the resolving object's targets whose sources are moved
/// by the batch.
#[derive(Clone, Copy)]
pub(super) struct Snaps<'a> {
    pub(super) stack: &'a [Snap],
    pub(super) stack_images: &'a [PendingImage],
    pub(super) pending: PendingSnaps<'a>,
    pub(super) groups: &'a [GroupSnap],
    /// More event-group members leave than `groups` holds ([`group::emit_rest`]).
    pub(super) more: bool,
    /// More sources leave than `stack` and `pending` hold ([`rest::emit_sources`]).
    pub(super) more_sources: bool,
    /// The innermost `Resolve` frame's object the targets belong to.
    pub(super) target_obj: u32,
    pub(super) targets: &'a [TargetSnap],
    pub(super) set: &'a [SetSnap],
    /// `(spell_obj, x_word)` updates for stack spells linked to a leaving hand card (CR 608.2h).
    pub(super) paid_hand: &'a [(u32, u16)],
}

impl Snaps<'_> {
    pub(super) const EMPTY: Self = Self {
        stack: &[],
        stack_images: &[],
        pending: PendingSnaps::EMPTY,
        groups: &[],
        more: false,
        more_sources: false,
        target_obj: 0,
        targets: &[],
        set: &[],
        paid_hand: &[],
    };

    pub(super) fn is_empty(&self) -> bool {
        self.stack.is_empty()
            && self.pending.rows.is_empty()
            && self.groups.is_empty()
            && self.targets.is_empty()
            && self.set.is_empty()
            && self.paid_hand.is_empty()
    }
}

/// Whether `ev` is a non-creation `ZoneMove` naming a live object.
#[inline]
pub(super) fn is_object_move(ev: &Event) -> bool {
    kind_of(ev.kind) == Some(K::ZoneMove) && ev.cause != zone::Cause::Create as u8 && ev.a != 0
}

/// Whether `ev` removes an object from its zone as a resolving target
/// departure: a non-creation `ZoneMove` or a `PopStack` removing a stack
/// ability (CR 608.2h, 701.6a, 113.7).
#[inline]
pub(super) fn is_target_departure(ev: &Event) -> bool {
    is_object_move(ev) || (kind_of(ev.kind) == Some(K::PopStack) && ev.a != 0)
}

/// Whether `ev` takes the source of an ability, or what it asks of beside that, out of what the ability can look
/// at: it leaves its zone or phases out (CR 113.7a, 608.2h, 702.26b).
#[inline]
fn departs(ev: &Event) -> bool {
    is_object_move(ev) || group::phases_out(ev)
}

/// Whether the holder of row word `held` (row + 1, 0 for none) awaits a row of `src`: it has none, or an image
/// from when `src` phased out, which a new one takes the place of ([`emit::image_renewed`]).
fn awaits_row((slots, _, lki, _): Rows<'_>, held: u16, src: u32) -> bool {
    match usize::from(held & push_ability::LKI_MASK).checked_sub(1) {
        None => true,
        Some(row) => {
            (lki.get(row)).is_some_and(|l| emit::image_renewed(slots, l, ObjRef::from_u32(src)))
        }
    }
}

/// Whether `slot` on the stack is an ability awaiting LKI capture for `src`:
/// its own source departs and it holds no row of that yet (CR 113.7a, 608.2h).
fn awaits_lki(r: Rows<'_>, s: &gx_state::store::d01_store_identity_zones::Slot, src: u32) -> bool {
    s.stack_source == src && awaits_row(r, s.cast_flags, src)
}

/// Whether `s` is a spell or activated ability whose cost named an object (its choice
/// word 0, `power_x` / `paid_cost`) and that holds no row for `src` yet (CR 400.7j, 602.2b, 608.2h).
fn may_await_paid(
    r: Rows<'_>,
    s: &gx_state::store::d01_store_identity_zones::Slot,
    src: u32,
) -> bool {
    (s.stack_source == 0 || s.cast_flags & push_ability::ACTIVATED != 0)
        && s.choice_at != 0
        && awaits_row(r, s.pile, src)
}

/// Whether `s` awaits LKI for the object `src`, which it named in its first
/// choice word, and `src` leaves its public zone (CR 602.2b, 608.2h).
fn awaits_paid(
    r @ (slots, choices, _, n): Rows<'_>,
    s: &gx_state::store::d01_store_identity_zones::Slot,
    src: ObjRef,
) -> bool {
    may_await_paid(r, s, src.to_u32())
        && !gx_state::mutant::on("paid-object-lki-dropped")
        && gx_state::event::stack_word::run(s.choice_at)
            .and_then(|(first, _)| choices.get(first).copied())
            == Some(src.to_u32())
        && gx_state::store::resolve(slots, src)
            .and_then(|i| slots.get(usize::from(i)))
            .is_some_and(|x| zone::kind(x.zone, n).is_public())
}

/// The store rows an ability's holders are read from: the slots, the choice pool, the
/// `Lki` rows and the seat count.
type Rows<'a> = (
    &'a [gx_state::store::d01_store_identity_zones::Slot],
    &'a [u32],
    &'a [gx_state::store::d01_store_identity_zones::Lki],
    usize,
);

/// Whether stack ability `s` awaits LKI for `src` as its source's host (CR 301.5, 303.4,
/// 608.2h): the source is attached to `src` now, or was as it left the battlefield. An
/// activated ability with a choice word keeps the row for the object its cost may name
/// ([`awaits_paid`]), and a triggered one with a departed subject has no room for a second.
fn awaits_host(
    (slots, _, lki, _): Rows<'_>,
    s: &gx_state::store::d01_store_identity_zones::Slot,
    src: u32,
) -> bool {
    let room = match (ability_host_row(s), s.cast_flags & push_ability::ACTIVATED) {
        (Some(row), _) => {
            (lki.get(row)).is_some_and(|l| emit::image_renewed(slots, l, ObjRef::from_u32(src)))
        }
        (None, 0) => s.pile == 0 && s.cast_x == 0,
        _ => s.pile == 0 && s.choice_at == 0,
    };
    src != 0
        && s.stack_source != 0
        && room
        && gx_state::event::emit::ability_source_host(slots, lki, s) == src
}

/// Whose departures stack ability `s` awaits among `src`'s, as `SourceLki` cause bits: the
/// source's own row, the named object's, then the host's (CR 113.7a, 602.2b, 608.2h).
fn awaited(
    r: Rows<'_>,
    s: &gx_state::store::d01_store_identity_zones::Slot,
    src: u32,
) -> [Option<u8>; 3] {
    let paid = awaits_paid(r, s, ObjRef::from_u32(src));
    [
        awaits_lki(r, s, src).then_some(0),
        paid.then_some(source_lki_cause::PAID),
        awaits_host(r, s, src).then_some(source_lki_cause::HOST),
    ]
}

/// Whether any stack ability or live pending trigger names a source that a
/// `ZoneMove` in `rows` is about to move and does not yet hold source LKI, or
/// the batch moves or pops a target of the resolving object (CR 113.7a, 608.2h).
#[inline]
pub(super) fn watching<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], batch: u16) -> bool {
    let mut has_move = false;
    let mut has_pop = false;
    let mut gone = false;
    // One read of the kind: this runs for every batch.
    for ev in rows {
        match kind_of(ev.kind) {
            Some(K::ZoneMove) if is_object_move(ev) => {
                has_move = true;
                break;
            }
            Some(K::PopStack) if ev.a != 0 => {
                has_pop = true;
                gone |= group::counters_ability(ev);
            }
            Some(K::PhaseOut) => gone |= group::phases_out(ev),
            Some(K::PushSpell) => gone |= group::casts(ev),
            _ => {}
        }
    }
    if (has_move || gone) && source_watching(g, rows) {
        return true;
    }
    if has_move && g.regions().set_captures(batch) {
        return true;
    }
    if has_move || has_pop {
        return target_watching(g, rows);
    }
    false
}

/// [`watching`]'s source and event-group half: a stack ability or live pending
/// trigger whose source or live event-group member is moved, cast, phased out or countered by the batch.
fn source_watching<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let r = g.regions();
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let pending_any = has_pending(r.pending.len(), r.pending_free);
    if stack.is_empty() && !pending_any {
        return false;
    }
    let mut stack_has_ability = false;
    let mut stack_has_group = false;
    let mut stack_has_spell = false;
    for &slot in stack {
        let Some(s) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        if s.stack_source == 0 {
            stack_has_spell = true;
            if s.choice_at != 0 {
                stack_has_ability = true;
            }
            continue;
        }
        stack_has_ability = true;
        if s.choice_at != 0 {
            stack_has_group = true;
        }
    }
    if stack_has_spell && paid_hand_watching(&r, rows) {
        return true;
    }
    if (stack_has_ability || pending_any)
        && rows.iter().any(|ev| {
            departs(ev)
                && ((stack_has_ability && stack_awaits(&r, stack, ev.a))
                    || (pending_any && pending_awaiting(&r, ev.a).next().is_some()))
        })
    {
        return true;
    }
    (stack_has_group || pending_any) && group::group_watching(&r, stack, pending_any, rows)
}

/// Appends one row for every stack ability awaiting LKI for moving object
/// `src`, all naming one image of it. [`ReplError::Staging`]: `st` has no room for them all, and the caller
/// captures the source again on its own ([`rest`]).
fn record_for(
    r: Rows<'_>,
    stack: &[u16],
    src: u32,
    image: PendingImage,
    st: &mut StackStage,
) -> Result<(), ReplError> {
    let StackStage {
        images,
        ni,
        rows: snaps,
        n,
    } = st;
    let mut at = None;
    for &ab_slot in stack {
        let Some(ab) = r.0.get(usize::from(ab_slot)) else {
            continue;
        };
        let stack_obj = ObjRef {
            slot: ab_slot,
            incarnation: ab.incarnation,
        }
        .to_u32();
        for of in awaited(r, ab, src).into_iter().flatten() {
            if snaps
                .get(..*n)
                .is_some_and(|s| s.iter().any(|x| x.stack_obj == stack_obj && x.of == of))
            {
                continue;
            }
            let idx = match at {
                Some(i) => i,
                None => {
                    *images.get_mut(*ni).ok_or(ReplError::Staging)? = image;
                    *ni += 1;
                    *ni - 1
                }
            };
            at = Some(idx);
            let dst = snaps.get_mut(*n).ok_or(ReplError::Staging)?;
            *dst = Snap {
                stack_obj,
                image: idx as u8,
                of,
            };
            *n += 1;
        }
    }
    Ok(())
}

/// Resolved pre-batch `attached` host of `slot` (or player host), else `ObjRef::NONE`.
fn live_host(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    slot: &gx_state::store::d01_store_identity_zones::Slot,
) -> u32 {
    let a = slot.attached;
    let ok = gx_state::event::emit::host_seat(a).is_some()
        || (a != 0 && gx_state::store::resolve(slots, ObjRef::from_u32(a)).is_some());
    if ok { a } else { ObjRef::NONE.to_u32() }
}

/// The object that `ev` takes away, as it is before the batch; its controller only when `ctl` is asked
/// for.
fn packed<'a, B: ?Sized>(
    r: &'a emit::Regions<'_, B>,
    (v, prog, piles): Read<'a>,
    ev: &Event,
    ctl: bool,
) -> Option<target::Packed<'a>> {
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))?;
    let at = usize::from(si);
    let slot = r.slots.get(at)?;
    let holder = if ctl {
        chars::get(v, at).map_or(slot.controller(), |ch| ch.controller())
    } else {
        0
    };
    Some(target::Packed {
        si,
        slot,
        raw: v.chars.get(ChEntry::SIZE * at..ChEntry::SIZE * (at + 1))?,
        host: live_host(r.slots, slot),
        ctl: holder,
        kept: kept_word(r, (v, prog, piles), (at, slot, holder)),
        facts: r.facts.get(at).copied().unwrap_or(0),
    })
}

/// The staged image of the object `ev` moves, with its facts word, as it is before the batch, and
/// whether it has such a word (CR 608.2h); the words `with_snapshots` stages for the same move.
pub(super) fn departing<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    (d, prog): (&D, &dyn Program),
    ev: &Event,
) -> Option<(pending::LkiWords, bool)> {
    let v = d.view();
    let (r, (piles, _)) = g.regions_piles();
    let p = packed(&r, (&v, prog, piles), ev, true)?;
    Some(pack_pending_lki(ev, &p))
}

/// Captures pre-batch `ChEntry` and `Lki` snapshots for every stack ability,
/// live pending trigger, live event-group member, and resolving target whose
/// object is moved by `rows`, then invokes `f` with the collected slices. Kept
/// `#[cold]` and `#[inline(never)]` so the normal path pays zero stack space.
#[cold]
#[inline(never)]
pub(super) fn snapshots<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    f: impl FnOnce(&mut G, &mut G::Derived, &mut PullCx<'_>, Snaps<'_>) -> Result<(), ActError>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if g.regions().set_captures(batch) {
        return with_snapshots::<MAX_SET_SNAPS, G>(g, d, pcx, rows, f);
    }
    with_snapshots::<0, G>(g, d, pcx, rows, f)
}

/// [`snapshots`] with room for `N` images of the collecting set: none unless the batch
/// is that set's, so no other batch pays for them.
#[inline(never)]
fn with_snapshots<const N: usize, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    f: impl FnOnce(&mut G, &mut G::Derived, &mut PullCx<'_>, Snaps<'_>) -> Result<(), ActError>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let mut stack_stage = StackStage::NEW;
    let mut pending_stage = PendingStage::NEW;
    let (mut group_snaps, mut gn) = ([GroupSnap::ZERO; MAX_GROUP_SNAPS], 0usize);
    let (mut more, mut more_sources) = (false, false);
    let (mut target_snaps, mut tn) = ([TargetSnap::ZERO; MAX_TARGETS], 0usize);
    let (mut paid_hand, mut phn) = ([(0u32, 0u16); MAX_PAID_HAND], 0usize);
    let mut set = SetStage::<N>::new();
    let tail = target::target_tail(g);
    {
        let v = d.view();
        let (r, (piles, _)) = g.regions_piles();
        let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        let pending_any = has_pending(r.pending.len(), r.pending_free);
        let group_any = group::has_any_group(&r, stack, pending_any);
        let capture_ctl = pending_any || tail.is_some() || group_any || !stack.is_empty() || set.on;
        for ev in rows {
            record_paid_hand(&r, (&v, pcx.prog), ev, &mut paid_hand, &mut phn);
            let leaves = departs(ev);
            let member = group_any && group::departs(ev);
            if !leaves && !member && !(tail.is_some() && is_target_departure(ev)) {
                continue;
            }
            let Some(packed) = packed(&r, (&v, pcx.prog, piles), ev, capture_ctl) else {
                continue;
            };
            if leaves {
                let (stacked, pending) = (&mut stack_stage, &mut pending_stage);
                more_sources |= rest::record_source(
                    &r,
                    stack,
                    pending_any,
                    pcx.prog,
                    (ev, &packed),
                    stacked,
                    pending,
                )
                .is_err();
            }
            if member {
                more |= !group::record_group(
                    &r,
                    stack,
                    (pending_any, pcx.prog, &v, None),
                    ev,
                    &packed,
                    &mut group_snaps,
                    &mut gn,
                );
            }
            if group::phases_out(ev) || group::casts(ev) {
                // It leaves no zone, or nothing resolves: neither the set nor the targets are told.
                continue;
            }
            set.record(ev, &packed)?;
            if let Some(t) = tail.as_ref() {
                target::record(ev, packed, t, &mut target_snaps, &mut tn);
            }
        }
    }
    let (stack, stack_images) = stack_stage.view();
    let collected = Snaps {
        stack,
        stack_images,
        pending: pending_stage.view(),
        groups: group_snaps.get(..gn).unwrap_or(&[]),
        more,
        more_sources,
        target_obj: tail.as_ref().map_or(0, |t| t.obj()),
        targets: target_snaps.get(..tn).unwrap_or(&[]),
        set: set.view(),
        paid_hand: paid_hand.get(..phn).unwrap_or(&[]),
    };
    f(g, d, pcx, collected)
}

/// Maximum stack spells linked to leaving hand cards updated in one batch.
const MAX_PAID_HAND: usize = 16;

/// Whether a zone holds objects that a spell may have had shown or chosen and read the power of (CR 701.4a).
fn holds_shown(z: u8, n: usize) -> bool {
    // Engine point (CR 608.2h): wrong, a permanent that leaves keeps the power it had as it was chosen.
    let field =
        z == zone::battlefield(n) && !gx_state::mutant::on("chosen-creature-keeps-cast-power");
    field || z == zone::exile(n) || zone::kind(z, n) == zone::ZoneKind::Hand
}

/// Whether any leaving or cast card or permanent in `rows` is linked to a live stack spell via `PAID_OBJECT`
/// (CR 608.2h: its power must be captured immediately before it leaves the hand).
fn paid_hand_watching<B: ?Sized>(r: &emit::Regions<'_, B>, rows: &[Event]) -> bool {
    let stack = zone::stack(r.n);
    rows.iter().any(|ev| {
        if !(departs(ev) || group::casts(ev)) {
            return false;
        }
        let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a)) else {
            return false;
        };
        if r.slots
            .get(usize::from(si))
            .is_none_or(|s| !holds_shown(s.zone, r.n))
        {
            return false;
        }
        let t = crate::marks::link::tag(ev.a);
        crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
            r.links.get(i).is_some_and(|l| {
                l.link == crate::marks::link::PAID_OBJECT
                    && l.value == t
                    && gx_state::store::resolve(r.slots, ObjRef::from_u32(l.owner))
                        .and_then(|oi| r.slots.get(usize::from(oi)))
                        .is_some_and(|s| s.zone == stack && s.stack_source == 0)
            })
        })
    })
}

/// Records `(spell_obj, x_word(power))` for every live stack spell that reads the power of what it had
/// shown or chosen ([`gx_prog::casting::Casting::power_of_shown`]), if that is `ev.a`, which is about to
/// leave its zone or to phase out (CR 608.2h, 702.26b).
fn record_paid_hand<B: ?Sized>(
    r: &emit::Regions<'_, B>,
    (v, prog): (&gx_view::derive::View<'_>, &dyn Program),
    ev: &Event,
    out: &mut [(u32, u16); MAX_PAID_HAND],
    n: &mut usize,
) {
    if !(departs(ev) || group::casts(ev)) {
        return;
    }
    let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a)) else {
        return;
    };
    let si = usize::from(si);
    if r.slots.get(si).is_none_or(|s| !holds_shown(s.zone, r.n)) {
        return;
    }
    let stack = zone::stack(r.n);
    let t = crate::marks::link::tag(ev.a);
    let mut power_x = None;
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        let Some(l) = r.links.get(i) else { continue };
        if l.link != crate::marks::link::PAID_OBJECT || l.value != t {
            continue;
        }
        let Some(sp) = gx_state::store::resolve(r.slots, ObjRef::from_u32(l.owner))
            .and_then(|oi| r.slots.get(usize::from(oi)))
            .filter(|s| s.zone == stack && s.stack_source == 0)
        else {
            continue;
        };
        let needs = (prog.casting(sp.card, sp.face).iter()).any(|c| c.power_of_shown().is_some());
        if !needs {
            continue;
        }
        let x = *power_x.get_or_insert_with(|| {
            let p = chars::power(v, si).unwrap_or(0);
            crate::control::cast::paid_cost::x_word(p)
        });
        if let Some(dst) = out.get_mut(*n) {
            *dst = (l.owner, x);
            *n += 1;
        }
    }
}

fn stack_awaits<B: ?Sized>(
    r: &gx_state::event::emit::Regions<'_, B>,
    stack: &[u16],
    a: u32,
) -> bool {
    let rows = (&*r.slots, &*r.choices, &*r.lki, r.n);
    stack.iter().any(|&slot| {
        r.slots
            .get(usize::from(slot))
            .is_some_and(|s| awaited(rows, s, a).iter().any(Option::is_some))
    })
}

/// Emits the `SourceLki`, `PendingLki`, `GroupLki` and `TargetLki` events for
/// `snaps` inside the batch's undo guard, before the batch's `ZoneMove` rows
/// run.
#[cold]
#[inline(never)]
pub(super) fn emit_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    snaps: &Snaps<'_>,
    (rows, prog, batch): (&[Event], &dyn gx_view::ce::part::Program, u16),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let asks = Asks::of(prog);
    rest::emit_stack::<J, L, G>(g, d, log, (snaps.stack, snaps.stack_images), (asks, batch))?;
    emit_pending_snaps::<J, L, G>(g, d, log, snaps.pending, (asks, batch))?;
    if snaps.more_sources {
        rest::emit_sources::<J, L, G>(g, d, log, rows, (prog, batch))?;
    }
    if snaps.more {
        group::emit_rest::<J, L, G>(g, d, log, rows, (prog, batch))?;
    } else {
        group::emit_group_snaps::<J, L, G>(g, d, log, snaps.groups, (batch, None))?;
    }
    target::emit_target_snaps::<J, L, G>(g, d, log, snaps.target_obj, snaps.targets, batch)?;
    emit_set_snaps::<J, L, G>(g, d, log, snaps.set, batch)?;
    // Engine point (CR 608.2h): wrong, a revealed card that leaves the hand after its power
    // changed keeps the cast-time power instead of the power it had immediately before leaving.
    if !gx_state::mutant::on("shown-card-lki-uses-cast-power") {
        for &(spell, x) in snaps.paid_hand {
            let ev = Event::new(K::StackWord, batch)
                .with_a(spell)
                .with_b(u32::from(x))
                .with_c(gx_state::event::stack_word::c(
                    gx_state::event::stack_word::X,
                    0,
                    1,
                ));
            emit::emit::<J, L, G>(g, d, log, &ev, &[])
                .map_err(|err| ActError::Emit { row: 0, err })?;
        }
    }
    Ok(())
}
