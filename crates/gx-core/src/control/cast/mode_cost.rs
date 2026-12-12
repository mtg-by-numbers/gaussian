//! `gx-core::control::cast::mode_cost`: the listing of a modal spell whose
//! modes each have a cost of their own (CR 601.3, 700.2h, 702.172a, 601.2f).
//!
//! The mode stage refuses a mode the seat cannot pay for, but only once the
//! cast began, so a spell with no payable mode would be a dead end. The
//! listing tests the printed cost with each feasible mode's cost added and
//! lists the spell when one passes. A pick that may choose no mode (a
//! budget, `ModePick::least` 0) takes the plain path. Cost: a spell that is
//! not modal pays one `Spell::modes` test; a modal one reads [`own`]; only
//! one with own costs comes here, out of line.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use gx_prog::spell::Spell;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::super::{Ctx, GameStore, StepError};
use super::{Listing, MAX_MODES, costmods, list_help, modes, origin};

/// Whether one of `spell`'s own-cost modes must be paid.
pub(super) fn own(prog: &dyn Program, spell: &Spell<'_>) -> bool {
    !prog.mode_costs(spell.routine).is_empty() && prog.mode_pick(spell.routine).least() >= 1
}

/// The listing of a spell that [`own`]s costs, else `None`: the printed cost plus each feasible mode's cost (CR
/// 700.2h), until one can be paid; the answer is the listing's for this card
/// and face. Flex pips and a commander's tax are not priced here (the mode stage still refuses).
#[cold]
#[inline(never)]
pub(super) fn list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    command: bool,
) -> Result<Option<bool>, StepError> {
    let prog = cx.env.derive.prog;
    if !cx.env.has_mode_costs || !own(prog, spell) {
        return Ok(None);
    }
    let costs = prog.mode_costs(spell.routine);
    // Wrong engine (scoped point `SpreeListedUnpayable`): no mode is priced.
    let free = gx_state::mutant::on("spree-listed-unpayable");
    let mut any = false;
    for m in 0..u32::from(spell.modes).min(MAX_MODES) {
        if !free && !modes::feasible_mode(cx, prog, spell, slot, seat, m, None)? {
            continue;
        }
        let mut with = *spell;
        let own = costs.get(m as usize).filter(|_| !free).unwrap_or(&[0; 8]);
        for (a, c) in with.additional.iter_mut().zip(own) {
            *a = a.saturating_add(*c);
        }
        if MODS {
            let opt = costmods::PayOpt {
                command,
                face_down: None,
                printed_cost: true,
            };
            any = costmods::pays(cx, memo, seat, (slot, card, face), &with, opt)?;
        } else {
            if !memo.has_pot() {
                memo.fill_pot(cx, seat)?;
            }
            let red = origin::listed_reduction(cx, seat, slot, (card, face))?;
            any = list_help::pays_plain(cx, memo, seat, (card, face), &with, &red)?;
        }
        if any {
            break;
        }
    }
    memo.paid = Some((card, face, any));
    Ok(Some(any))
}
