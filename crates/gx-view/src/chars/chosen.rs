//! The choice a permanent made as it entered, read by `chars` (CR 607.2,
//! 614.12): the creature type or colour its own abilities are linked to.
//!
//! `gx_core::chosen` writes the choice as one links-pool row on the object the
//! entry made, so the layer walk and the filter contexts read it from the
//! same rows. The kinds, their link ids and which values are a choice are
//! [`gx_prog::chosen`]'s; `gx-core` reads the marks through this module, so the
//! view and the engine have one answer.
//!
//! Cost: [`marks`] returns [`Marks::EMPTY`] in O(1) when no link row is live,
//! else one pass over the live rows that ends at the last kind the reader
//! wants; the layer walk and a filter context reach it only for an entry or a
//! filter that reads the choice.

use crate::ce::BUILTIN_ENTRY_COPY_ROUTINE;
use crate::ce::part::{Op, Part, layer, linked};
use crate::derive::Facts;
use crate::repl_index::unearth::{has_live_links, live_links};
use gx_prog::chosen::{self as table, Kinds, kind};
use gx_prog::spell::MADE_UNLINKED;
use gx_state::event::emit::{ce_scope, link_tag};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone;

pub use gx_prog::chosen::Marks;

// A kept object is named as `gx-state` names one in a link row.
const _: () = {
    use gx_prog::chosen::tag;
    let [a, b] = [0x1234_0567, 0xFFFF_FFFF];
    assert!(tag(a) == link_tag(a) && tag(b) == link_tag(b));
};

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
    let size = table::row(kind::SIZE)?;
    let v = live_links(facts.links_free, facts.links.len())
        .filter_map(|i| facts.links.get(i))
        .find(|rec| rec.owner == obj && rec.link == size.link)
        .map(|rec| rec.value)?;
    size.ask.read(v).map(|i| i as u8)
}

/// The register of a copy effect's record that holds its number, from 1: the smallest that no other copy effect and
/// no row of [`MADE_UNLINKED`] has as it is made (`gx_core::exec::effect::copied`), or 0 in a program with
/// no ability linked to cards in exile. A pair is known by it. The register means this in a record of layer 1a alone,
/// whose `layer` byte has no other bit.
pub const EFFECT_NUMBER: usize = 2;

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
    /// marks, or while a copy effect gives it another card's abilities
    /// ([`Choices::unlinked`]) what those chose ([`Choices::given`]), of the kinds a filter reads ([`table::FILTER`]).
    /// One pass over the live link rows, and one over the live `ce` records for
    /// an object that chose.
    pub fn marks(&self, obj: u32) -> Marks {
        self.linked(obj, table::FILTER)
    }

    /// [`Choices::marks`] of the kinds `want`.
    pub fn linked(&self, obj: u32, want: Kinds) -> Marks {
        let (m, given) = self.rows(obj, want);
        if m == Marks::EMPTY && !given || !self.unlinked(obj) {
            return m;
        }
        self.copied(obj).map_or(m, |by| self.given(obj, by, want))
    }

    /// The marks of the kinds `want` that `obj` keeps for the abilities the copy effect of the number `by`
    /// gives it (CR 607.5): what those chose, while that effect lasts.
    pub fn given(&self, obj: u32, by: u16, want: Kinds) -> Marks {
        (live_links(self.links_free, self.links.len()).filter_map(|i| self.links.get(i)))
            .filter(|r| r.owner == obj && r.link == table::given::LINK)
            .map(|r| table::given::read(r.value))
            // Engine point (CR 607.5): wrong, the choice made under another effect counts.
            .filter(|&(k, _, n)| {
                want & table::one(k) != 0
                    && (n == by || gx_state::mutant::on("given-choice-of-another-copy"))
            })
            .fold(Marks::EMPTY, |m, (k, v, _)| m.with(k, v))
    }

    /// The marks of the kinds `want` the links pool holds for `obj`, whatever
    /// abilities it has now: one pass over the live rows, which ends once every
    /// kind of `want` is found, and none when no row is live.
    pub fn kept(&self, obj: u32, want: Kinds) -> Marks {
        self.rows(obj, want).0
    }

    /// [`Choices::kept`], and whether a row of [`Choices::given`] was met on the way.
    fn rows(&self, obj: u32, mut want: Kinds) -> (Marks, bool) {
        let (mut m, mut given) = (Marks::EMPTY, false);
        if !has_live_links(self.links_free, self.links.len()) {
            return (m, given);
        }
        for rec in live_links(self.links_free, self.links.len()).filter_map(|i| self.links.get(i)) {
            if rec.owner != obj {
                continue;
            }
            given |= rec.link == table::given::LINK;
            if let Some(k) = table::of_link(rec.link)
                && want & table::one(k) != 0
            {
                // The first live row of each kind wins.
                m = m.with(k, rec.value);
                want &= !table::one(k);
                if want == 0 {
                    break;
                }
            }
        }
        (m, given)
    }

    /// Whether a copy effect newer than the one `obj` entered with, if any, gives
    /// it its abilities ([`Choices::copied`]): no choice was made for them (CR 607.5a).
    pub fn unlinked(&self, obj: u32) -> bool {
        // Wrong engine: the choice is read whatever ability it was made for.
        !gx_state::mutant::on("chosen-read-through-a-copy") && self.copied(obj).is_some()
    }

    /// The number ([`EFFECT_NUMBER`]) of the copy effect newer than the one `obj` entered with that gives it its
    /// abilities: they are linked to nothing it had before, by an earlier copy of the same card too (CR 607.5, 613.2a).
    /// For one that has left, the effect then (`gx_core::act::left_copy`; CR 603.10a), until the turn ends. A merged
    /// permanent is linked as before (CR 731.2a). One pass over the live `ce` records.
    pub fn copied(&self, obj: u32) -> Option<u16> {
        let o = ObjRef::from_u32(obj);
        let si = usize::from(o.slot);
        let s = self.slots.get(si).filter(|_| obj != 0)?;
        // Its slot may hold another object now (CR 400.7).
        if s.incarnation != o.incarnation || s.zone == zone::NONE {
            let left =
                crate::ce::linked::origin_row((self.links, self.links_free), obj, MADE_UNLINKED);
            return (left != 0).then_some(left as u16);
        }
        if s.pile != 0 {
            return None;
        }
        let stride = self.locked.len() / ce_scope::SETS as usize;
        let mut newest: Option<&CeRecord> = None;
        for r in live_links(self.ce_free, self.ce.len()).filter_map(|k| self.ce.get(k)) {
            let scoped = r.scope == obj
                || ce_scope::set(r.scope).is_some_and(|n| {
                    let set = self.locked.get(n * stride..(n + 1) * stride);
                    crate::derive::has(set.unwrap_or(&[]), si)
                });
            if gx_state::event::emit::record_layer(r) == layer::L1A
                && scoped
                && newest.is_none_or(|n| r.ts >= n.ts)
            {
                newest = Some(r);
            }
        }
        newest
            .filter(|r| r.routine != BUILTIN_ENTRY_COPY_ROUTINE)
            .map(|r| {
                // Engine point (CR 607.5): wrong, two effects that copy the same card give one pair.
                let by_card = gx_state::mutant::on("copied-pair-named-by-card");
                (if by_card {
                    r.regs[0]
                } else {
                    r.regs[EFFECT_NUMBER]
                }) as u16
            })
    }
}

/// The marks of the object `obj` (an `ObjRef::to_u32`; CR 607.2, 607.5a).
pub fn marks(facts: &Facts<'_>, obj: u32) -> Marks {
    Choices::from(facts).marks(obj)
}

/// Engine point (CR 607.2d) of every reader of the chosen player: wrong, it is the source's controller.
#[inline]
pub fn wrong_seat() -> bool {
    gx_state::mutant::on("chosen-player-is-controller")
}

/// Fills `cx`'s chosen marks from `m`, so a filter with a
/// [`CHOSEN_TYPE`](gx_prog::filter::atom::CHOSEN_TYPE),
/// [`CHOSEN_QUALITY`](gx_prog::filter::atom::CHOSEN_QUALITY) or
/// [`CHOSEN_COLOUR`](gx_prog::filter::atom::CHOSEN_COLOUR) atom answers from
/// the choice the ability is linked to (CR 607.2).
pub fn set_cx(cx: &mut gx_prog::filter::FilterCx, m: Marks) {
    cx.chosen_type = m.ty();
    cx.chosen_name = m.name();
    cx.chosen_colour = m.col().unwrap_or(gx_prog::filter::NO_CHOSEN_COLOUR);
    let quality = |k| {
        m.get(k)
            .map_or(gx_prog::filter::NO_CHOSEN_QUALITY, |v| v as u8)
    };
    cx.chosen_card_type = quality(kind::CARD_TYPE);
    cx.chosen_parity = quality(kind::PARITY);
    cx.chosen_object = m.get(kind::OBJECT);
    // Engine points (CR 607.2d): wrong, the chosen card type is unread, or odd is even.
    if gx_state::mutant::on("chosen-card-type-unread") {
        cx.chosen_card_type = gx_prog::filter::NO_CHOSEN_QUALITY;
    }
    if gx_state::mutant::on("chosen-parity-flipped") {
        cx.chosen_parity ^= 1;
    }
    cx.chosen_player = if wrong_seat() {
        cx.controller
    } else {
        m.seat().unwrap_or(gx_prog::filter::NO_CHOSEN_PLAYER)
    };
}

/// The creature type the source object `src` chose as it entered, `None` when
/// it chose none (CR 607.2, 614.12): what [`Op::AddChosenType`] adds.
pub fn subtype_of(facts: &Facts<'_>, src: u32) -> Option<u16> {
    Choices::from(facts)
        .linked(src, table::one(kind::TYPE))
        .get(kind::TYPE)
}

/// The seat of the player the source object `src` chose as it entered, `None` when it chose none
/// (CR 607.2d, 614.12). Whether that player is still in the game is the reader's to ask.
pub fn seat_of(facts: &Facts<'_>, src: u32) -> Option<u8> {
    Choices::from(facts)
        .linked(src, table::one(kind::PLAYER))
        .seat()
}

/// The colour the source object `src` chose as it entered, `None` when it
/// chose none (CR 105.3, 607.2d, 614.12): what [`Part::CHOSEN_COLOUR`] sets or
/// adds.
pub fn colour_of(facts: &Facts<'_>, src: u32) -> Option<u8> {
    Choices::from(facts)
        .linked(src, table::one(kind::COLOUR))
        .col()
}

/// `p` with an [`Op::AddChosenType`] or chosen-colour ([`Part::CHOSEN_COLOUR`])
/// part resolved from `src`'s marks in `from`: `None` when the
/// source chose none, so the part changes nothing (CR 105.3, 607.2d, 613.1d,
/// 613.1e). Any other part is returned as it is.
pub fn part_of_in(from: &Choices<'_>, src: u32, p: &Part) -> Option<Part> {
    if p.op == Op::AddChosenType {
        let id = from.linked(src, table::one(kind::TYPE)).get(kind::TYPE)?;
        // CR 205.1a, 305.7: "is the chosen type" sets a land's types.
        let set = p.arg == linked::SET_LAND && !gx_state::mutant::on("chosen-land-type-adds");
        return Some(Part {
            op: if set {
                Op::SetSubtypes
            } else {
                Op::AddSubtypes
            },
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
            from.linked(src, table::one(kind::COLOUR)).col()?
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
/// part changes nothing (CR 105.3, 607.2d, 613.1d, 613.1e). Likewise control by the
/// monarch ([`Part::MONARCH`]) and no monarch (CR 726.5). Any other part is returned as it is.
pub fn part_of(facts: &Facts<'_>, src: u32, p: &Part) -> Option<Part> {
    if p.op == Op::Control && p.arg == Part::MONARCH {
        return crowned(facts, p);
    }
    part_of_in(&Choices::from(facts), src, p)
}

/// `p`, control by the monarch, with the seat of the player who is it (CR 726.3, 726.5).
#[cold]
#[inline(never)]
fn crowned(facts: &Facts<'_>, p: &Part) -> Option<Part> {
    // Engine point (CR 726.5): wrong, the Aura's controller is meant.
    if gx_state::mutant::on("crown-control-is-the-auras-controllers") {
        let arg = Part::EFFECT_CONTROLLER;
        return Some(Part { arg, ..*p });
    }
    let seats = crate::ce::crowned_seats(facts);
    (seats != 0).then(|| Part {
        arg: u64::from(seats.trailing_zeros()),
        ..*p
    })
}

/// The colours outside the colour identity of the commanders of `seat`, WUBRG bits (CR 903.4). `None` for a
/// player with no commander, for whom nothing is outside it; one with no colour has each of the five.
#[cold]
fn outside_identity(facts: &Facts<'_>, seat: u8) -> Option<u8> {
    use gx_state::event::emit::commander;
    let s = facts.seats.get(usize::from(seat))?;
    // Engine point (wrong): no commander is one with no colour.
    let some = commander::has(s) || gx_state::mutant::on("no-commander-has-no-colour");
    some.then(|| 0x1f & !commander::identity(s))
}

/// Resolves `p` from `src`'s entry choice (CR 607.2d, 613.1d-f): handles
/// [`part_of`] plus layer-6 `AddKeywords` protection grants carrying
/// `PROTECTION_CHOSEN` (inline colour resolution, or filtered spill marks), and the one from what is
/// outside the colour identity of the commanders of `ctl`, who controls the source (CR 903.4).
pub fn resolve_part(
    facts: &Facts<'_>,
    src: u32,
    p: &Part,
    ctl: u8,
) -> Option<(Part, Option<Marks>)> {
    use super::keyword::{
        PROTECTION_ARG, PROTECTION_CHOSEN, PROTECTION_FILTERED, PROTECTION_ID_ARG, kw,
    };
    const CHOSEN_PROT: u64 = kw::PROTECTION | (PROTECTION_CHOSEN as u64) << PROTECTION_ARG;
    if p.op == Op::AddKeywords && p.arg & CHOSEN_PROT == CHOSEN_PROT {
        let m = marks(facts, src);
        let byte = (p.arg >> PROTECTION_ARG) as u8;
        let cleared = p.arg & !(u64::from(PROTECTION_CHOSEN) << PROTECTION_ARG);
        if byte & PROTECTION_FILTERED != 0 {
            return Some((Part { arg: cleared, ..*p }, Some(m)));
        }
        if (p.arg >> PROTECTION_ID_ARG) as u8 == gx_prog::filter::keeps::OUTSIDE_IDENTITY {
            let colours = u64::from(outside_identity(facts, ctl)?) << PROTECTION_ARG;
            let arg = cleared & !(0xff << PROTECTION_ID_ARG) | colours;
            return Some((Part { arg, ..*p }, None));
        }
        if gx_state::mutant::on("granted-chosen-colour-ignored") {
            return None;
        }
        let col = m.col()?;
        let arg = cleared | (1u64 << col) << PROTECTION_ARG;
        return Some((Part { arg, ..*p }, None));
    }
    part_of(facts, src, p).map(|resolved| (resolved, None))
}
