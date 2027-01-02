//! The cards one source exiled, read by the layer walk (CR 607.1, 607.2a): the
//! reader behind `static_cond::LINKED_CREATURE_CARD` and the two linked parts
//! ("base power and toughness are the last card exiled with it's", "it has that
//! card's creature types in addition").
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Static
//! conditions"). The reader sees the rows `gx_core::exec::linked`'s `LINKED_SET`
//! sees, in both orientations (`LINK`: owner the exiled card, value the exiler's
//! tag; `HIDEAWAY`: owner the exiler, value the card's tag). A tag is a slot and
//! the low four incarnation bits, so an exiler that left and came back finds no
//! old row (CR 400.7). "The last card" needs no store field: every zone entry
//! takes a fresh timestamp (CR 613.7), so it is the linked card in exile with
//! the greatest one.
//!
//! A build reads the linked cards' zone, incarnation and printed types: slot
//! facets `ZONE`, `INCARNATION` and `CHARS_BASE`, which `dyn_code::LINKED_CREATURE_CARD`
//! lists for the pull (`derive::dynamic::reads`), and the rows, whose writes mark
//! `LINK` (`derive::dynamic::link_moved`): a row may be written after a pull that
//! saw its card enter exile. Cost: one bitmap test with no live link row, else one
//! pass over the rows.

use super::part::{Op, Part, Program, linked as code};
use crate::chars::chosen::Choices;
use crate::chars::pairs::Cells;
use crate::chars::printed_face;
use crate::derive::Facts;
use crate::repl_index::unearth::{has_live_links, live_links};
use gx_prog::chosen::{kind, link as chosen_link};
use gx_prog::enter::{CRAFTED_WITH_LINK, CREATED_WITH_LINK};
use gx_prog::spell::{LINK_ORIGIN, MADE_UNLINKED};
use gx_prog::subtype_kinds::ty::{CREATURE, KINDRED};
use gx_state::event::emit::link_tag as tag;
use gx_state::mutant;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone;

/// The ability that asks for the cards exiled with an object (CR 607.2a): its `source`, the `link` of
/// its text there, and its `origin` ([`origin_of`]), 0 for an ability of the source's own.
#[derive(Clone, Copy, Debug)]
pub struct Asker {
    pub source: u32,
    pub link: u16,
    pub origin: u32,
}

/// `Asker::origin` of the abilities a copy effect gives: this over the effect ([`Choices::copied`]). That of a gained
/// ability is bit 16 over the tag of the card it is of.
pub const COPIED: u32 = 2 << 16;

/// Engine point (CR 607.2a, 607.5): wrong, a copied ability takes what the object exiled before.
fn copy_shares() -> bool {
    mutant::on("copied-pair-shares-exiles")
}

/// Engine point (CR 400.7): wrong, the tag of the exiler fits whatever is in its slot now.
#[inline]
pub fn old_tag_fits() -> bool {
    mutant::on("exiled-with-keeps-old-tag")
}

/// Which abilities `obj`, an ability on the stack or a card such an ability exiled, belongs to: the card
/// it was gained from ([`LINK_ORIGIN`]), the copy effect that gave it ([`MADE_UNLINKED`]), or 0 for
/// the source's own.
pub fn origin_of((_, links, free, _): Cells<'_>, obj: u32) -> u32 {
    let gained = origin_row((links, free), obj, LINK_ORIGIN);
    if gained != 0 || copy_shares() {
        return gained;
    }
    match origin_row((links, free), obj, MADE_UNLINKED) {
        0 => 0,
        v => COPIED | v & 0xFFFF,
    }
}

/// [`origin_of`] for the abilities the object `source` has now: a static, a cost or a mana ability.
pub fn origin_now(from: &Choices<'_>, source: u32) -> u32 {
    if copy_shares() {
        return 0;
    }
    from.copied(source).map_or(0, |c| COPIED | u32::from(c))
}

/// The value of the row `id` of `obj` with bit 16 set, or 0 for none: a tag may be 0.
pub fn origin_row((links, free): (&[LinkedAbilityRecord], &[u32]), obj: u32, id: u16) -> u32 {
    if obj == 0 || !has_live_links(free, links.len()) {
        return 0;
    }
    (live_links(free, links.len()).filter_map(|i| links.get(i)))
        .find(|r| r.link == id && r.owner == obj)
        .map_or(0, |r| 1 << 16 | u32::from(r.value))
}

/// The link of the object that the owner of the row chose and keeps (CR 607.2d): its value is the tag.
const CHOSEN_OBJECT: u16 = chosen_link(kind::OBJECT);

/// Whether a row of `link` ties an object to the ability that exiled, created or chose it (CR 607.2a, 607.2c,
/// 607.2d).
pub fn is_tie(link: u16) -> bool {
    // Engine point (CR 400.7): wrong, the row stays for a later object of the same tag.
    let chosen = || link == CHOSEN_OBJECT && !mutant::on("chosen-object-stays-chosen");
    link <= 0x00FF || link == CREATED_WITH_LINK || chosen()
}

/// The object in `slot` while it is where a row of `link` has it, in exile or, a token or a chosen object, on
/// the battlefield, and
/// the low four bits of its incarnation are `low`.
fn in_place((slots, _, _, n): Cells<'_>, link: u16, slot: u16, low: u16) -> Option<ObjRef> {
    let s = slots.get(usize::from(slot))?;
    let place = if link == CREATED_WITH_LINK || link == CHOSEN_OBJECT {
        zone::battlefield(n)
    } else {
        zone::exile(n)
    };
    (s.zone == place && s.incarnation & 0x000F == low).then_some(ObjRef {
        slot,
        incarnation: s.incarnation,
    })
}

/// The owner of `rec` while that very object is in exile, or the token it is of on the battlefield
/// (`LINK`'s orientation). A row of a chosen object is its source's and has no such one.
pub fn owner_in_place(cells: Cells<'_>, rec: &LinkedAbilityRecord) -> Option<ObjRef> {
    if rec.link == CHOSEN_OBJECT {
        return None;
    }
    let o = ObjRef::from_u32(rec.owner);
    in_place(cells, rec.link, o.slot, o.incarnation & 0x000F).filter(|&s| s == o)
}

/// The object in exile whose tag `rec` holds (`HIDEAWAY`'s orientation), or the chosen one on the battlefield. A row of a token has no such one.
pub fn tagged_in_place(cells: Cells<'_>, rec: &LinkedAbilityRecord) -> Option<ObjRef> {
    (rec.link != CREATED_WITH_LINK)
        .then(|| in_place(cells, rec.link, rec.value & 0x0FFF, rec.value >> 12))
        .flatten()
}

/// The card the row `rec` says the ability `by` exiled, or an ability linked to it, while it is
/// in exile, or the token it created (CR 400.7, 607.2a, 607.2c, 607.5): the one test of every reader.
pub fn card_of(cells: Cells<'_>, by: Asker, rec: &LinkedAbilityRecord) -> Option<ObjRef> {
    if by.source == 0 || rec.link != by.link {
        return None;
    }
    let card = if rec.owner == by.source && rec.link != CREATED_WITH_LINK {
        tagged_in_place(cells, rec)?
    } else {
        // An exiler's tag is 0 for the first slot at every sixteenth zone change.
        let own = tag(by.source);
        if rec.value != own && ((rec.value ^ own) & 0x0FFF != 0 || !old_tag_fits()) {
            return None;
        }
        owner_in_place(cells, rec)?
    };
    // CR 702.167c: what it was crafted with stays so as it becomes a copy. Engine point: wrong, a copied ability
    // finds none of it.
    let crafted =
        rec.link == u16::from(CRAFTED_WITH_LINK) && !mutant::on("copy-forgets-its-materials");
    // Engine point (CR 607.5): wrong, a gained ability shares what is linked to the source's own.
    (crafted
        || origin_of(cells, card.to_u32()) == by.origin
        || mutant::on("gained-link-shared-with-own"))
    .then_some(card)
}

/// The cards in exile that `by` or an ability linked to it exiled, one for each row.
pub fn cards<'a>(cells: Cells<'a>, by: Asker) -> impl Iterator<Item = ObjRef> + 'a {
    let (_, links, free, _) = cells;
    let live = by.source != 0 && has_live_links(free, links.len());
    live_links(free, if live { links.len() } else { 0 })
        .filter_map(move |i| card_of(cells, by, links.get(i)?))
}

/// The slots of the cards in exile that an ability `source` has now is linked to under `link`, with
/// their timestamps.
pub(crate) fn members<'a>(
    f: &'a Facts<'a>,
    source: u32,
    link: u8,
) -> impl Iterator<Item = (usize, u32)> + 'a {
    // The copy effect is read only for an object that some card link names.
    let any = |r: &LinkedAbilityRecord| r.link == u16::from(link);
    let some = has_live_links(f.links_free, f.links.len())
        && (live_links(f.links_free, f.links.len()).filter_map(|i| f.links.get(i))).any(any);
    let by = Asker {
        source: if some { source } else { 0 },
        link: link.into(),
        origin: if some {
            origin_now(&f.into(), source)
        } else {
            0
        },
    };
    cards((f.slots, f.links, f.links_free, f.n), by).filter_map(|o| {
        let s = f.slots.get(usize::from(o.slot))?;
        Some((usize::from(o.slot), s.timestamp))
    })
}

/// Whether the card in slot `si` is a creature card by its printed face.
fn creature_card(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    f.slots.get(si).is_some_and(|s| {
        prog.face(s.card, printed_face(prog, s.card, s.face)).types & CREATURE != 0
    })
}

/// Whether a `LINKED_CREATURE_CARD` condition of source `src` holds: some card exiled with it
/// under `link`, the condition's argument, is a creature card (CR 607.2a, 611.3a).
pub(crate) fn entry_holds(f: &Facts<'_>, prog: &dyn Program, src: u32, link: u8) -> bool {
    members(f, src, link).any(|(si, _)| creature_card(f, prog, si))
}

/// `p` with a linked part resolved against the last creature card exiled with `src`
/// (CR 607.2a, 613.4b, 613.1d): a base power and toughness part becomes that
/// creature card's printed size, a type part adds its creature types (at most
/// four, the cells of a face). `None` when no linked card is a creature card. Any other part is returned as it is.
pub(crate) fn part_of(f: &Facts<'_>, prog: &dyn Program, src: u32, p: &Part) -> Option<Part> {
    if matches!(p.arg, 0 | code::SET_LAND) || !matches!(p.op, Op::SetPt | Op::AddChosenType) {
        return Some(*p);
    }
    let first = mutant::on("linked-first-not-last");
    let last = members(f, src, (p.arg >> 8) as u8)
        .filter(|&(si, _)| creature_card(f, prog, si))
        .reduce(|a, b| if (b.1 > a.1) != first { b } else { a })?;
    let s = f.slots.get(last.0)?;
    let face_id = printed_face(prog, s.card, s.face);
    let face = prog.face(s.card, face_id);
    match (p.op, p.arg & 0xFF) {
        (Op::SetPt, code::SET_PT) => Some(Part {
            p: face.power,
            t: face.toughness,
            arg: 0,
            ..*p
        }),
        (Op::AddChosenType, code::ADD_TYPES) => {
            let ids = prog.subtypes(s.card, face_id);
            let ids = ids
                .iter()
                .filter(|&&id| id != 0 && prog.subtype_types(id) & (CREATURE | KINDRED) != 0);
            let packed = ids
                .enumerate()
                .fold(0u64, |a, (k, &id)| a | u64::from(id) << (16 * k));
            (packed != 0).then_some(Part {
                op: Op::AddSubtypes,
                arg: packed,
                ..*p
            })
        }
        _ => Some(*p),
    }
}
