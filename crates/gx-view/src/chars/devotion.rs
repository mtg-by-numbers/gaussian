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
use crate::ce::part::{Program, copy_val, zone_bit};
use crate::derive::View;
use gx_prog::spell::{FlexKind, FlexPip, Pips};
use gx_state::zone;
use gx_state::zone::status as slot_status;

/// The mana symbols of the colours in `mask` (WUBRG bits 0 to 4) in the mana
/// cost of the permanent in slot `si`, whose `chars` entry is `e` (CR 700.5,
/// 700.5a, 707.2, 708.2).
pub fn symbols(prog: &dyn Program, f: &Facts<'_>, e: &ChEntry, si: usize, mask: u8) -> u32 {
    let (mut card, mut face) = (copy_val::card(e.copy), copy_val::face(e.copy));
    // Wrong rule the scenario crate turns on (docs/hld/16-scenarios.md): devotion
    // reads the slot's own card, before any copy effect.
    if gx_state::mutant::on("devotion-before-copy")
        && let Some(s) = f.slots.get(si)
    {
        (card, face) = (s.card, s.face);
    }
    of_card(prog, (card, face), mask)
}

/// The mana symbols of the colours in `mask` in the mana cost of face `face` of
/// card `card` (CR 700.5); none for a face-down permanent (CR 708.2).
pub fn of_card(prog: &dyn Program, (card, face): (u16, u8), mask: u8) -> u32 {
    let has = |colour: u8| u32::from(mask >> colour & 1);
    let Some((cost, flex)) = cost_of(prog, (card, face)) else {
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

/// The mana cost of the permanent whose `chars` entry is `e`, as its copiable values give it (CR
/// 202.1, 707.2): its plain symbols and its hybrid and Phyrexian ones; `None` for a face-down
/// permanent and one with no mana cost (CR 708.2, 202.1b).
pub fn mana_cost<'p>(prog: &'p dyn Program, e: &ChEntry) -> Option<(Pips, &'p [FlexPip])> {
    cost_of(prog, (copy_val::card(e.copy), copy_val::face(e.copy)))
}

/// The mana cost of face `face` of card `card`; `None` for a face-down permanent (CR 708.2).
fn cost_of(prog: &dyn Program, (card, face): (u16, u8)) -> Option<(Pips, &[FlexPip])> {
    let spell = prog
        .spell(card, face)
        .filter(|_| face & copy_val::PROFILE == 0)?;
    Some((spell.cost, prog.flex_pips(card, face)))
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
