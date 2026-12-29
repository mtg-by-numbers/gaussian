//! Landwalk helpers for `gx-core::control::combat::block` (CR 702.14a, 702.14b, 702.14c, 613.1f).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Landwalk".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::status;
use gx_view::chars::{self, ch_flag, kw, landwalk_variant as lv};
use gx_view::derive::Buffer;
use gx_view::sba_cand::{supertypes, ty};

use super::super::Unit;
use super::pairs::attacker_unit;
use crate::control::{Ctx, GameStore};

const TY_ARTIFACT: u16 = 1 << 0;
const TY_LAND: u16 = 1 << 8;
const SUP_SNOW: u8 = 1 << 3;

const BIT_NONBASIC: u16 = 1 << (4 + lv::NONBASIC as u32);
const BIT_LEGENDARY: u16 = 1 << (4 + lv::LEGENDARY as u32);
const BIT_SNOW: u16 = 1 << (4 + lv::SNOW as u32);
const BIT_DESERT: u16 = 1 << (4 + lv::DESERT as u32);
const BIT_SNOW_FOREST: u16 = 1 << (4 + lv::SNOW_FOREST as u32);
const BIT_SNOW_SWAMP: u16 = 1 << (4 + lv::SNOW_SWAMP as u32);
const BIT_ARTIFACT: u16 = 1 << (4 + lv::ARTIFACT as u32);
const BASIC_SUBTYPE_BITS: u16 = 0x1f | BIT_SNOW_FOREST | BIT_SNOW_SWAMP;

/// Expands one landwalk byte (bits 0..=4 basic WUBRG mask, bits 5..=7
/// non-basic variant code 1..=7) into its 12-bit land-predicate mask.
fn byte_to_mask(b: u8) -> u16 {
    let basic = u16::from(b & chars::LANDWALK_BASIC_MASK);
    let variant = b >> chars::LANDWALK_VARIANT_SHIFT;
    let extra = if variant == lv::NONE || gx_state::mutant::on("nonbasic-landwalk-ignored") {
        0
    } else {
        1u16 << (4 + u32::from(variant))
    };
    basic | extra
}

/// The 12-bit land-predicate mask attacker `a` has landwalk for: its printed
/// face byte (when it has not lost all abilities, CR 613.1f) OR every layer-6
/// granted landwalk byte in its spill chain (CR 702.14a, 613.1f, 613.7;
/// grants applied after a `RemoveAll` survive `LOST_ALL`, CR 113.10c).
fn attacker_walks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
) -> u16 {
    let prog = cx.env.derive.prog;
    let si = usize::from(a.obj.slot);
    let (r, (piles, _)) = cx.g.regions_piles();
    let Some(s) = r.slots.get(si) else {
        return 0;
    };
    let v = cx.d.view();
    let Some(e) = chars::get(&v, si) else {
        return 0;
    };
    let mut walks = if e.flags & ch_flag::LOST_ALL == 0 {
        chars::ability_faces(prog, (chars::copies(v.ce_orders), piles), s, v.chars, si)
            .fold(0, |walks, (card, face)| {
                walks | byte_to_mask(prog.face(card, face).landwalk)
            })
    } else {
        0
    };
    if e.granted != 0 && !gx_state::mutant::on("granted-landwalk-ignored") {
        for b in chars::granted_landwalks(v.chars_spill, e.spill, e.granted) {
            walks |= byte_to_mask(b);
        }
    }
    walks
}

/// The program's basic land subtype ids and the mask of land predicates any
/// attacker attacking `seat` (or a permanent `seat` controls) actually walks.
/// Returns `([0; 5], 0)` when no attacker has landwalk or none of its needed
/// subtypes exist in the program.
pub(super) fn needed_lands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> ([u16; 5], u16) {
    let mut want = 0u16;
    for row in 0..super::super::n_rows(cx.g) {
        if let Some(a) = attacker_unit(cx, row, seat)
            && a.any(kw::LANDWALK)
        {
            want |= attacker_walks(cx, &a);
        }
    }
    if want == 0 {
        return ([0; 5], 0);
    }
    if want & BASIC_SUBTYPE_BITS == 0 {
        return ([0; 5], want);
    }
    let basic = cx.env.derive.prog.basic_land_subtypes();
    let mut avail = !BASIC_SUBTYPE_BITS;
    for (i, &id) in basic.iter().enumerate() {
        if id != 0 {
            avail |= 1u16 << i;
        }
    }
    if basic[4] != 0 {
        avail |= BIT_SNOW_FOREST;
    }
    if basic[2] != 0 {
        avail |= BIT_SNOW_SWAMP;
    }
    (basic, want & avail)
}

/// Landwalk predicate bits slot `p` satisfies when `seat` controls it as a
/// phased-in land (CR 205.3, 205.4, 613.1d, 702.14b, 702.14c, 702.26b),
/// restricted to predicates still needed in `want`.
pub(super) fn land_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: usize,
    seat: u8,
    basic: &[u16; 5],
    want: u16,
) -> u16 {
    if want == 0
        || cx
            .g
            .regions()
            .slots
            .get(p)
            .is_none_or(|s| s.status & status::PHASED_OUT != 0)
    {
        return 0;
    }
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let Some(e) = chars::get(&v, p) else {
        return 0;
    };
    let types = chars::types(&e);
    if e.controller() != seat || types & TY_LAND == 0 {
        return 0;
    }
    let sup = supertypes(&e);
    let mut mask = 0u16;
    if want & BIT_NONBASIC != 0 && sup & ty::BASIC == 0 {
        mask |= BIT_NONBASIC;
    }
    if want & BIT_LEGENDARY != 0 && sup & ty::LEGENDARY != 0 {
        mask |= BIT_LEGENDARY;
    }
    if want & BIT_SNOW != 0 && sup & SUP_SNOW != 0 {
        mask |= BIT_SNOW;
    }
    if want & BIT_ARTIFACT != 0 && types & TY_ARTIFACT != 0 {
        mask |= BIT_ARTIFACT;
    }
    if want & (BASIC_SUBTYPE_BITS | BIT_DESERT) != 0 {
        let is_snow = sup & SUP_SNOW != 0;
        let check_desert = want & BIT_DESERT != 0;
        for id in chars::subtypes(prog, &e) {
            if id == 0 {
                continue;
            }
            for (i, &bid) in basic.iter().enumerate() {
                if id == bid {
                    mask |= 1u16 << i;
                    if is_snow && i == 4 {
                        mask |= BIT_SNOW_FOREST;
                    } else if is_snow && i == 2 {
                        mask |= BIT_SNOW_SWAMP;
                    }
                }
            }
            if check_desert && prog.subtype_name(id) == Some("Desert") {
                mask |= BIT_DESERT;
            }
        }
    }
    mask
}

/// CR 702.14c: whether attacker `a` can't be blocked because the defending
/// player controls a phased-in land matching any printed or layer-6 granted
/// landwalk predicate `a` has (CR 702.14a, 702.14b, 613.1d, 613.1f).
pub(super) fn landwalked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    lands: u16,
) -> bool {
    lands != 0 && attacker_walks(cx, a) & lands != 0
}

/// The land predicates a landwalk byte is about, for one a blocker passes over (CR 609.4, 702.14c).
pub(super) fn lands_of(byte: u8) -> u16 {
    byte_to_mask(byte)
}
