//! `gx-core::control::admit` which units of mana may pay a cost (CR 106.6, 601.2g, 601.2h).
//!
//! A unit of restriction class c pays only when bit c of a payment's `admit`
//! mask is set (`crate::mana`, class 0 always). This file computes the mask:
//! the classes whose restriction the payment satisfies (CR 106.6, 106.6a).
//! Classes 1 to 63 are the pair of uses `gx_ir::mana::ManaMore::class` codes
//! in six bits: the spell use in bits 3 to 5, the ability use in bits 0 to 2,
//! each one of the eight [`group`] codes. For a spell cast, the mask holds
//! each class whose spell use admits the spell's card types; for an ability
//! activated, each class whose ability use admits its source's (requiring the
//! source to be a permanent on the battlefield for every card-type or subtype
//! ability restriction, CR 109.2, while `Use::Any` admits abilities in any
//! zone such as cycling in hand, CR 702.29a), except a
//! cost-only frame (Ward, a `PAY_COST`, a turn-face-up), which pays a cost an
//! instruction makes and is no activated ability (CR 116.2b, 118.12, 708.7):
//! its mask holds only the prohibition classes (`MANA_SUB_PROHIBIT`: "can't be
//! spent to cast a nonartifact spell" bars spells alone), so an ability-only
//! restriction admits no unit for it.
//! Classes 64
//! to 127 are one spell subtype each, `64 + k` for the subtype id at index
//! `k` of the program's `Program::mana_subtypes` list (CR 205.3): the mask
//! holds such a class for a spell whose printed face has that subtype, and
//! for an ability only when its entry is flagged `gx_prog::spell::MANA_SUB_ABILITY`
//! and the source has the subtype (CR 106.6, 602.2b); an entry flagged `gx_prog::spell::MANA_SUB_CREATURE`
//! also needs the spell to be a creature spell (CR 106.6, 205.3: a Kindred
//! spell of the subtype is not one). With `Program::has_restricted_mana` false the answer
//! is 0 after that one flag: all units admitted, as before this file existed.
//!
//! Cost: absent, one program flag per payment frame or listing test.
//! Present, one test of each of the eight uses per payment, at its total (no
//! table, no allocation), and one pass
//! over the program's subtype list (`Program::mana_subtypes`), which is empty
//! for a program whose restricted mana names only card types. Structural
//! recovery: the loop could be cut to the classes the pool and the supply
//! hold (their keys), which needs the supply at hand (`autopay`).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::{Buffer, Program};

pub mod prop;

use super::{Ctx, FrameKind, FrameRef, GameStore, StepError};

const OBJ: usize = offset_of!(CastFrame, obj);
const FLAGS: usize = offset_of!(CastFrame, flags);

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

/// Whether an ability use `code` (`gx_ir::mana::Use::code`) admits an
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

/// The classes a payment admits: a spell of card types `spell` and printed
/// subtypes `subs`, or an ability of a battlefield permanent whose source has
/// `ability` (CR 106.6a, 109.2). Bit c is class c; class `64 + k` is the
/// subtype id `list[k]` of the program's restricted-mana subtypes
/// (`Program::mana_subtypes`).
pub fn mask(spell: Option<u16>, ability: Option<u16>, subs: &[u16], list: &[u16]) -> u128 {
    mask_with(spell, ability, true, subs, list, false, None)
}

/// Like [`mask`] for an activated ability whose source is on the battlefield
/// iff `on_bf` (CR 106.6, 109.2, 602.2b).
pub fn mask_ability(types: u16, on_bf: bool, subs: &[u16], list: &[u16]) -> u128 {
    mask_with(None, Some(types), on_bf, subs, list, false, None)
}

/// [`mask`] with optional changeling (`all_creature`) support via `prog`
/// (CR 702.73a, 604.3, 106.6).
fn mask_for(
    spell: Option<u16>,
    ability: Option<u16>,
    subs: &[u16],
    all_creature: bool,
    prog: &dyn Program,
) -> u128 {
    mask_with(
        spell,
        ability,
        true,
        subs,
        prog.mana_subtypes(),
        all_creature,
        Some(prog),
    )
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
    // Class 0 is unrestricted mana: no class of its own.
    out & !1
}

fn mask_with(
    spell: Option<u16>,
    ability: Option<u16>,
    on_bf: bool,
    subs: &[u16],
    list: &[u16],
    all_creature: bool,
    prog: Option<&dyn Program>,
) -> u128 {
    let mut out = u128::from(type_classes(spell, ability, on_bf));
    // The pair entries (card-type restrictions on sources of any zone) and the
    // subtype entries share the list.
    // A subtype restriction admits a spell whose face has the subtype (or
    // every creature type via changeling), and an ability only when its entry
    // is flagged `MANA_SUB_ABILITY` and the source is a permanent on the
    // battlefield with the subtype (CR 106.6, 109.2, 602.2b); `subs` are then
    // the source's.
    if spell.is_some() || ability.is_some() {
        for (k, &e) in list.iter().take(64).enumerate() {
            if e & gx_prog::spell::MANA_SUB_PAIR != 0 {
                if pair_admits(e, spell, ability, on_bf) {
                    out |= 1u128 << (64 + k as u32);
                }
                continue;
            }
            let id = entry_id(e);
            let creature_all = all_creature && prog.is_some_and(|p| p.is_creature_subtype(id));
            let has = id != 0 && (subs.contains(&id) || creature_all);
            let ok = match spell {
                Some(types) => has && entry_admits(e, types),
                None => (on_bf || entry_any_zone(e)) && has && entry_pays_ability(e),
            };
            if ok {
                out |= 1u128 << (64 + k as u32);
            }
        }
    }
    out
}

/// The subtype id of a `Program::mana_subtypes` entry, its flags cleared; 0 for
/// a pair entry, which names no subtype.
pub const fn entry_id(e: u16) -> u16 {
    if e & gx_prog::spell::MANA_SUB_PAIR != 0 {
        return 0;
    }
    e & !(gx_prog::spell::MANA_SUB_CREATURE
        | gx_prog::spell::MANA_SUB_ABILITY
        | gx_prog::spell::MANA_SUB_ANY_ZONE)
}

/// Whether a `Program::mana_subtypes` entry pays an ability whose source is in
/// any zone: flagged `MANA_SUB_ANY_ZONE` (CR 109.2c, 113.7, 602.2b).
pub fn entry_any_zone(e: u16) -> bool {
    e & gx_prog::spell::MANA_SUB_ANY_ZONE != 0 && !gx_state::mutant::on("mana-any-zone-ignored")
}

/// Whether a pair entry of `Program::mana_subtypes` (`MANA_SUB_PAIR`, its low six
/// bits a pair class) admits the payment: a spell by the spell use, or an
/// ability by the ability use, whose source is on the battlefield iff `on_bf`
/// unless the entry is flagged any-zone (CR 106.6, 109.2, 602.2b).
fn pair_admits(e: u16, spell: Option<u16>, ability: Option<u16>, on_bf: bool) -> bool {
    if prop::is_prop(e) {
        return false; // read by `prop::bits`, which sees the spell's colours
    }
    if e & gx_prog::spell::MANA_SUB_PROHIBIT != 0 {
        // A prohibition pays the spells its use names and every ability, in
        // any zone (CR 106.6, 118.12).
        return match (spell, ability) {
            (Some(t), _) => {
                group((e & 7) as u8, t) || gx_state::mutant::on("mana-prohibition-pays-any-spell")
            }
            (None, Some(_)) => !gx_state::mutant::on("mana-prohibition-ability-ignored"),
            _ => false,
        };
    }
    let class = (e & 63) as u8;
    match (spell, ability) {
        (Some(t), _) => group(class >> 3, t),
        (None, Some(t)) => ability_group(class & 7, t, on_bf || entry_any_zone(e)),
        _ => false,
    }
}

/// The classes a cost-only frame admits (Ward, a `PAY_COST`, a turn-face-up;
/// CR 116.2b, 118.12, 708.7): none of the "only" restrictions, but every
/// prohibition, which bars only spells (CR 106.6).
pub fn cost_only_mask(list: &[u16]) -> u128 {
    let mut out = 0u128;
    for (k, &e) in list.iter().take(64).enumerate() {
        let both = gx_prog::spell::MANA_SUB_PAIR | gx_prog::spell::MANA_SUB_PROHIBIT;
        if e & both == both && !gx_state::mutant::on("mana-prohibition-cost-ignored") {
            out |= 1u128 << (64 + k as u32);
        }
    }
    out
}

/// [`cost_only_mask`] of the running program, for a payment that is neither a
/// spell nor an ability (CR 106.6): a cost-only frame's test, a turn-face-up
/// (CR 116.2b) or a combat tax ([`combat_tax`]). 0 with no restricted mana.
#[inline(always)]
pub(super) fn cost_only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> u128 {
    if !cx.env.restricted_mana {
        return 0;
    }
    cost_only_mask(cx.env.derive.prog.mana_subtypes())
}

/// The `admit` argument for a cost to attack or block (CR 508.1h, 509.1d),
/// which is no spell and no ability: [`cost_only`].
#[inline(always)]
pub(super) fn combat_tax<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> u128 {
    if gx_state::mutant::on("mana-prohibition-tax-ignored") {
        return 0;
    }
    if gx_state::mutant::on("mana-restriction-pays-a-tax") {
        return u128::MAX;
    }
    cost_only(cx)
}

/// Whether a `Program::mana_subtypes` entry also pays an ability whose
/// source has its subtype: flagged `MANA_SUB_ABILITY` (CR 106.6, 205.3).
pub fn entry_pays_ability(e: u16) -> bool {
    e & gx_prog::spell::MANA_SUB_ABILITY != 0
        && !gx_state::mutant::on("mana-ability-subtype-ignored")
}

/// Whether a spell of card types `types` meets the card-type half of a
/// `Program::mana_subtypes` entry: a creature spell for one flagged
/// `MANA_SUB_CREATURE` (CR 106.6, 205.3), any spell else.
pub fn entry_admits(e: u16, types: u16) -> bool {
    e & gx_prog::spell::MANA_SUB_CREATURE == 0
        || types & ty::CREATURE != 0
        || gx_state::mutant::on("mana-subtype-creature-ignored")
}

/// The mask bits of mana limited to creature spells of the type its source
/// chose (`crate::mana::typed`; CR 106.6, 205.3m, 702.73a) for a creature spell
/// (or, with `ability`, an ability of a creature) of printed or current
/// subtypes `subs`, every creature type when `all`: 0 for a program without such
/// mana or an object that is no creature (a Kindred spell is no creature
/// spell). More than five creature types is a capacity stall.
pub fn typed_bits(
    prog: &dyn Program,
    types: u16,
    subs: &[u16],
    all: bool,
    ability: bool,
) -> Result<u128, StepError> {
    // The wrong engine takes a Kindred spell of a creature type for a creature spell.
    let creature = types & ty::CREATURE != 0 || gx_state::mutant::on("chosen-mana-pays-kindred");
    if !prog.chosen_type_mana() || !creature {
        return Ok(0);
    }
    let ranks = subs.iter().map(|&id| prog.creature_rank(id));
    crate::mana::typed::bits(ranks, all, ability).ok_or_else(|| {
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
    Ok(if off && m != 0 {
        m | 1u128 << crate::mana::typed::SPELL
    } else {
        m
    })
}

/// [`typed_source`] of the creature whose `chars` entry is `e`, for a readout: 0
/// with no entry or on a stall.
pub fn typed_ability(
    prog: &dyn Program,
    e: Option<&gx_state::store::d06_layers::ChEntry>,
    on_bf: bool,
) -> u128 {
    let Some(e) = e else {
        return 0;
    };
    let all = e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0;
    let subs = gx_view::chars::subtypes(prog, e);
    let types = gx_view::chars::types(e);
    typed_source(prog, types, &subs, all, on_bf).unwrap_or(0)
}

/// The mask the ability of the object in `slot` pays: its zone (battlefield
/// for permanent-type and subtype ability restrictions, CR 109.2), its card
/// types and, for a subtype class, its subtypes now, a changeling's every
/// creature type included (CR 702.73a, 106.6). Propagates a `Chars` stall (D5).
pub(super) fn source_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u128, StepError> {
    let on_bf = {
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return Ok(0);
        };
        s.zone == gx_state::zone::battlefield(r.n)
            || gx_state::mutant::on("mana-ability-zone-ignored")
    };
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let Some(e) = gx_view::chars::get(&cx.d.view(), usize::from(slot)) else {
        return Ok(0);
    };
    let all_creature = e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0;
    let subs = gx_view::chars::subtypes(prog, &e);
    let types = gx_view::chars::types(&e);
    let typed = typed_source(prog, types, &subs, all_creature, on_bf)?;
    Ok(typed
        | mask_with(
            None,
            Some(types),
            on_bf,
            &subs,
            prog.mana_subtypes(),
            all_creature,
            Some(prog),
        ))
}

/// The mask `slot`'s spell pays on the stack: respects face-down status
/// (CR 708.2a, 708.4) and layer-4 `ALL_CREATURE_TYPES` / changeling (CR 702.73a).
fn cast_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u128, StepError> {
    let Some(s) = cx.g.regions().slots.get(usize::from(slot)).copied() else {
        return Ok(0);
    };
    let prog = cx.env.derive.prog;
    if s.status & gx_state::zone::status::FACE_DOWN != 0
        || s.cast_as == gx_state::event::emit::cast_as::FACE_DOWN
    {
        return Ok(
            mask_for(Some(prog.face_down(s.down).types), None, &[], false, prog)
                | prop::bits(prog.mana_subtypes(), prop::Props::DOWN),
        );
    }
    let printed = prog.face(s.card, s.face);
    let subs = prog.subtypes(s.card, s.face);
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let entry = gx_view::chars::get(&cx.d.view(), usize::from(slot));
    let all_creature = if let Some(e) = &entry {
        e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0
    } else {
        printed.keywords & gx_view::chars::kw::CHANGELING != 0
    };
    Ok(typed_bits(prog, printed.types, &subs, all_creature, false)?
        | mask_for(Some(printed.types), None, &subs, all_creature, prog)
        | prop::spell_bits(prog.mana_subtypes(), entry.as_ref(), &printed))
}

/// The `admit` argument for a cast listing candidate `(card, face)` (or
/// `Some(profile)` for a face-down cast; CR 708.2a, 712.8c, 716.3a, 702.73a).
#[inline]
pub(super) fn listing_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (card, face): (u16, u8),
    face_down: Option<u8>,
) -> u128 {
    if !cx.env.restricted_mana {
        return 0;
    }
    listing_spell_slow(cx.env.derive.prog, (card, face), face_down)
}

#[cold]
#[inline(never)]
fn listing_spell_slow(prog: &dyn Program, (card, face): (u16, u8), face_down: Option<u8>) -> u128 {
    if let Some(profile) = face_down {
        let down = mask_for(Some(prog.face_down(profile).types), None, &[], false, prog);
        return down | prop::bits(prog.mana_subtypes(), prop::Props::DOWN);
    }
    let f = prog.face(card, face);
    let subs = prog.subtypes(card, face);
    let all_creature = f.keywords & gx_view::chars::kw::CHANGELING != 0;
    // A printed face has at most four types: never a stall.
    let typed = typed_bits(prog, f.types, &subs, all_creature, false).unwrap_or(0);
    typed
        | mask_for(Some(f.types), None, &subs, all_creature, prog)
        | prop::spell_bits(prog.mana_subtypes(), None, &f)
}

/// The `admit` argument for the payment the `Cast` or `Activate` frame `f`
/// makes or tests: its spell's or its source's card types decide which
/// restricted units pay (CR 106.6a); a cost-only `Activate` frame (Ward, a
/// `PAY_COST`, a turn-face-up) is no activated ability and any other frame
/// admits none (CR 116.2b, 118.12, 708.7).
#[inline(always)]
pub(super) fn admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<u128, StepError> {
    if !cx.env.restricted_mana {
        return Ok(0);
    }
    admit_slow(cx, f)
}

#[cold]
#[inline(never)]
fn admit_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<u128, StepError> {
    let o = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
    match f.kind {
        FrameKind::Cast => cast_mask(cx, o.slot),
        FrameKind::Activate => {
            // A cost-only frame pays a cost an instruction makes (Ward, a
            // `PAY_COST`, turning a face-down permanent face up): CR 106.6,
            // 116.2b, 708.7 and 118.12 make it no activated ability, so
            // ability-only restrictions never admit a unit for it.
            if cx.read(f.at as usize + FLAGS, 1) as u8 & super::activate::flag::COST_ONLY != 0 {
                return Ok(cost_only_mask(cx.env.derive.prog.mana_subtypes()));
            }
            source_mask(cx, o.slot)
        }
        _ => Ok(0),
    }
}

/// The `admit` argument for a listing's affordability test of `seat` for
/// the permanent or card in `slot`: `ab` is the ability tested, `None` for
/// a cast.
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
    match ab {
        None => cast_mask(cx, slot),
        Some(_) => source_mask(cx, slot),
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

    /// CR 106.6, 205.3: a flagged entry is a creature spell of the subtype,
    /// so a Kindred spell of it does not admit the class; an unflagged one does.
    #[test]
    fn a_flagged_subtype_class_needs_a_creature_spell() {
        let list = [9u16 | gx_prog::spell::MANA_SUB_CREATURE, 9];
        let subs = [9u16];
        let creature = mask(Some(ty::CREATURE), None, &subs, &list);
        assert_ne!(creature & 1u128 << 64, 0);
        assert_ne!(creature & 1u128 << 65, 0);
        let kindred = mask(Some(ty::INSTANT), None, &subs, &list);
        assert_eq!(kindred & 1u128 << 64, 0, "not a creature spell");
        assert_ne!(kindred & 1u128 << 65, 0, "still a spell of the subtype");
    }

    /// CR 106.6, 602.2b: an entry flagged `MANA_SUB_ABILITY` admits an ability
    /// whose source has the subtype and a spell of it; an unflagged one
    /// admits no ability, and a source of another subtype admits neither.
    #[test]
    fn a_flagged_subtype_class_admits_a_source_of_the_subtype() {
        let list = [9u16 | gx_prog::spell::MANA_SUB_ABILITY, 9];
        let source = mask(None, Some(ty::ARTIFACT), &[9], &list);
        assert_ne!(source & 1u128 << 64, 0);
        assert_eq!(
            source & 1u128 << 65,
            0,
            "an unflagged entry pays no ability"
        );
        assert_eq!(mask(None, Some(ty::ARTIFACT), &[7], &list) & 1u128 << 64, 0);
        assert_ne!(mask(Some(ty::CREATURE), None, &[9], &list) & 1u128 << 64, 0);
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

    /// CR 109.2, 106.6, 702.29a: off the battlefield (e.g., cycling an artifact
    /// card in hand), only `Use::Any` (code 1) admits an ability; permanent-type
    /// and subtype ability restrictions require the source to be on the battlefield.
    #[test]
    fn off_battlefield_ability_rejects_permanent_type_and_subtype_uses() {
        let list = [9u16 | gx_prog::spell::MANA_SUB_ABILITY];
        let all_types = ty::ARTIFACT | ty::CREATURE | ty::PLANESWALKER | ty::LAND;
        let off = mask_ability(all_types, false, &[9], &list);
        assert_ne!(off & (1u128 << 1), 0, "Use::Any admits off-battlefield");
        for code in 2u32..=7 {
            assert_eq!(
                off & (1u128 << code),
                0,
                "card-type ability use {code} must reject off-battlefield source"
            );
        }
        assert_eq!(
            off & (1u128 << 64),
            0,
            "subtype ability restriction must reject off-battlefield source"
        );

        let on = mask_ability(ty::ARTIFACT, true, &[9], &list);
        assert_ne!(on & (1u128 << 1), 0);
        assert_ne!(on & (1u128 << 3), 0, "artifact permanent on battlefield");
        assert_ne!(on & (1u128 << 64), 0, "subtype permanent on battlefield");
    }

    /// CR 109.2c, 113.7, 602.2b: a subtype entry flagged `MANA_SUB_ANY_ZONE`
    /// admits an ability whose source is off the battlefield; one without the
    /// flag does not, and the flag adds nothing else (the subtype is still read).
    #[test]
    fn an_any_zone_subtype_entry_skips_only_the_zone_test() {
        use gx_prog::spell::{MANA_SUB_ABILITY, MANA_SUB_ANY_ZONE};
        let list = [
            9u16 | MANA_SUB_ABILITY | MANA_SUB_ANY_ZONE,
            9 | MANA_SUB_ABILITY,
        ];
        let off = mask_ability(ty::ARTIFACT, false, &[9], &list);
        assert_ne!(off & 1u128 << 64, 0, "flagged: any zone");
        assert_eq!(off & 1u128 << 65, 0, "unflagged: the battlefield only");
        let other = mask_ability(ty::ARTIFACT, false, &[7], &list);
        assert_eq!(other & 1u128 << 64, 0, "a source of another subtype");
        let on = mask_ability(ty::ARTIFACT, true, &[9], &list);
        assert_ne!(on & 1u128 << 64, 0);
        assert_ne!(on & 1u128 << 65, 0);
        assert_eq!(entry_id(list[0]), 9);
    }

    /// CR 109.2c, 113.7, 602.2b, 106.6: a pair entry (artifact spell, artifact
    /// ability) flagged any-zone admits an artifact card's ability from a hand
    /// and an artifact spell, and no other type; without the flag it is the
    /// battlefield's. It names no subtype.
    #[test]
    fn an_any_zone_pair_entry_admits_the_pair_in_any_zone() {
        use gx_prog::spell::{MANA_SUB_ANY_ZONE, MANA_SUB_PAIR};
        let pair = 0b011_011u16;
        let list = [
            pair | MANA_SUB_PAIR | MANA_SUB_ANY_ZONE,
            pair | MANA_SUB_PAIR,
        ];
        assert_eq!(entry_id(list[0]), 0);
        let hand = mask_ability(ty::ARTIFACT, false, &[], &list);
        assert_ne!(hand & 1u128 << 64, 0, "an artifact card in a hand");
        assert_eq!(hand & 1u128 << 65, 0, "no flag: the battlefield only");
        assert_eq!(
            mask_ability(ty::LAND, false, &[], &list) & 1u128 << 64,
            0,
            "not an artifact"
        );
        let on = mask_ability(ty::ARTIFACT, true, &[], &list);
        assert_ne!(on & 1u128 << 64, 0);
        assert_ne!(on & 1u128 << 65, 0);
        let spell = mask(Some(ty::ARTIFACT), None, &[], &list);
        assert_ne!(spell & 1u128 << 64, 0);
        assert_ne!(spell & 1u128 << 65, 0);
        assert_eq!(mask(Some(ty::LAND), None, &[], &list) & 3u128 << 64, 0);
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
                let each = (1..64u8).filter(|&c| match (spell, ability) {
                    (Some(t), _) => group(c >> 3, t),
                    (_, Some(t)) => ability_group(c & 7, t, on_bf),
                    _ => false,
                });
                let want = each.fold(0u64, |m, c| m | 1 << c);
                assert_eq!(type_classes(spell, ability, on_bf), want, "{t:#x}");
            }
        }
    }

    /// A prohibition entry ("can't cast a nonartifact spell") admits an artifact spell, every
    /// ability and every cost-only frame, and no other spell (CR 106.6, 118.12).
    #[test]
    fn a_prohibition_pays_what_it_does_not_bar() {
        let list = [gx_prog::spell::MANA_SUB_PAIR | gx_prog::spell::MANA_SUB_PROHIBIT | 3];
        let bit = 1u128 << 64;
        assert_ne!(
            mask(Some(ty::ARTIFACT | ty::CREATURE), None, &[], &list) & bit,
            0
        );
        assert_eq!(mask(Some(ty::CREATURE), None, &[], &list) & bit, 0);
        assert_eq!(mask(Some(ty::INSTANT), None, &[], &list) & bit, 0);
        assert_ne!(mask(None, Some(ty::CREATURE), &[], &list) & bit, 0);
        assert_ne!(mask_ability(ty::LAND, false, &[], &list) & bit, 0);
        assert_eq!(cost_only_mask(&list), bit);
        // An "only artifact spells" pair entry is no prohibition.
        let only = [gx_prog::spell::MANA_SUB_PAIR | 3 << 3];
        assert_eq!(cost_only_mask(&only), 0);
    }
}
