//! `gx-core::control::admit` which units of mana may pay a cost (CR 106.6, 601.2g, 601.2h).
//!
//! A unit of restriction class c pays only when bit c of a payment's `admit`
//! mask is set (`crate::mana`, class 0 always). This file computes the mask:
//! the classes whose restriction the payment satisfies (CR 106.6, 106.6a).
//! Classes 1 to 63 are the pair of uses `gx_ir::mana::ManaMore::class` codes
//! in six bits: the spell use in bits 3 to 5, the ability use in bits 0 to 2,
//! each one of the eight [`group`] codes. For a spell cast, the mask holds
//! each class whose spell use admits the spell's card types; for an ability
//! activated, each class whose ability use admits its source's. Classes 64
//! to 127 are one spell subtype each, `64 + k` for the subtype id at index
//! `k` of the program's `Program::mana_subtypes` list (CR 205.3): the mask
//! holds such a class for a spell whose printed face has that subtype, and
//! never for an ability. With `Program::has_restricted_mana` false the answer
//! is 0 after that one flag: all units admitted, as before this file existed.
//!
//! Cost: absent, one program flag per payment frame or listing test.
//! Present, one test of each of the 63 type classes per payment, at its
//! total (a loop over six-bit codes, no table, no allocation), and one pass
//! over the program's subtype list (`Program::mana_subtypes`), which is empty
//! for a program whose restricted mana names only card types. Structural
//! recovery: the loop could be cut to the classes the pool and the supply
//! hold (their keys), which needs the supply at hand (`autopay`).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_prog::filter::Subtypes;
use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::Buffer;

use super::{Ctx, FrameKind, FrameRef, GameStore};

const OBJ: usize = offset_of!(CastFrame, obj);

/// The card type bits of the signature (02-signature order) a group reads.
mod ty {
    pub const ARTIFACT: u16 = 1;
    pub const CREATURE: u16 = 1 << 3;
    pub const INSTANT: u16 = 1 << 6;
    pub const LAND: u16 = 1 << 8;
    pub const PLANESWALKER: u16 = 1 << 11;
    pub const SORCERY: u16 = 1 << 13;
}

/// Whether a use `code` (`gx_ir::mana::Use::code`) admits an object of card
/// types `types`: 0 nothing, 1 any, then creature, artifact, planeswalker,
/// instant or sorcery, non-creature and land.
pub const fn group(code: u8, types: u16) -> bool {
    match code {
        1 => true,
        2 => types & ty::CREATURE != 0,
        3 => types & ty::ARTIFACT != 0,
        4 => types & ty::PLANESWALKER != 0,
        5 => types & (ty::INSTANT | ty::SORCERY) != 0,
        6 => types & ty::CREATURE == 0,
        7 => types & ty::LAND != 0,
        _ => false,
    }
}

/// The classes a payment admits: a spell of card types `spell` and printed
/// subtypes `subs`, or an ability whose source has `ability` (CR 106.6a). Bit
/// c is class c; class `64 + k` is the subtype id `list[k]` of the program's
/// restricted-mana subtypes (`Program::mana_subtypes`).
pub fn mask(spell: Option<u16>, ability: Option<u16>, subs: &[u16], list: &[u16]) -> u128 {
    let mut out = 0u128;
    let mut c = 1u8;
    while c < 64 {
        let ok = match (spell, ability) {
            (Some(t), _) => group(c >> 3, t),
            (_, Some(t)) => group(c & 7, t),
            _ => false,
        };
        if ok {
            out |= 1 << c;
        }
        c += 1;
    }
    // A subtype restriction never admits an ability (CR 602.2b): only a
    // spell whose printed face has the subtype.
    if spell.is_some() {
        for (k, &id) in list.iter().take(64).enumerate() {
            if id != 0 && subs.contains(&id) {
                out |= 1u128 << (64 + k as u32);
            }
        }
    }
    out
}

/// The printed card types and subtypes of the card in `slot` (the face it is
/// cast as).
fn spell_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<(u16, Subtypes)> {
    let s = cx.g.regions().slots.get(usize::from(slot)).copied()?;
    let prog = cx.env.derive.prog;
    Some((
        prog.face(s.card, s.face).types,
        prog.subtypes(s.card, s.face),
    ))
}

/// The card types of the permanent in `slot` now (layer 4).
fn source_types<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<u16> {
    cx.pull(gx_view::derive::ViewId::Chars).ok()?;
    gx_view::chars::get(&cx.d.view(), usize::from(slot)).map(|e| gx_view::chars::types(&e))
}

/// The mask `slot`'s printed card pays as a spell: its face's card types and
/// subtypes against the program's restricted-mana subtypes.
fn cast_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u128 {
    let Some((types, subs)) = spell_face(cx, slot) else {
        return 0;
    };
    mask(Some(types), None, &subs, cx.env.derive.prog.mana_subtypes())
}

/// The `admit` argument for the payment the `Cast` or `Activate` frame `f`
/// makes or tests: its spell's or its source's card types decide which
/// restricted units pay (CR 106.6a); any other frame admits none.
#[inline]
pub(super) fn admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u128 {
    if !cx.env.restricted_mana {
        return 0;
    }
    let o = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
    match f.kind {
        FrameKind::Cast => cast_mask(cx, o.slot),
        FrameKind::Activate => {
            let list = cx.env.derive.prog.mana_subtypes();
            source_types(cx, o.slot).map_or(0, |t| mask(None, Some(t), &[], list))
        }
        _ => 0,
    }
}

/// The `admit` argument for a listing's affordability test of `seat` for
/// the permanent or card in `slot`: `ab` is the ability tested, `None` for
/// a cast.
#[inline]
pub(super) fn listing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: Option<&Ability<'_>>,
) -> u128 {
    let _ = seat;
    if !cx.env.restricted_mana {
        return 0;
    }
    match ab {
        None => cast_mask(cx, slot),
        Some(_) => {
            let list = cx.env.derive.prog.mana_subtypes();
            source_types(cx, slot).map_or(0, |t| mask(None, Some(t), &[], list))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The class a creature-spell restriction codes (spell use 2, ability
    /// use 0) is admitted for a creature spell and not for a land or an
    /// instant; class 0 is never in a mask.
    #[test]
    fn creature_spells_only() {
        let class = 2 << 3;
        let c = mask(Some(ty::CREATURE | ty::ARTIFACT), None, &[], &[]);
        assert_ne!(c & 1 << class, 0);
        assert_eq!(mask(Some(ty::INSTANT), None, &[], &[]) & 1 << class, 0);
        assert_eq!(mask(Some(ty::LAND), None, &[], &[]) & 1 << class, 0);
        assert_eq!(c & 1, 0);
    }

    /// A restriction on spells only never admits an activation, and the
    /// reverse (the ability use is the low three bits).
    #[test]
    fn the_two_uses_are_separate() {
        let spell_only = 3 << 3;
        let ability_only = 3;
        let art = mask(None, Some(ty::ARTIFACT), &[], &[]);
        assert_eq!(art & 1 << spell_only, 0);
        assert_ne!(art & 1 << ability_only, 0);
        let cast = mask(Some(ty::ARTIFACT), None, &[], &[]);
        assert_ne!(cast & 1 << spell_only, 0);
        assert_eq!(cast & 1 << ability_only, 0);
    }

    /// CR 205.3, 106.6: a spell subtype restriction is class `64 + k` for the
    /// subtype at index `k` of the program's list; a spell of that subtype
    /// admits it, one of another does not, and an ability never does.
    #[test]
    fn a_subtype_class_reads_the_spells_subtypes() {
        let list = [7u16, 9];
        let subs = [9u16, 0, 0, 0];
        let spell = mask(Some(ty::CREATURE), None, &subs, &list);
        assert_ne!(spell & 1u128 << 65, 0, "subtype 9 is at index 1");
        assert_eq!(spell & 1u128 << 64, 0);
        assert_eq!(mask(Some(ty::CREATURE), None, &[7], &list) & 1u128 << 65, 0);
        assert_eq!(
            mask(None, Some(ty::CREATURE), &subs, &list) & 1u128 << 65,
            0
        );
    }

    /// The eight codes of `gx_ir::mana::Use`, in its order.
    #[test]
    fn the_groups_read_their_types() {
        assert!(!group(0, !0));
        assert!(group(1, 0));
        assert!(group(2, ty::CREATURE) && !group(2, ty::ARTIFACT));
        assert!(group(3, ty::ARTIFACT) && !group(3, ty::LAND));
        assert!(group(4, ty::PLANESWALKER));
        assert!(group(5, ty::SORCERY) && group(5, ty::INSTANT) && !group(5, ty::CREATURE));
        assert!(group(6, ty::LAND) && !group(6, ty::CREATURE));
        assert!(group(7, ty::LAND) && !group(7, ty::ARTIFACT));
    }
}
