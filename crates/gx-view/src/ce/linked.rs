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
//! lists for the pull (`derive::dynamic::reads`); a card enters exile in the batch
//! that writes its row. Cost: one bitmap test with no live link row, else one
//! pass over the rows.

use super::part::{Op, Part, Program, linked as code};
use crate::chars::printed_face;
use crate::derive::Facts;
use crate::repl_index::unearth::has_live_links;
use gx_prog::subtype_kinds::ty::{CREATURE, KINDRED};
use gx_state::store::ObjRef;
use gx_state::zone;

/// The slots of the cards in exile that source `src` linked under `link`, with
/// their timestamps.
fn members<'a>(f: &'a Facts<'a>, src: u32, link: u8) -> impl Iterator<Item = (usize, u32)> + 'a {
    let tag = |o: ObjRef| (o.slot & 0x0FFF) | ((o.incarnation & 0x000F) << 12);
    let own = tag(ObjRef::from_u32(src));
    let live = src != 0 && has_live_links(f.links_free, f.links.len());
    (0..if live { f.links.len() } else { 0 }).filter_map(move |i| {
        let used = f
            .links_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) == 0);
        let rec = f
            .links
            .get(i)
            .filter(|r| used && r.link == u16::from(link))?;
        // `HIDEAWAY`'s orientation first, as `LINKED_SET` tests it: the value
        // is the card's tag; else `LINK`'s: the owner is the card.
        let (slot, inc) = if rec.owner == src {
            (rec.value & 0x0FFF, rec.value >> 12)
        } else if own != 0 && rec.value == own {
            let o = ObjRef::from_u32(rec.owner);
            (o.slot, o.incarnation & 0x000F)
        } else {
            return None;
        };
        let s = f.slots.get(usize::from(slot))?;
        (s.zone == zone::exile(f.n) && (s.incarnation & 0x000F) == inc)
            .then_some((usize::from(slot), s.timestamp))
    })
}

/// Whether the card in slot `si` is a creature card by its printed face.
fn creature_card(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    f.slots.get(si).is_some_and(|s| {
        prog.face(s.card, printed_face(prog, s.card, s.face)).types & CREATURE != 0
    })
}

/// Whether the `LINKED_CREATURE_CARD` condition of printed static `idx` of
/// source `src` holds: some card exiled with it under the static's link
/// (its condition argument) is a creature card (CR 607.2a, 611.3a).
pub(crate) fn entry_holds(f: &Facts<'_>, prog: &dyn Program, src: u32, idx: u8) -> bool {
    let Some(slot) = f.slots.get(src as u16 as usize) else {
        return false;
    };
    let face = printed_face(prog, slot.card, slot.face);
    let (_, link) = prog.static_cond_arg(slot.card, face, idx);
    members(f, src, link).any(|(si, _)| creature_card(f, prog, si))
}

/// `p` with a linked part resolved against the last card exiled with `src`
/// (CR 607.2a, 613.4b, 613.1d): a base power and toughness part becomes that
/// card's printed size, a type part adds its creature types (at most four, the
/// cells of a face). `None` when that card is no creature card, so the part
/// changes nothing. Any other part is returned as it is.
pub(crate) fn part_of(f: &Facts<'_>, prog: &dyn Program, src: u32, p: &Part) -> Option<Part> {
    if p.arg == 0 || !matches!(p.op, Op::SetPt | Op::AddChosenType) {
        return Some(*p);
    }
    // The engine point reads the first card exiled, not the last.
    let first = gx_state::mutant::on("linked-first-not-last");
    let last = members(f, src, (p.arg >> 8) as u8)
        .reduce(|a, b| if (b.1 > a.1) != first { b } else { a })?;
    let s = f.slots.get(last.0)?;
    let face_id = printed_face(prog, s.card, s.face);
    let face = prog.face(s.card, face_id);
    if face.types & CREATURE == 0 {
        return None;
    }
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
