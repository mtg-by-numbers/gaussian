//! `gx-view::chars::devotion`: the mana symbols of a set of colours in a
//! permanent's mana cost, and a seat's devotion to those colours (CR 700.5),
//! read from the committed `chars` and shared by the op path (`GET #PIPS`,
//! `gx-core::exec::each`) and the cast path (a spell that costs less for its
//! caster's devotion, `gx-core::control::cast::affinity`).
//!
//! A mana cost is a copiable value (CR 707.2), so a copy counts the symbols
//! of the cost it took. A symbol counts once when it is of any colour in the
//! mask, a hybrid symbol of two of them too (CR 700.5); a generic or colourless symbol never
//! counts; a face-down permanent and a token with no cost count none (CR
//! 708.2).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{ChEntry, Facts, field, sig, sig_of};
use crate::ce::part::{Program, copy_val, layout, zone_bit};
use crate::derive::View;
use gx_prog::spell::{FlexKind, FlexPip, Pips};
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone;
use gx_state::zone::status as slot_status;

/// The mana symbols of the colours in `mask` (WUBRG bits 0 to 4) in the mana
/// cost of the permanent in slot `si`, whose `chars` entry is `e` (CR 700.5,
/// 700.5a, 707.2, 708.2).
pub fn symbols(prog: &dyn Program, f: &Facts<'_>, e: &ChEntry, si: usize, mask: u8) -> u32 {
    let mut v = e.copy;
    // Wrong rule the scenario crate turns on (docs/hld/16-scenarios.md): devotion
    // reads the slot's own card, before any copy effect.
    if gx_state::mutant::on("devotion-before-copy")
        && let Some(s) = f.slots.get(si)
    {
        v = copy_val::pack(s.card, s.face, 0);
    }
    let has = |colour: u8| u32::from(mask >> colour & 1);
    let Some((cost, flex)) = mana_cost(prog, f.patches, v) else {
        return 0;
    };
    let mut n: u32 = (0..5u8)
        .map(|k| has(k) * cost.get(usize::from(k)).map_or(0, |&n| u32::from(n)))
        .sum();
    // Wrong rule the scenario crate turns on: a hybrid symbol counts for each colour.
    let twice = gx_state::mutant::on("devotion-counts-hybrid-twice");
    for p in flex {
        n += match p.kind {
            FlexKind::Hybrid | FlexKind::HybridPhyrexian if twice => has(p.a) + has(p.b),
            FlexKind::Hybrid | FlexKind::HybridPhyrexian => has(p.a) | has(p.b),
            FlexKind::TwoGeneric | FlexKind::Phyrexian => has(p.a),
        };
    }
    n
}

/// The mana cost of the permanent whose copiable values are `v` (CR 202.1, 707.2): its plain symbols
/// and its hybrid and Phyrexian ones; `None` for one with no mana cost ([`cost_face`]).
pub fn mana_cost<'p>(
    prog: &'p dyn Program,
    patches: &[Patch],
    v: u32,
) -> Option<(Pips, &'p [FlexPip])> {
    let (card, face) = cost_face(prog, patches, v)?;
    Some((prog.spell(card, face)?.cost, prog.flex_pips(card, face)))
}

/// The card and face whose mana cost the permanent with copiable values `v` has: a prototyped one's is the
/// prototype's (CR 719.3b), a bestowed or flipped one's its card's own (CR 702.103b, 710.1c). `None` for a
/// permanent with no mana cost (CR 202.1b): face down (CR 708.2), or a copy whose exception takes it (CR 707.9b).
pub fn cost_face(prog: &dyn Program, patches: &[Patch], v: u32) -> Option<(u16, u8)> {
    let (card, face) = (copy_val::card(v), copy_val::face(v));
    if face & copy_val::PROFILE != 0 {
        return None;
    }
    // Engine point (CR 702.103b): wrong, a bestowed permanent's mana cost is its bestow cost.
    let own = face == 1
        && matches!(prog.layout(card), layout::BESTOW | layout::FLIP)
        && !gx_state::mutant::on("bestowed-cost-is-its-bestow");
    let face = if own { 0 } else { face };
    let v = copy_val::pack(card, face, copy_val::patch(v));
    // Engine point (CR 707.9b): wrong, the copy has the mana cost its exception takes.
    let patches = if gx_state::mutant::on("copy-keeps-the-cost-it-lost") {
        &[]
    } else {
        patches
    };
    (!super::copy::face_of_patched(prog, patches, v).no_cost).then_some((card, face))
}

/// Seat `seat`'s devotion to the colours of `mask` (CR 700.5): the
/// [`symbols`] of the permanents it controls on the battlefield, phased in;
/// 0 for a seat that has left the game (CR 800.4a).
pub fn of_seat(prog: &dyn Program, f: &Facts<'_>, v: &View<'_>, seat: u8, mask: u8) -> u32 {
    if seat < 8 && f.left & (1u8 << seat) != 0 {
        return 0;
    }
    // Wrong rule the scenario crate turns on: every player's permanents count.
    let any_controller = gx_state::mutant::on("devotion-reads-any-controller");
    let mut n = 0u32;
    for &si in zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n)) {
        let si = usize::from(si);
        if f.slots
            .get(si)
            .is_none_or(|s| s.status & slot_status::PHASED_OUT != 0)
        {
            continue;
        }
        let Some(e) = super::get(v, si) else {
            continue;
        };
        if field(sig_of(&e), sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD
            || (e.controller() != seat && !any_controller)
        {
            continue;
        }
        n = n.saturating_add(symbols(prog, f, &e, si, mask));
    }
    n
}
