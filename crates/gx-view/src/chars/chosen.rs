//! The choice a permanent made as it entered, read by `chars` (CR 607.2,
//! 614.12): the creature type or colour its own abilities are linked to.
//!
//! `gx_core::chosen` writes the choice as one links-pool row on the object the
//! entry made, so the layer walk and the filter contexts read it from the
//! same rows: link [`CHOSEN_TYPE_LINK`] holding a subtype id, or
//! [`CHOSEN_COLOUR_LINK`] holding a colour index (`gx_core::chosen::colour`).
//! The two ids are `gx_core::chosen`'s; this crate is below it, so they are
//! repeated here and `gx-core`'s `chosen_readers` test pins the pair (the same
//! arrangement as `ce::riot`'s).
//!
//! Cost: [`marks`] returns [`Marks::EMPTY`] in O(1) when no link row is live,
//! else one pass over the live rows; the layer walk and a filter context reach
//! it only for an entry or a filter that reads the choice.

use crate::ce::BUILTIN_ENTRY_COPY_ROUTINE;
use crate::ce::part::{Op, Part, layer};
use crate::derive::Facts;
use crate::repl_index::unearth::{has_live_links, live_links};
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::CeRecord;

/// `LinkSet` link id on an entering permanent holding its chosen creature
/// type; must equal `gx_core::chosen::CHOSEN_TYPE_LINK` (CR 614.1c, 205.3m).
pub const CHOSEN_TYPE_LINK: u16 = 0x7F46;

/// `LinkSet` link id on an entering permanent holding its chosen colour; must
/// equal `gx_core::chosen::CHOSEN_COLOUR_LINK` (CR 614.1c, 105.1).
pub const CHOSEN_COLOUR_LINK: u16 = 0x7F47;

/// `LinkSet` link id on an entering permanent holding the index of the size
/// its controller chose for it; must equal `gx_core::chosen::CHOSEN_SIZE_LINK`
/// (CR 208.2b, 614.12a).
pub const CHOSEN_SIZE_LINK: u16 = 0x7F49;

/// How many sizes a size choice offers (CR 208.2b).
const SIZE_COUNT: u16 = 2;

/// A value past every subtype id and colour, `gx_core::chosen::MARK_NONE`:
/// the mark of a choice never made.
const MARK_NONE: u16 = 0xFFFE;

/// How many colours a colour choice offers (CR 105.1).
const COLOURS: u8 = 5;

/// The choice a source made, as `gx_core::chosen::Marks` reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Marks {
    /// The chosen creature type id, 0 for none.
    pub ty: u16,
    /// The chosen colour index, `None` for none (0 is white, CR 105.1).
    pub col: Option<u8>,
}

impl Marks {
    /// No choice made: the source never chose, or left before answering.
    pub const EMPTY: Self = Self { ty: 0, col: None };
}

/// Link rows [`size_index`] has read (a test counts them).
#[cfg(test)]
pub(super) static LINK_READS: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(0);

/// Whether any link row is live: one bitmap test.
pub(super) fn any_live(facts: &Facts<'_>) -> bool {
    has_live_links(facts.links_free, facts.links.len())
}

/// The chosen size index of the object `obj` (CR 208.2b, 614.12a), if it
/// chose one as it entered: the mark's value, 0 for the first size. Cost: one
/// bitmap test in a game with no live link, else one pass over the rows; the
/// caller asks the program's entry first, so only an object whose entry lists
/// sizes comes here (`base`).
pub fn size_index(facts: &Facts<'_>, obj: u32) -> Option<u8> {
    if !has_live_links(facts.links_free, facts.links.len()) {
        return None;
    }
    #[cfg(test)]
    LINK_READS.fetch_add(facts.links.len(), core::sync::atomic::Ordering::Relaxed);
    let v = live_links(facts.links_free, facts.links.len())
        .filter_map(|i| facts.links.get(i))
        .find(|rec| rec.owner == obj && rec.link == CHOSEN_SIZE_LINK)
        .map(|rec| rec.value)?;
    (v < SIZE_COUNT).then_some(v as u8)
}

/// The store slices a choice and the copy effect that unlinks it are read
/// from, for a caller that holds the regions as well as one with a [`Facts`].
#[derive(Clone, Copy)]
pub struct Choices<'a> {
    pub links: &'a [LinkedAbilityRecord],
    pub links_free: &'a [u32],
    pub ce: &'a [CeRecord],
    pub ce_free: &'a [u32],
    pub locked: &'a [u32],
    pub slots: &'a [Slot],
}

impl<'a> From<&Facts<'a>> for Choices<'a> {
    fn from(f: &Facts<'a>) -> Self {
        Self {
            links: f.links,
            links_free: f.links_free,
            ce: f.ce,
            ce_free: f.ce_free,
            locked: f.locked,
            slots: f.slots,
        }
    }
}

impl Choices<'_> {
    /// The choice the abilities `obj` has now are linked to (CR 607.2): its
    /// marks, none while a copy effect gives it another card's abilities
    /// ([`Choices::unlinked`]). One pass over the live link rows, and one over
    /// the live `ce` records for an object that chose.
    pub fn marks(&self, obj: u32) -> Marks {
        let m = marks_in(self.links, self.links_free, obj);
        if m != Marks::EMPTY && self.unlinked(obj) {
            return Marks::EMPTY;
        }
        m
    }

    /// Whether a copy effect newer than the one `obj` entered with, if any, gives
    /// it its abilities: they are linked to nothing it had before, a copy of the
    /// same card too, so no choice was made for them (CR 607.5, 607.5a, 613.2a).
    /// A merged permanent keeps its choice (CR 731.2a).
    pub fn unlinked(&self, obj: u32) -> bool {
        // Wrong engine: the choice is read whatever ability it was made for.
        if gx_state::mutant::on("chosen-read-through-a-copy") {
            return false;
        }
        let o = ObjRef::from_u32(obj);
        let si = usize::from(o.slot);
        // One that left is no copy now: its slot may hold another (CR 400.7).
        let kept = |s: &Slot| s.pile != 0 || s.incarnation != o.incarnation;
        if self.slots.get(si).is_none_or(kept) {
            return false;
        }
        let stride = self.locked.len() / ce_scope::SETS as usize;
        let mut newest: Option<&CeRecord> = None;
        for r in live_links(self.ce_free, self.ce.len()).filter_map(|k| self.ce.get(k)) {
            let scoped = r.scope == obj
                || ce_scope::set(r.scope).is_some_and(|n| {
                    let set = self.locked.get(n * stride..(n + 1) * stride);
                    crate::derive::has(set.unwrap_or(&[]), si)
                });
            if r.layer == layer::L1A && scoped && newest.is_none_or(|n| r.ts >= n.ts) {
                newest = Some(r);
            }
        }
        newest.is_some_and(|r| r.routine != BUILTIN_ENTRY_COPY_ROUTINE)
    }
}

/// The marks of the object `obj` (an `ObjRef::to_u32`; CR 607.2, 607.5a).
pub fn marks(facts: &Facts<'_>, obj: u32) -> Marks {
    Choices::from(facts).marks(obj)
}

/// The marks the links pool holds for `obj`, whatever abilities it has now.
fn marks_in(links: &[LinkedAbilityRecord], links_free: &[u32], obj: u32) -> Marks {
    if !has_live_links(links_free, links.len()) {
        return Marks::EMPTY;
    }
    let (mut ty, mut col) = (None, None);
    for i in live_links(links_free, links.len()) {
        let Some(rec) = links.get(i) else { continue };
        if rec.owner != obj {
            continue;
        }
        // The first live row of each link wins.
        if rec.link == CHOSEN_TYPE_LINK {
            ty = ty.or(Some(rec.value));
        } else if rec.link == CHOSEN_COLOUR_LINK {
            col = col.or(Some(rec.value));
        } else {
            continue;
        }
        if ty.is_some() && col.is_some() {
            break;
        }
    }
    let ty = ty.filter(|&v| v < MARK_NONE && v != 0).unwrap_or(0);
    let col = col
        .filter(|&v| v < MARK_NONE)
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v < COLOURS);
    Marks { ty, col }
}

/// Fills `cx`'s chosen marks from `m`, so a filter with a
/// [`CHOSEN_TYPE`](gx_prog::filter::atom::CHOSEN_TYPE) or
/// [`CHOSEN_COLOUR`](gx_prog::filter::atom::CHOSEN_COLOUR) atom answers from
/// the choice the ability is linked to (CR 607.2).
pub fn set_cx(cx: &mut gx_prog::filter::FilterCx, m: Marks) {
    cx.chosen_type = m.ty;
    cx.chosen_colour = m.col.unwrap_or(gx_prog::filter::NO_CHOSEN_COLOUR);
}

/// The creature type the source object `src` chose as it entered, `None` when
/// it chose none (CR 607.2, 614.12): what [`Op::AddChosenType`] adds.
pub fn subtype_of(facts: &Facts<'_>, src: u32) -> Option<u16> {
    Some(marks(facts, src).ty).filter(|&t| t != 0)
}

/// The colour the source object `src` chose as it entered, `None` when it
/// chose none (CR 105.3, 607.2d, 614.12): what [`Part::CHOSEN_COLOUR`] sets or
/// adds.
pub fn colour_of(facts: &Facts<'_>, src: u32) -> Option<u8> {
    marks(facts, src).col
}

/// `p` with an [`Op::AddChosenType`] or chosen-colour ([`Part::CHOSEN_COLOUR`])
/// part resolved from `src`'s marks in `from`: `None` when the
/// source chose none, so the part changes nothing (CR 105.3, 607.2d, 613.1d,
/// 613.1e). Any other part is returned as it is.
pub fn part_of_in(from: &Choices<'_>, src: u32, p: &Part) -> Option<Part> {
    if p.op == Op::AddChosenType {
        let id = Some(from.marks(src).ty).filter(|&t| t != 0)?;
        return Some(Part {
            op: Op::AddSubtypes,
            arg: u64::from(id),
            ..*p
        });
    }
    if p.arg == Part::CHOSEN_COLOUR && matches!(p.op, Op::SetColors | Op::AddColors) {
        if gx_state::mutant::on("static-chosen-colour-ignored") {
            return None;
        }
        let col = if gx_state::mutant::on("static-chosen-colour-always-white") {
            0
        } else {
            from.marks(src).col?
        };
        let op = if p.op == Op::SetColors && gx_state::mutant::on("static-chosen-colour-adds") {
            Op::AddColors
        } else {
            p.op
        };
        return Some(Part {
            op,
            arg: 1u64 << col,
            ..*p
        });
    }
    Some(*p)
}

/// `p` with an [`Op::AddChosenType`] or chosen-colour ([`Part::CHOSEN_COLOUR`])
/// part resolved from `src`'s marks: `None` when the source chose none, so the
/// part changes nothing (CR 105.3, 607.2d, 613.1d, 613.1e). Any other part is
/// returned as it is.
pub fn part_of(facts: &Facts<'_>, src: u32, p: &Part) -> Option<Part> {
    part_of_in(&Choices::from(facts), src, p)
}

/// Resolves `p` from `src`'s entry choice (CR 607.2d, 613.1d-f): handles
/// [`part_of`] plus layer-6 `AddKeywords` protection grants carrying
/// `PROTECTION_CHOSEN` (inline colour resolution, or filtered spill marks).
pub fn resolve_part(facts: &Facts<'_>, src: u32, p: &Part) -> Option<(Part, Option<Marks>)> {
    use super::keyword::{PROTECTION_ARG, PROTECTION_CHOSEN, PROTECTION_FILTERED, kw};
    const CHOSEN_PROT: u64 = kw::PROTECTION | (PROTECTION_CHOSEN as u64) << PROTECTION_ARG;
    if p.op == Op::AddKeywords && p.arg & CHOSEN_PROT == CHOSEN_PROT {
        let m = marks(facts, src);
        let byte = (p.arg >> PROTECTION_ARG) as u8;
        let cleared = p.arg & !(u64::from(PROTECTION_CHOSEN) << PROTECTION_ARG);
        if byte & PROTECTION_FILTERED != 0 {
            return Some((Part { arg: cleared, ..*p }, Some(m)));
        }
        if gx_state::mutant::on("granted-chosen-colour-ignored") {
            return None;
        }
        let col = m.col?;
        let arg = cleared | (1u64 << col) << PROTECTION_ARG;
        return Some((Part { arg, ..*p }, None));
    }
    part_of(facts, src, p).map(|resolved| (resolved, None))
}
