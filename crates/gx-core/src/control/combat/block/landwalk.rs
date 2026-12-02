//! Landwalk helpers for `gx-core::control::combat::block` (CR 702.14a, 702.14c).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Landwalk".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::status;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::super::Unit;
use crate::control::{Ctx, GameStore};

/// The program's basic land subtype ids and mask of nonzero entries, or zeros
/// when the program has no landwalk face.
pub(super) fn basic_land_filter(prog: &dyn gx_view::ce::part::Program) -> ([u16; 5], u8) {
    if !prog.has_landwalk() {
        return ([0; 5], 0);
    }
    let basic = prog.basic_land_subtypes();
    let mask = basic
        .iter()
        .enumerate()
        .fold(0u8, |m, (i, &id)| m | u8::from(id != 0) << i);
    (basic, mask)
}

/// Basic land type bits (0..=4) slot `p` contributes when `seat` controls it
/// as a phased-in land (CR 205.3, 613.1d, 702.14c, 702.26b).
pub(super) fn land_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: usize,
    seat: u8,
    basic: &[u16; 5],
) -> u8 {
    const LAND: u16 = 1 << 8;
    if cx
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
    if e.controller() != seat || chars::types(&e) & LAND == 0 {
        return 0;
    }
    let mut mask = 0u8;
    for id in chars::subtypes(prog, &e) {
        if id != 0 {
            for (i, &bid) in basic.iter().enumerate() {
                if id == bid {
                    mask |= 1 << i;
                }
            }
        }
    }
    mask
}

/// CR 702.14c: whether attacker `a` can't be blocked because the defending
/// player controls a land with a basic land type (`lands`, bits 0..=4) its
/// face has landwalk for (702.14a). Printed landwalk only: the face is the
/// one whose abilities the attacker has (`chars::ability_face`), and an
/// attacker that lost all abilities (613.1f) has none; `lands` is built once
/// per declaration from `chars` (205.3, 613.1d), so a type-changing effect
/// counts.
pub(super) fn landwalked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    lands: u8,
) -> bool {
    if lands == 0 {
        return false;
    }
    let prog = cx.env.derive.prog;
    let si = usize::from(a.obj.slot);
    let Some(s) = cx.g.regions().slots.get(si).copied() else {
        return false;
    };
    let v = cx.d.view();
    let walks = chars::get(&v, si)
        .filter(|e| e.flags & ch_flag::LOST_ALL == 0)
        .and_then(|_| chars::ability_face(prog, chars::copies(v.ce_orders), &s, v.chars, si))
        .map_or(0, |(card, face)| prog.face(card, face).landwalk);
    walks & lands != 0
}
