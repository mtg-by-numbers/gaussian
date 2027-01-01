//! `gx-core::control::admit` which units of mana may pay a cost (CR 106.6, 601.2g, 601.2h).
//!
//! A unit of restriction class c pays only when bit c of a payment's `admit` mask is set (`crate::mana`, class
//! 0 always). This file computes the mask: the classes whose restriction the payment satisfies (CR 106.6,
//! 106.6a). One judge ([`masks`]) answers for a listing, for a payment and for a harness.
//!
//! - Classes 1 to 63 are the pair of uses `gx-compile::routine::mana::class` codes in six bits: the spell use in
//!   bits 3 to 5, the ability use in bits 0 to 2, each one of the eight [`group`] codes of card types. The
//!   source of an ability is a permanent on the battlefield (CR 109.2), but for code 1, any source, which is
//!   one in any zone (cycling in a hand, CR 702.29a).
//! - Classes 64 to 127 are the rows of the program's table (`Program::mana_only`, `gx_prog::mana_only`): a
//!   filter of the spells, one of the sources of abilities, and the other costs (Ward, a `PAY_COST`, a
//!   turn-face-up, a combat tax: CR 116.2b, 118.12, 708.7), which are of no activated ability and which mana
//!   for spells or abilities alone never pays.
//! - Mana for spells of the type its source chose has the rank of the type for its class ([`typed_bits`]).
//!
//! With `Program::has_restricted_mana` false the answer is 0 after that one flag: all units admitted.
//!
//! Cost: absent, one program flag per payment frame or listing test. Present, one test of each of the eight
//! uses per payment, at its total, and one filter test for each row of the program's table, which is empty for
//! a program whose restricted mana names only card types. Structural recovery: the loop could be cut to the
//! classes the pool and the supply hold (their keys), which needs the supply at hand (`autopay`).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::{Ability, Pips};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer, Program};

mod masks;
pub use masks::{ability_mask, cost_mask, frame_mask};

use super::{Ctx, FrameKind, FrameRef, GameStore, StepError};

/// The card type bits of the signature (02-signature order) a group reads.
mod ty {
    pub const ARTIFACT: u16 = 1;
    pub const CREATURE: u16 = 1 << 3;
    pub const INSTANT: u16 = 1 << 6;
    pub const LAND: u16 = 1 << 8;
    pub const PLANESWALKER: u16 = 1 << 11;
    pub const SORCERY: u16 = 1 << 13;
}

/// Whether a use `code` (`gx-compile::routine::mana::class`) admits an object of card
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

/// Whether an ability use `code` (`gx-compile::routine::mana::class`) admits an
/// activated ability whose source has card types `types` and is on the
/// battlefield iff `on_bf` (CR 106.6, 109.2, 602.2b): `Use::Any` (1) admits
/// abilities in any zone (e.g., cycling in hand, CR 702.29a), while card-type
/// uses describe permanents on the battlefield only.
pub const fn ability_group(code: u8, types: u16, on_bf: bool) -> bool {
    match code {
        1 => true,
        _ if !on_bf => false,
        _ => group(code, types),
    }
}

/// The type classes (1 to 63) a spell of card types `spell` is admitted by, or
/// else an ability whose source has card types `ability`: a class is a pair of
/// codes, the spell use in bits 3 to 5 and the ability use in bits 0 to 2, so
/// the answer is whole rows of eight for a spell and whole columns for an
/// ability. Eight tests, not one for each class.
const fn type_classes(spell: Option<u16>, ability: Option<u16>, on_bf: bool) -> u64 {
    let (mut out, mut code) = (0u64, 0u8);
    while code < 8 {
        match (spell, ability) {
            (Some(t), _) if group(code, t) => out |= 0xFF << (8 * code),
            (None, Some(t)) if ability_group(code, t, on_bf) => {
                out |= 0x0101_0101_0101_0101 << code;
            }
            _ => {}
        }
        code += 1;
    }
    // Neither is a class of mana ([`crate::mana::any`]): 0 is unrestricted, 56 for land spells.
    out & crate::mana::any::BARE as u64
}

/// The classes that pay a cost of no spell and no ability (CR 106.6): `cost`, for what the key `key` says
/// (`crate::marks::routine`, CR 116.2, 118.12) of the object in `slot`. 0 with no restricted mana.
#[inline(always)]
pub(crate) fn cost_only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, key): (u16, u16),
    cost: &Pips,
) -> u128 {
    if !cx.env.restricted_mana {
        return 0;
    }
    let v = cx.d.view();
    let of = cx.g.regions().slots.get(usize::from(slot));
    let prog = cx.env.derive.prog;
    let types = of.map_or(0, |s| masks::object(s, slot, Some(&v)).kinds(prog).0);
    cost_mask(prog, masks::other_costs(key, types, cost))
}

/// Whether the spell `o` passes `f` as it is on the stack (CR 106.6, 613.1): the judge of what mana is for also says
/// what mana does something to. Its characteristics are derived (`Ctx::pull`).
pub(crate) fn spell_passes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    f: &gx_prog::filter::Filter,
) -> bool {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    gx_state::store::resolve(cx.g.regions().slots, o)
        .and_then(|i| cx.g.regions().slots.get(usize::from(i)).copied())
        .is_some_and(|s| masks::object(&s, o.slot, Some(&v)).passes(prog, f))
}

/// The controller of the spell `o`, and its card types and subtypes, and whether it has every creature type, as it is
/// on the stack (CR 613.1, 702.73a, 708.2a).
pub(crate) fn spell_kinds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Option<(u8, (u16, gx_prog::filter::ObjectSubtypes, bool))> {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    let i = gx_state::store::resolve(cx.g.regions().slots, o)?;
    let s = *cx.g.regions().slots.get(usize::from(i))?;
    Some((
        s.controller(),
        masks::object(&s, o.slot, Some(&v)).kinds(prog),
    ))
}

/// The `admit` argument for a cost to attack or block (CR 508.1h, 509.1d),
/// which is no spell and no ability ([`cost_mask`]).
#[inline(always)]
pub(super) fn combat_tax<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> u128 {
    if gx_state::mutant::on("mana-prohibition-tax-ignored") {
        return 0;
    }
    if gx_state::mutant::on("mana-restriction-pays-a-tax") {
        return crate::mana::any::BARE;
    }
    if !cx.env.restricted_mana {
        return 0;
    }
    cost_mask(cx.env.derive.prog, gx_prog::mana_only::cost::OTHER)
}

/// The mask bits of mana limited to creature spells of the type its source
/// chose (`crate::mana::typed`; CR 106.6, 205.3m, 702.73a) for a creature spell
/// (or, with `ability`, an ability of a creature) of printed or current
/// subtypes `subs`, every creature type when `all`: 0 for a program without such
/// mana; without a kind bit, which only a row of `Program::typed_mana` pays, for an object that
/// is no creature (a Kindred spell is no creature spell). More than five creature types is a capacity stall.
pub fn typed_bits(
    prog: &dyn Program,
    types: u16,
    subs: &[u16],
    all: bool,
    ability: bool,
) -> Result<u128, StepError> {
    // The wrong engine takes a Kindred spell of a creature type for a creature spell.
    let creature = types & ty::CREATURE != 0 || gx_state::mutant::on("chosen-mana-pays-kindred");
    // CR 106.6: a row may name spells and sources that are no creatures.
    if !prog.chosen_type_mana() || !creature && prog.typed_mana().is_empty() {
        return Ok(0);
    }
    use crate::mana::typed::{ABILITY, SPELL};
    let kind = creature.then_some(if ability { ABILITY } else { SPELL });
    let ranks = subs.iter().map(|&id| prog.creature_rank(id));
    let asks = crate::mana::typed::asks(prog.typed_mana_asks());
    let bits = crate::mana::typed::bits(ranks, all, kind);
    bits.map(|b| b | asks).ok_or_else(|| {
        StepError::Stall(gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::TypedMana,
            need: crate::mana::typed::PLACES as u32 + 1,
            free: crate::mana::typed::PLACES as u32,
        })
    })
}

/// The mask bits of the ability of a creature of card types `types` and creature
/// types `subs` (`all`: every one): on the battlefield [`typed_bits`] of an
/// ability, elsewhere the same ranks with both kind bits, which only mana that
/// pays an ability in any zone takes (CR 109.2c, 113.7, 602.2b). 0 for a
/// non-creature, and on a stall for more than five types.
pub fn typed_source(
    prog: &dyn Program,
    types: u16,
    subs: &[u16],
    all: bool,
    on_bf: bool,
) -> Result<u128, StepError> {
    // The wrong engine reads an ability in any zone as one of a permanent.
    if !on_bf && gx_state::mutant::on("chosen-mana-any-zone-lost") {
        return Ok(0);
    }
    let m = typed_bits(prog, types, subs, all, true)?;
    // The wrong engine treats a card in a hand like a permanent.
    let off = !on_bf && !gx_state::mutant::on("chosen-mana-ability-zone-ignored");
    Ok(if off && m >> crate::mana::typed::ABILITY & 1 != 0 {
        m | 1u128 << crate::mana::typed::SPELL
    } else {
        m
    })
}

/// The classes that pay for an ability of the object in `slot`, whichever it is: [`listing`] of no one ability.
pub(super) fn source_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u128, StepError> {
    ability_of(cx, slot, None)
}

/// The mask the ability of the object in `slot` pays: its zone (CR 109.2), and what it is now, a changeling's
/// every creature type included (CR 702.73a, 106.6). Propagates a `Chars` stall (D5).
fn ability_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: Option<&Ability<'_>>,
) -> Result<u128, StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return Ok(0);
    };
    let of = masks::object(s, slot, Some(&cx.d.view()));
    if of.entry.is_none() {
        return Ok(0);
    }
    let costs = ab.map_or(0, |ab| {
        masks::ability_costs(prog, ab.effect.routine, &ab.cost)
    });
    let of = masks::Of { costs, ..of };
    masks::source_mask(prog, &of, masks::on_battlefield(s, r.n))
}

/// The `admit` argument for a cast listing candidate `(slot, card, face)` of `seat` (or
/// `Some(profile)` for a face-down cast): what the spell would pay with on the stack
/// ([`masks::mask_of`]).
#[inline]
pub(super) fn spell_to_be<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    face_down: Option<u8>,
) -> u128 {
    if !cx.env.restricted_mana {
        return 0;
    }
    to_be_slow(cx, seat, (slot, card, face), face_down)
}

#[cold]
#[inline(never)]
fn to_be_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    down: Option<u8>,
) -> u128 {
    let entry = super::cast::costmods::as_spell(cx, seat, (slot, face), down);
    let (prog, x, given) = (cx.env.derive.prog, cx.x_value, cx.given_flashback);
    let r = cx.g.regions();
    let s = r.slots.get(usize::from(slot));
    let from = s.and_then(|s| Some((crate::target::code_of(s.zone, r.n)?, s.owner())));
    let costs = match down {
        Some(_) => 0,
        None => masks::spell_costs(prog, (card, face), from.map(|f| f.0), &[]),
    };
    let of = masks::Of {
        at: (card, face),
        down,
        entry,
        // The spell to be has no record of what is given to it, but for the flashback it is cast with.
        spill: &[],
        flashback: given,
        by: seat,
        from,
        commander: s.is_some_and(gx_view::chars::is_commander),
        x,
        costs,
    };
    // More than five creature types admits none here, and the cast reports the stall.
    masks::mask_of(prog, &of).unwrap_or(0)
}

/// The `admit` argument for the payment the `Cast` or `Activate` frame `f`
/// makes or tests: its spell's or its source's card types decide which
/// restricted units pay (CR 106.6a); a cost-only `Activate` frame (Ward, a
/// `PAY_COST`, a turn-face-up) is no activated ability and any other frame
/// admits none (CR 116.2b, 118.12, 708.7). And how a cast lets mana be spent
/// (CR 609.4b, [`crate::mana::any`]).
#[inline(always)]
pub(super) fn admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<u128, StepError> {
    let how = match f.kind {
        FrameKind::Cast => super::cast::spent_as(cx, f)?,
        _ => 0,
    };
    if !cx.env.restricted_mana {
        return Ok(how);
    }
    Ok(how | admit_slow(cx, f)?)
}

#[cold]
#[inline(never)]
fn admit_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<u128, StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let r = cx.g.regions();
    let game = (r.n, &*r.slots, &*r.frames);
    frame_mask(cx.env.derive.prog, game, Some(&cx.d.view()), f, cx.x_value)
}

/// The `admit` argument for a listing's affordability test of the ability `ab` of the object in `slot`.
#[inline(always)]
pub(super) fn listing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: Option<&Ability<'_>>,
) -> Result<u128, StepError> {
    let _ = seat;
    if !cx.env.restricted_mana {
        return Ok(0);
    }
    listing_slow(cx, slot, ab)
}

#[cold]
#[inline(never)]
fn listing_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: Option<&Ability<'_>>,
) -> Result<u128, StepError> {
    ability_of(cx, slot, ab)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A class of spells alone is admitted for no ability, and the reverse (CR 106.6).
    #[test]
    fn the_two_uses_are_separate() {
        let (spell, ability) = (3 << 3, 3);
        let of_ability = type_classes(None, Some(ty::ARTIFACT), true);
        assert_eq!((of_ability >> spell & 1, of_ability >> ability & 1), (0, 1));
        let of_spell = type_classes(Some(ty::ARTIFACT), None, true);
        assert_eq!((of_spell >> spell & 1, of_spell >> ability & 1), (1, 0));
        assert_eq!(of_spell & 1, 0, "class 0 is in no mask");
    }

    /// CR 109.2, 702.29a: off the battlefield only the ability of any source is admitted.
    #[test]
    fn a_card_type_is_one_of_a_permanent() {
        assert_eq!(type_classes(None, Some(!0), false) & 0xFF, 1 << 1);
    }

    /// The eight codes of `gx-compile::routine::mana::class`, in its order.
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

    /// Rows and columns give what one test for each class gives (CR 106.6).
    #[test]
    fn type_classes_are_each_class_tested() {
        for t in 0..=u16::MAX {
            for (spell, ability, on_bf) in [
                (Some(t), None, true),
                (Some(t), Some(!t), false),
                (None, Some(t), true),
                (None, Some(t), false),
                (None, None, true),
            ] {
                let classes = (0..64u8).filter(|&c| crate::mana::any::BARE >> c & 1 != 0);
                let each = classes.filter(|&c| match (spell, ability) {
                    (Some(t), _) => group(c >> 3, t),
                    (_, Some(t)) => ability_group(c & 7, t, on_bf),
                    _ => false,
                });
                let want = each.fold(0u64, |m, c| m | 1 << c);
                assert_eq!(type_classes(spell, ability, on_bf), want, "{t:#x}");
            }
        }
    }
}
