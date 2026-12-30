//! `gx-core::act::lki::read`: read-side LKI lookups for departed ability
//! sources, event-group members, targets of the resolving object, and pre-batch
//! attachment hosts (CR 113.7a, 400.7, 603.10a, 603.10c, 608.2h, 702.2e,
//! 702.15c, 702.26b, 702.33d).
//!
//! Design: [08 "LKI"](../../../../docs/hld/08-triggers.md) and
//! [04 "Data"](../../../../docs/hld/04-control-stack.md).

use gx_state::event::emit::{
    NO_LKI, RESOLVE_KIND, RESOLVE_OBJ, SpellImage, ability_host_row, frame, phased_image,
};
use gx_state::event::{EmitStore, push_ability, stack_word};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::chars;

use super::target;

/// Whether `row` in `lki` is currently free (or out of range of `lki_free`).
#[inline]
pub(crate) fn lki_is_free(lki_free: &[u32], row: usize) -> bool {
    lki_free
        .get(row / 32)
        .is_none_or(|w| w & (1 << (row % 32)) != 0)
}

/// The last-known characteristics of departed source `src` held by stack
/// ability slot `si` (CR 113.7a, 608.2h): the `Lki` row its
/// `cast_flags & LKI_MASK` names, whichever way the source left and whether
/// the ability was activated or triggered (D17).
pub(crate) fn ability_source_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    si: usize,
    src: u32,
) -> Option<ChEntry> {
    let l = stack_source_lki_row(g, si, src)?;
    Some(chars::from_bytes(&l.chars_copy))
}

/// Last-known characteristics of departed event-group member `src` held by
/// stack ability slot `si` (CR 603.10a, 608.2h, 702.15c, 702.2e), or of the event's other object or the
/// giver, which stand behind the members.
#[cold]
#[inline(never)]
fn top_group_lki<G: EmitStore + ?Sized>(g: &mut G, si: usize, src: u32) -> Option<ChEntry> {
    let l = whole_group_row(g, si, src)?;
    Some(chars::from_bytes(&l.chars_copy))
}

/// The row that the run of stack ability `si`'s event keeps of `obj`, a member of its group or not.
fn whole_group_row<G: EmitStore + ?Sized>(g: &mut G, si: usize, obj: u32) -> Option<Lki> {
    let r = g.regions();
    // Engine point (CR 608.2h): wrong, nothing is known of what stands behind the members.
    let (at, has_lki) = match gx_state::mutant::on("gone-event-other-unknown") {
        true => gx_state::event::emit::ability_group(r.slots, r.choices, si)?,
        false => gx_state::event::emit::ability_group_whole(r.slots, r.choices, si)?,
    };
    group_lki_row(g, at, obj).filter(|_| has_lki)
}

/// What the object or ability that resolves keeps of `obj`, which left before: its row and its facts word
/// (CR 113.7a, 608.2h). `None` when nothing kept it.
#[cold]
#[inline(never)]
pub(crate) fn held_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<(Lki, u64)> {
    let top = resolving_stack_slot(g)?;
    let l = top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .or_else(|| whole_group_row(g, top, obj))
        .or_else(|| target::held_target_lki(g, obj))?;
    let facts = gx_state::event::emit::lki_row_facts(&l, g.regions().lki_spill);
    Some((l, facts.unwrap_or(0)))
}

/// The event group (`stack_word` position) the resolving triggered ability holds, if any
/// (CR 603.2, 608.2h).
pub(crate) fn resolving_group<G: EmitStore + ?Sized>(g: &mut G) -> Option<u16> {
    let top = resolving_stack_slot(g)?;
    let r = g.regions();
    gx_state::event::emit::ability_group(r.slots, r.choices, top).map(|(at, _)| at)
}

/// Stack slot of the currently resolving object: walks the control frame stack
/// from top down for the innermost `Resolve` frame, resolves its
/// `FrameResolve.obj` and verifies it is still on the stack (CR 608.2g: a
/// spell cast during resolution sits above it at `stack.first()`). Falls back
/// to `stack.first()` only when no `Resolve` frame exists on the control stack.
fn resolving_stack_slot<G: EmitStore + ?Sized>(g: &mut G) -> Option<usize> {
    resolving_slot(g, true)
}

/// [`resolving_stack_slot`], with the `stack.first()` fallback when `fallback`.
pub(in crate::act) fn resolving_slot<G: EmitStore + ?Sized>(
    g: &mut G,
    fallback: bool,
) -> Option<usize> {
    let r = g.regions();
    let stack = zone::stack(r.n);
    let used = r.control.used as usize;
    if r.control.depth > 0 && used <= r.frames.len() {
        let mut at = r.control.top as usize;
        for _ in 0..r.control.depth {
            let h = r.frames.get(at..at + frame::HEADER)?;
            let size = u16::from_le_bytes([*h.get(frame::SIZE)?, *h.get(frame::SIZE + 1)?]);
            let below = u16::from_le_bytes([*h.get(frame::BELOW)?, *h.get(frame::BELOW + 1)?]);
            if *h.first()? == RESOLVE_KIND {
                if (size as usize) < FrameResolve::SIZE {
                    return None;
                }
                let obj = u32::from_le_bytes(
                    r.frames
                        .get(at + RESOLVE_OBJ..at + RESOLVE_OBJ + 4)?
                        .try_into()
                        .ok()?,
                );
                let si = usize::from(gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))?);
                return r
                    .slots
                    .get(si)
                    .is_some_and(|s| s.zone == stack)
                    .then_some(si);
            }
            if below == frame::NONE_BELOW {
                break;
            }
            at = below as usize;
        }
    }
    if !fallback {
        return None;
    }
    zone::segment(r.order, r.zones, r.index, stack)
        .first()
        .copied()
        .map(usize::from)
}

/// The characteristics of departed source `src` as the resolving stack
/// object holds them (CR 113.7a, 603.10a, 608.2g, 608.2h, 702.15c, 702.2e),
/// either as the ability's own source or as a departed member of its event
/// group. Runs only when `src` no longer resolves: locates the resolving
/// object via [`resolving_stack_slot`] and reads the `Lki` row it holds,
/// falling back to its held event group on a miss.
pub(crate) fn held_source_lki<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<ChEntry> {
    if src == 0 {
        return None;
    }
    let top = resolving_stack_slot(g)?;
    ability_source_lki(g, top, src).or_else(|| top_group_lki(g, top, src))
}

/// Finds the held `Lki` row of `obj` directly from its stored LKI row index
/// inside event group `group_at` (CR 603.10a, 608.2h, 400.7).
pub(crate) fn group_lki_row<G: EmitStore + ?Sized>(
    g: &mut G,
    group_at: u16,
    obj: u32,
) -> Option<Lki> {
    let (first, count) = stack_word::run(group_at)?;
    let r = g.regions();
    for &t in r.targets.get(first..first + count)? {
        if t.incarnation != 0 {
            continue;
        }
        let row = usize::from(t.slot);
        if !lki_is_free(r.lki_free, row)
            && let Some(&l) = r.lki.get(row).filter(|l| l.old == obj)
        {
            return Some(l);
        }
    }
    None
}

/// Whether the object in slot `si` is read as it was when it phased out, where that is known (CR 702.26b).
#[inline]
fn is_out(slots: &[Slot], si: usize) -> bool {
    // Engine point (CR 702.26d; wrong): once it phased out, it stays what it was.
    (slots.get(si)).is_some_and(|s| s.status & zone::status::PHASED_OUT != 0)
        || gx_state::mutant::on("phased-in-member-is-the-old-one")
}

/// Row `row` that an ability holds, when it is in use and tells how its object last was. The image of an object
/// that phased out does not once that has phased in: it is the same object still (CR 702.26d).
fn row_at<G: EmitStore + ?Sized>(g: &mut G, row: usize) -> Option<Lki> {
    let r = g.regions();
    let l = r.lki.get(row).filter(|_| !lki_is_free(r.lki_free, row))?;
    let back = phased_image(l)
        && gx_state::store::resolve(r.slots, ObjRef::from_u32(l.old))
            .is_some_and(|si| !is_out(r.slots, usize::from(si)));
    (!back).then_some(*l)
}

/// The slot in which the resolving ability reads object `obj` as it is now. `None` for one that is gone, and
/// for a permanent that is phased out while the ability holds how it was, as its own source, what its cost
/// named, its source's host or a member of the event group at `group`: the readers then take what was last
/// known ([`held_lki`]; CR 608.2h, 702.26b).
#[inline]
pub(crate) fn here<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<usize> {
    source_here(g, (group, 0), obj)
}

/// [`here`] for the source `obj` of the ability `q`, which may wait on the stack or be about to be put there; 0
/// for the resolving ability's readers.
#[inline]
pub(crate) fn source_here<G: EmitStore + ?Sized>(
    g: &mut G,
    (group, q): (Option<u16>, u32),
    obj: u32,
) -> Option<usize> {
    let r = g.regions();
    let si = usize::from(gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))?);
    (!is_out(r.slots, si) || !held_from_phasing(g, (group, q), obj)).then_some(si)
}

/// Whether an ability that [`source_here`] is asked for holds `obj` as it phased out.
#[cold]
#[inline(never)]
fn held_from_phasing<G: EmitStore + ?Sized>(
    g: &mut G,
    (group, q): (Option<u16>, u32),
    obj: u32,
) -> bool {
    if group.is_some_and(|at| group_lki_row(g, at, obj).is_some()) {
        return true;
    }
    let own = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(q))
        .and_then(|si| stack_source_lki_row(g, usize::from(si), obj));
    own.or_else(|| top_source_lki_row(g, obj))
        .or_else(|| top_subject_lki_row(g, obj))
        .or_else(|| top_host_lki_row(g, obj))
        .or_else(|| (q != 0).then(|| pending_source_lki_row(g, obj)).flatten())
        .is_some_and(|l| phased_image(&l))
}

/// The LKI row, and whether its spell had targets, that event group
/// `group_at` holds for departed spell `obj`, when the row kept the spell's
/// image (CR 608.2h, 707.10; `SPELL` entries). None for a row without one.
pub(crate) fn held_spell_row<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<(usize, bool)> {
    held_spell(g, group, obj).map(|(row, img)| (row, !img.targets().is_empty()))
}

/// [`held_spell_row`]'s row and the image it keeps: a member of the event group, or the event's other object,
/// the ability that was activated or that targets, which is no member of it (CR 603.2).
pub(crate) fn held_spell<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<(usize, SpellImage)> {
    let on = resolving_stack_slot(g);
    let r = g.regions();
    let (first, count) = group.and_then(stack_word::run).unwrap_or((0, 0));
    let other = on.and_then(|si| gx_state::event::emit::ability_other(r.slots, r.choices, si));
    let members = r.targets.get(first..first + count)?;
    for &t in members.iter().chain(other.and_then(|at| r.targets.get(at))) {
        if t.incarnation != 0 {
            continue;
        }
        let row = usize::from(t.slot);
        if !lki_is_free(r.lki_free, row)
            && let Some(l) = r.lki.get(row).filter(|l| l.old == obj)
            && let Some(img) = gx_state::event::emit::lki_row_spell(l, r.lki_spill)
        {
            return Some((row, img));
        }
    }
    None
}

/// The X of departed spell `obj` as the resolving ability's event group holds it (CR 107.3,
/// 608.2h); `None` when no image of it is held.
#[cold]
#[inline(never)]
pub(crate) fn held_spell_x<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<i16> {
    let group = resolving_group(g);
    let (_, img) = held_spell(g, group, obj)?;
    Some(i16::try_from(img.cast_x).unwrap_or(i16::MAX))
}

/// Last-known characteristics of a departed ability source, delayed named
/// subject, or event-group member (CR 113.7a, 603.10a, 603.10c, 608.2h), or of
/// a target of the resolving object (CR 608.2h, 400.7): the resolving frame's
/// LKI tail answers last.
pub(crate) fn held_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<ChEntry> {
    if obj == 0 {
        return None;
    }
    held_source_lki(g, obj)
        .or_else(|| {
            let l = top_subject_lki_row(g, obj).or_else(|| top_host_lki_row(g, obj))?;
            Some(chars::from_bytes(&l.chars_copy))
        })
        .or_else(|| {
            let l = group_lki_row(g, group?, obj)?;
            Some(chars::from_bytes(&l.chars_copy))
        })
        .or_else(|| {
            let l = target::held_target_lki(g, obj)?;
            Some(chars::from_bytes(&l.chars_copy))
        })
        .or_else(|| about_row(g, obj).map(|l| chars::from_bytes(&l.chars_copy)))
}

/// The row of the departed object `obj` that the text is about which is followed in place of its event or
/// behind its damage (CR 608.2h, 614.6, 615.5).
#[cold]
#[inline(never)]
pub(crate) fn about_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<Lki> {
    let about = crate::control::replace::replaced(g)? == obj;
    about.then(|| gone_row(g, obj)).flatten()
}

/// The permanent `obj` as it last existed, while anything on the stack or waiting refers to it: whose keyword action
/// an effect takes the place of, and who controlled it (CR 608.2h, 701.44c).
#[cold]
#[inline(never)]
pub(crate) fn gone<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<ChEntry> {
    gone_row(g, obj).map(|l| chars::from_bytes(&l.chars_copy))
}

/// The row of [`gone`].
fn gone_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<Lki> {
    // Engine point (CR 701.44c): wrong, what left is nobody's.
    if gx_state::mutant::on("gone-permanent-acts-for-nobody") {
        return None;
    }
    let r = g.regions();
    let free = r.lki_free;
    let row = r.lki.iter().enumerate();
    row.filter(|(k, l)| l.old == obj && !gx_state::zone::bit(free, *k))
        .map(|(_, l)| *l)
        .next()
}

/// Owner of a departed ability source, delayed named subject, or event-group
/// member from its held `Lki` row, or of a target of the resolving object from
/// the frame's LKI tail (CR 603.10a, 603.10c, 608.2h).
pub(crate) fn held_lki_owner<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u32> {
    if obj == 0 {
        return None;
    }
    if let Some(l) = top_source_lki_row(g, obj).or_else(|| top_subject_lki_row(g, obj)) {
        return Some(u32::from(l.owner()));
    }
    if top_host_lki_row(g, obj).is_some() {
        return departed_host_owner(g);
    }
    if let Some(l) = group.and_then(|at| group_lki_row(g, at, obj)) {
        return Some(u32::from(l.owner()));
    }
    let l = target::held_target_lki(g, obj)?;
    Some(u32::from(l.owner()))
}

/// Kick bits (`cast_flags & kick::MASK`) of a departed ability source, delayed
/// named subject, or event-group member from its held LKI copy (CR 702.33d,
/// 608.2h).
pub(crate) fn held_lki_kicks<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u16> {
    held_lki(g, group, obj).map(|e| e.changed & gx_prog::casting::kick::MASK)
}

/// Triggered or activated stack ability `si`'s held `Lki` row for departed
/// source `src` (`cast_flags & LKI_MASK`, D17; CR 113.7a, 608.2g, 608.2h).
fn stack_source_lki_row<G: EmitStore + ?Sized>(g: &mut G, si: usize, src: u32) -> Option<Lki> {
    use push_ability::LKI_MASK;
    if src == 0 {
        return None;
    }
    let r = g.regions();
    let obj = r.slots.get(si)?;
    if obj.stack_source != src {
        return None;
    }
    let row = usize::from((obj.cast_flags & LKI_MASK).checked_sub(1)?);
    row_at(g, row).filter(|l| l.old == src)
}

/// Resolving triggered ability's held `Lki` row for departed source `src`
/// (`cast_flags & LKI_MASK`, D17; CR 113.7a, 608.2g, 608.2h).
pub(crate) fn top_source_lki_row<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<Lki> {
    let top = resolving_stack_slot(g)?;
    stack_source_lki_row(g, top, src)
}

/// Pending trigger's held `Lki` row for departed source `src` before
/// `TriggerPut` moves it onto a stack object (CR 603.3d, 400.7e).
fn pending_source_lki_row<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<Lki> {
    for i in 0..g.regions().pending.len() {
        let r = g.regions();
        let Some(p) = r.pending.get(i).filter(|p| {
            !lki_is_free(r.pending_free, i) && p.source == src && p.source_lki != NO_LKI
        }) else {
            continue;
        };
        let row = usize::from(p.source_lki);
        if let Some(l) = row_at(g, row).filter(|l| l.old == src) {
            return Some(l);
        }
    }
    None
}

/// The characteristics of departed source `src` as its pending trigger holds
/// them, before `TriggerPut` gives the ability a stack object (CR 603.3d,
/// 603.10a, 608.2h): the last known information a target test of the ability
/// reads, as "this creature's power" of a creature that died.
pub(crate) fn pending_source_lki<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<ChEntry> {
    let l = pending_source_lki_row(g, src)?;
    Some(chars::from_bytes(&l.chars_copy))
}

/// The public-zone `new_ref` of `Lki` row `l` when `l.to` is public and that
/// exact incarnation is still live and phased in in `l.to` (CR 400.2, 400.7,
/// 400.7e, 702.26b, 704.5d); `0` otherwise.
fn public_new_ref<G: EmitStore + ?Sized>(g: &mut G, l: &Lki) -> u32 {
    let r = g.regions();
    if !zone::kind(l.to, r.n).is_public() || l.new_ref == 0 {
        return 0;
    }
    let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(l.new_ref)) else {
        return 0;
    };
    let ok = r
        .slots
        .get(usize::from(si))
        .is_some_and(|s| s.zone == l.to && s.status & zone::status::PHASED_OUT == 0);
    if ok { l.new_ref } else { 0 }
}

/// `obj` itself when it is still live and phased in in a public zone (e.g. a
/// self-ETB trigger whose source has not moved again); `0` otherwise.
fn live_public_obj<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> u32 {
    let r = g.regions();
    let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj)) else {
        return 0;
    };
    let ok = r.slots.get(usize::from(si)).is_some_and(|s| {
        zone::kind(s.zone, r.n).is_public() && s.status & zone::status::PHASED_OUT == 0
    });
    if ok { obj } else { 0 }
}

/// Source card object reference (`FilterCx::source_card`) for target legality
/// or recheck of an ability with source `source` and stack object `q`
/// (CR 400.2, 400.7, 400.7e, 603.6, 704.5d).
#[cold]
#[inline(never)]
pub(crate) fn source_card_for_target<G: EmitStore + ?Sized>(g: &mut G, source: u32, q: u32) -> u32 {
    if source == 0 {
        return 0;
    }
    let stack_si = (q != 0 && q != source)
        .then(|| gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(q)))
        .flatten()
        .map(usize::from);
    if let Some(si) = stack_si {
        if let Some(l) = stack_source_lki_row(g, si, source) {
            return public_new_ref(g, &l);
        }
    } else if let Some(l) = pending_source_lki_row(g, source) {
        return public_new_ref(g, &l);
    }
    live_public_obj(g, source)
}

/// Resolves the top source LKI row for a resolving ability, applying the two
/// Aura LKI mutants once: `None` means no row (fall back to the live object),
/// `Some(None)` means a mutant hid the row, `Some(Some(l))` returns the row.
fn source_lki_found<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> Option<Option<Lki>> {
    let l = top_source_lki_row(g, source)?;
    if gx_state::mutant::on("aura-new-object-lost") {
        return Some(None);
    }
    // CR 400.7f broken: an Aura that left in the same event as its host
    // (its row still names the host) finds no new object.
    if l.attached != 0 && gx_state::mutant::on("aura-lost-with-host") {
        return Some(None);
    }
    Some(Some(l))
}

/// Source card object reference (`FilterCx::source_card`) for a filter
/// evaluated inside a resolving routine (CR 400.2, 400.7, 400.7e, 603.6,
/// 704.5d).
#[cold]
#[inline(never)]
pub(crate) fn source_card_for_resolving<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> u32 {
    if source == 0 {
        return 0;
    }
    match source_lki_found(g, source) {
        Some(Some(l)) => public_new_ref(g, &l),
        Some(None) => 0,
        None => live_public_obj(g, source),
    }
}

/// Whether `l` could have left a `marks::link::PILE_FIRST` row (CR 713.8c, 731.3c): it must have left
/// the battlefield to a public zone.
fn may_have_pile_other<G: EmitStore + ?Sized>(g: &mut G, l: &Lki) -> bool {
    let n = g.regions().n;
    l.new_ref != 0 && l.from == zone::battlefield(n) && zone::kind(l.to, n).is_public()
}

/// The live rows of `marks::link::PILE_FIRST`: the slot of the card each is on, and its row.
fn pile_rows<'a>(
    slots: &'a [Slot],
    links: &'a [LinkedAbilityRecord],
    free: &'a [u32],
) -> impl Iterator<Item = (usize, &'a LinkedAbilityRecord)> {
    (links.iter().enumerate())
        .filter(|(i, _)| !zone::bit(free, *i))
        .filter(|(_, rec)| rec.link == crate::marks::link::PILE_FIRST)
        .filter_map(|(_, rec)| {
            let si = gx_state::store::resolve(slots, ObjRef::from_u32(rec.owner))?;
            Some((usize::from(si), rec))
        })
}

/// The next card, by slot from `from` on, of the melded or merged permanent whose first card left with
/// the tag `first`, while that card is still live and phased in in zone `to` (CR 713.8c, 731.3c); a token
/// is no card and comes back nowhere (CR 111.8). `0` for none. Reads `marks::link::PILE_FIRST` rows,
/// written only as such a permanent leaves to a public zone.
#[cold]
#[inline(never)]
pub(crate) fn pile_other_in<G: EmitStore + ?Sized>(
    g: &mut G,
    first: u16,
    to: u8,
    from: usize,
) -> u32 {
    use zone::status::{PHASED_OUT, TOKEN};
    let r = g.regions();
    let here = |si: usize| {
        (r.slots.get(si)).is_some_and(|s| s.zone == to && s.status & (PHASED_OUT | TOKEN) == 0)
    };
    pile_rows(r.slots, r.links, r.links_free)
        .filter(|(si, rec)| rec.value == first && *si >= from && here(*si))
        .min_by_key(|(si, _)| *si)
        .map_or(0, |(_, rec)| rec.owner)
}

/// Whether the card in slot `si` is one that left the battlefield beside the first card of its permanent, to
/// a public zone: that permanent is one object that moved, this card none (CR 713.8e, 731.3).
#[cold]
#[inline(never)]
pub(crate) fn beside_first<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<u16> {
    let r = g.regions();
    pile_rows(r.slots, r.links, r.links_free)
        .find(|(at, _)| *at == si)
        .map(|(_, rec)| rec.value)
}

/// The card behind `card` among those its permanent left as (CR 731.3c), where both are; `card` may name
/// what a move staged in the same batch will make of it. `0` for none.
pub(crate) fn pile_next<G: EmitStore + ?Sized>(g: &mut G, card: u32) -> u32 {
    // Engine point (CR 731.3c): wrong, only two of the cards are found.
    if gx_state::mutant::on("merged-cards-found-two-at-most") {
        return 0;
    }
    let slot = usize::from(ObjRef::from_u32(card).slot);
    let r = g.regions();
    let Some(first) = (pile_rows(r.slots, r.links, r.links_free).find(|(si, _)| *si == slot))
        .map(|(_, rec)| rec.value)
    else {
        return 0;
    };
    let to = r.slots.get(slot).map_or(zone::NONE, |s| s.zone);
    pile_other_in(g, first, to, slot + 1)
}

/// The objects the resolving ability's source became in zone kind `want` (graveyard or exile;
/// CR 400.7, 400.7e, 713.8c): `(first, other)`, each `0` when gone or in another zone.
pub(crate) fn source_became_in<G: EmitStore + ?Sized>(
    g: &mut G,
    source: u32,
    want: zone::ZoneKind,
    need_other: bool,
) -> (u32, u32) {
    if source == 0 {
        return (0, 0);
    }
    match source_lki_found(g, source) {
        Some(None) => return (0, 0),
        Some(Some(l)) => {
            if zone::kind(l.to, g.regions().n) != want {
                return (0, 0);
            }
            let first = public_new_ref(g, &l);
            let other = if (need_other || first == 0) && may_have_pile_other(g, &l) {
                pile_other_in(g, crate::marks::link::tag(l.new_ref), l.to, 0)
            } else {
                0
            };
            return (first, other);
        }
        None => {}
    }
    let live = live_public_obj(g, source);
    if live == 0 {
        return (0, 0);
    }
    let r = g.regions();
    let si = usize::from(ObjRef::from_u32(live).slot);
    let ok = r
        .slots
        .get(si)
        .is_some_and(|s| zone::kind(s.zone, r.n) == want);
    (if ok { live } else { 0 }, 0)
}

/// The object(s) the resolving trigger's event subject became (CR 400.7, 400.7e,
/// 603.10a, 713.8c): `(first, other)`, where `first` is `new_ref` of its held subject row
/// while that exact incarnation is live in the public zone it moved to, and `other` is the
/// second card of a melded permanent when `need_other || first == 0`.
pub(crate) fn event_subject_became_pair<G: EmitStore + ?Sized>(
    g: &mut G,
    need_other: bool,
) -> (u32, u32) {
    // A batch with several subjects names no one of them.
    if let Some(si) = resolving_stack_slot(g) {
        let r = g.regions();
        let many = gx_state::event::emit::ability_group(r.slots, r.choices, si)
            .and_then(|(at, _)| crate::trigger::held::group_run(r.targets, at))
            .is_some_and(|(_, n)| n > 1);
        if many {
            return (0, 0);
        }
    }
    let Some(l) = resolving_subject_row(g) else {
        return (0, 0);
    };
    let first = public_new_ref(g, &l);
    let other = if (need_other || first == 0) && may_have_pile_other(g, &l) {
        pile_other_in(g, crate::marks::link::tag(l.new_ref), l.to, 0)
    } else {
        0
    };
    (first, other)
}

/// Resolving triggered ability's held subject `Lki` row (`cast_x`, D17; CR
/// 603.10a, 603.10c, 608.2g, 608.2h), used by delayed named triggers where
/// `TriggerPut` copies `p.subject_lki` into `cast_x`.
fn top_subject_lki_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<Lki> {
    if obj == 0 {
        return None;
    }
    resolving_subject_row(g).filter(|l| l.old == obj)
}

/// The held subject row of the resolving triggered ability, whichever object
/// it names; of an activated one, the row of the object its cost named
/// (`pile`; CR 602.2b, 608.2h).
fn resolving_subject_row<G: EmitStore + ?Sized>(g: &mut G) -> Option<Lki> {
    let top = resolving_stack_slot(g)?;
    subject_row(g, top)
}

/// The object the event subject of the triggered ability `q`, an `ObjRef` on the
/// stack, became (CR 400.7e), while its targets are chosen: as [`event_subject_became`].
pub(crate) fn event_became<G: EmitStore + ?Sized>(g: &mut G, q: u32) -> u32 {
    gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(q))
        .and_then(|si| subject_row(g, usize::from(si)))
        .map_or(0, |l| public_new_ref(g, &l))
}

/// The held subject row of the spell or ability in stack slot `si`.
fn subject_row<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<Lki> {
    use push_ability::{ACTIVATED, LKI_MASK};
    let r = g.regions();
    let s = r.slots.get(si)?;
    if ability_host_row(s).is_some() {
        return None;
    }
    let held = if s.stack_source == 0 || s.cast_flags & ACTIVATED != 0 {
        s.pile & LKI_MASK
    } else {
        s.cast_x
    };
    let row = usize::from(held.checked_sub(1)?);
    row_at(g, row)
}

/// The held host `Lki` row of the resolving ability (`SourceLki`, cause `HOST`;
/// CR 301.5, 303.4, 608.2h).
fn resolving_host_row<G: EmitStore + ?Sized>(g: &mut G) -> Option<Lki> {
    let top = resolving_stack_slot(g)?;
    let r = g.regions();
    let row = ability_host_row(r.slots.get(top)?)?;
    row_at(g, row)
}

/// Resolving ability's held host `Lki` row matching `obj` (CR 301.5, 303.4, 608.2h).
fn top_host_lki_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<Lki> {
    if obj == 0 {
        return None;
    }
    resolving_host_row(g).filter(|l| l.old == obj)
}

/// The last known characteristics of the object the resolving ability's source was
/// attached to, with that object, once it left the battlefield while the ability waited
/// (CR 301.5, 303.4, 608.2h): the ability's own row of it (`SourceLki`, cause `HOST`).
pub(crate) fn departed_host<G: EmitStore + ?Sized>(g: &mut G) -> Option<(u32, ChEntry)> {
    let l = resolving_host_row(g)?;
    Some((l.old, chars::from_bytes(&l.chars_copy)))
}

/// The owner of the object the resolving ability's source was attached to, once it left the
/// battlefield while the ability waited (CR 108.3, 608.2h): see [`departed_host`].
pub(crate) fn departed_host_owner<G: EmitStore + ?Sized>(g: &mut G) -> Option<u32> {
    // Engine point (CR 701.24c): wrong, a host that left has no owner.
    if gx_state::mutant::on("departed-host-owner-unread") {
        return None;
    }
    Some(u32::from(resolving_host_row(g)?.owner()))
}

/// The host word `host` when it resolves and is phased in now (CR 400.7,
/// 702.26b); `None` when it is gone or phased out.
fn resolve_phased_in_host<G: EmitStore + ?Sized>(g: &mut G, host: u32) -> Option<u32> {
    let r = g.regions();
    let ok = host != 0
        && gx_state::store::resolve(r.slots, ObjRef::from_u32(host))
            .and_then(|hi| r.slots.get(usize::from(hi)))
            .is_some_and(|s| s.status & zone::status::PHASED_OUT == 0);
    ok.then_some(host)
}

/// Last-known host (`Lki.attached`) of a departed ability source, event-group
/// member or target of the resolving object (CR 113.7a, 603.10c, 608.2h),
/// returned only when that host resolves and is phased in now (CR 400.7,
/// 702.26b).
#[cold]
#[inline(never)]
pub(crate) fn held_lki_host<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u32> {
    if obj == 0 {
        return None;
    }
    let host = top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .map(|l| l.attached)
        .or_else(|| {
            group
                .and_then(|at| group_lki_row(g, at, obj))
                .map(|l| l.attached)
        })
        .or_else(|| target::held_target_lki(g, obj).map(|l| l.attached))?;
    resolve_phased_in_host(g, host)
}

/// [`held_lki_host`], also returning the source's last-known host when that
/// host itself left while the ability waited and the resolving ability holds
/// its `Lki` row (`SourceLki`, cause `HOST`; CR 603.10a, 608.2h). Returns
/// `None` when the source had no host while the ability waited.
#[cold]
#[inline(never)]
pub(crate) fn held_lki_host_for<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
    prop: u8,
) -> Option<u32> {
    if let Some(live) = held_lki_host(g, group, obj) {
        return Some(live);
    }
    // Engine points (CR 608.2h): wrong, a host that also left is lost.
    if gx_state::mutant::on("departed-host-ref-lost") {
        return None;
    }
    if prop != gx_prog::filter::prop::HOST_LKI && departed_host_attached_lost() {
        return None;
    }
    let host = top_source_lki_row(g, obj)?.attached;
    // CR 608.2h, 704.5m: an Aura that followed its host was attached to nothing as it left; the
    // row the ability holds is of the host it had while the ability waited.
    // A copy of it (`HOST_LKI`) reads the source as it left alone: with no host then, no token is
    // made (CR 707.2).
    if host == 0 {
        // Engine point (CR 113.7a, 608.2h): wrong, an Aura that followed its host names none.
        if gx_state::mutant::on("departed-host-follower-names-none") {
            return None;
        }
        return (prop != gx_prog::filter::prop::HOST_LKI)
            .then(|| resolving_host_row(g).map(|l| l.old))
            .flatten();
    }
    top_host_lki_row(g, host).map(|_| host)
}

/// Engine point (CR 608.2h): wrong, a departed source's `prop::ATTACHED`, player
/// host or host-filter read loses a host that also left (or a departed Aura's
/// player host). Single site for `tools/static/mutant_points.py`.
#[inline]
pub(crate) fn departed_host_attached_lost() -> bool {
    gx_state::mutant::on("departed-host-attached-lost")
}

/// Source host for a filter's `FilterCx.attached` during resolution (CR 301.5,
/// 303.4, 608.2h): live attached link first, else held LKI (live host or player
/// host) when the source has already left.
pub(crate) fn attached_for_filter<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    source: u32,
) -> u32 {
    if source == 0 {
        return 0;
    }
    let slots = g.regions().slots;
    if let Some(si) = gx_state::store::resolve(slots, ObjRef::from_u32(source)) {
        return crate::trigger::attached_of_slot(slots, usize::from(si));
    }
    if departed_host_attached_lost() {
        return 0;
    }
    if let Some(h) = held_lki_host(g, group, source) {
        return h;
    }
    top_source_lki_row(g, source)
        .map(|l| l.attached)
        .filter(|&a| gx_state::event::emit::host_seat(a).is_some())
        .unwrap_or(0)
}

/// Pre-batch attached host held on the top stack ability's `Lki` row or its
/// event group's row, for a still-live source or group member `obj` (a
/// resolving `On::Unattached` trigger from `Unattach` or host-change `Attach`;
/// CR 603.10c, 608.2h). `None` when no row is held (caller reads live
/// `attached_of`), `Some(Some(host))` when the captured host still resolves
/// and is phased in, `Some(None)` when it is gone or phased out, so a
/// re-attached permanent never falls back to its new host.
#[cold]
#[inline(never)]
pub(crate) fn held_live_lki_host<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<Option<u32>> {
    if obj == 0 {
        return None;
    }
    let l = top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .or_else(|| group_lki_row(g, group?, obj))?;
    Some(resolve_phased_in_host(g, l.attached))
}

/// The facts word a departed ability source, delayed named subject, or
/// event-group member holds in its `Lki` row (D-ARCH1), in the order
/// [`held_lki`] reads the rows: its spill-pool entry of kind
/// `lki_spill_kind::FACTS` (`layouts/06-lki-spill.toml`).
pub(crate) fn held_lki_facts<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u64> {
    if obj == 0 {
        return None;
    }
    let l = top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .or_else(|| group.and_then(|at| group_lki_row(g, at, obj)))
        .or_else(|| target::held_target_lki(g, obj))?;
    let r = g.regions();
    gx_state::event::emit::lki_row_facts(&l, r.lki_spill)
}

/// What the departed source `src` of the resolving ability was attacking as it left (CR
/// 113.7a, 608.2h): a seat, or a planeswalker's or battle's `ObjRef` word. `None` when it
/// attacked nothing, or its row does not say.
pub(crate) fn held_lki_attacked<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> Option<u32> {
    let l = top_source_lki_row(g, src)?;
    gx_state::event::emit::lki_row_attacked(&l, g.regions().lki_spill)
}

/// What the departed object `obj` of the event group at `group` was attacking as it left (CR
/// 608.2h), as [`held_lki_attacked`] says it of a source.
pub(crate) fn group_lki_attacked<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<u32> {
    let l = group_lki_row(g, group?, obj)?;
    gx_state::event::emit::lki_row_attacked(&l, g.regions().lki_spill)
}

/// The count of counters of kind `id` a departed ability source, delayed named
/// subject, or event-group member had as it left (CR 122.2, 608.2h), in the
/// order [`held_lki`] reads the rows: the cells of its spill-pool entries of
/// kind `lki_spill_kind::COUNTERS` (`layouts/06-lki-spill.toml`). `None` when
/// no row is held for `obj`; `Some(0)` when the row holds no such counter.
pub(crate) fn held_lki_counters<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
    id: u8,
) -> Option<u32> {
    if obj == 0 {
        return None;
    }
    let l = held_counters_row(g, group, obj)?;
    let r = g.regions();
    Some(gx_state::event::emit::lki_row_counter(&l, r.lki_spill, id))
}

/// The row [`held_lki_counters`] and [`held_lki_cells`] read for the departed object `obj`.
fn held_counters_row<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<Lki> {
    top_source_lki_row(g, obj)
        .or_else(|| top_subject_lki_row(g, obj))
        .or_else(|| group.and_then(|at| group_lki_row(g, at, obj)))
}

/// The stickers the departed object `obj` had as it left, each the card id of its sheet and its number above it
/// (CR 123.4, 608.2h); from the row [`held_lki_counters`] reads, `None` when none is held.
pub(crate) fn held_lki_stickers<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<impl Iterator<Item = u32> + use<'_, G>> {
    let l = held_counters_row(g, group, obj).filter(|_| obj != 0)?;
    let spill: &[_] = g.regions().lki_spill;
    Some(gx_state::event::emit::lki_row_stickers(&l, spill))
}

/// The counters of every kind the departed object `obj` had as it left, one cell
/// (`kind 8 | n 24`) for each kind (CR 122.2, 608.2h); from the row [`held_lki_counters`] reads,
/// `None` when none is held.
pub(crate) fn held_lki_cells<G: EmitStore + ?Sized>(
    g: &mut G,
    group: Option<u16>,
    obj: u32,
) -> Option<impl Iterator<Item = u32> + use<'_, G>> {
    if obj == 0 {
        return None;
    }
    let l = held_counters_row(g, group, obj)?;
    let spill: &[_] = g.regions().lki_spill;
    Some(gx_state::event::emit::lki_row_cells(&l, spill))
}

/// The objects that were attached to a departed ability source as it left
/// (CR 113.7a, 608.2h), as `ObjRef` words and how many, in the order
/// [`held_lki`] reads the rows: its spill-pool entries of kind
/// `lki_spill_kind::ATTACHED` (`layouts/06-lki-spill.toml`), and whether the
/// record was cut short (more were attached than it holds). `None` when no
/// row is held for `obj`.
pub(crate) fn held_lki_attached<G: EmitStore + ?Sized>(
    g: &mut G,
    obj: u32,
) -> Option<([u32; gx_state::event::emit::MAX_ATTACHED], usize, bool)> {
    if obj == 0 {
        return None;
    }
    let l = top_source_lki_row(g, obj)?;
    let r = g.regions();
    Some(gx_state::event::emit::lki_row_attached(&l, r.lki_spill))
}
