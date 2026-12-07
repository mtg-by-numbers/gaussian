//! `gx-core::control::step::pool`: unspent mana empties as a step ends (CR
//! 500.5, 106.4), except the types a seat's retained-mana rule keeps
//! (`gx_prog::player_rule::kind::RETAIN_MANA`).
//!
//! Cost: a pool that holds nothing emits nothing. A pool that holds something
//! pays one `Program::has_retain_mana` flag test; only a program with such a
//! rule walks the battlefield for it, once per full pool.

use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, StepError};
use crate::control::player_rules;

/// The mana types (bit `t` for type `t`, W U B R G C) seat `s` keeps through a
/// step end: the `n` of each of its retained-mana rules (CR 500.5).
fn kept<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: u8,
) -> Result<u8, StepError> {
    // Wrong engine (scenario mutant): the rule is ignored.
    if !cx.env.derive.prog.has_retain_mana() || gx_state::mutant::on("retain-mana-ignored") {
        return Ok(0);
    }
    let mut types = 0u8;
    for r in player_rules::active(cx, s, gx_prog::player_rule::kind::RETAIN_MANA)? {
        types |= 1u8.checked_shl(u32::from(r.n)).unwrap_or(0);
    }
    Ok(types)
}

/// Whether a pool cell is mana the seat keeps: unrestricted (class 0, CR
/// 106.6) and of a kept type.
fn keeps(cell: u32, types: u8) -> bool {
    let key = mana::key_of(cell);
    mana::class(key) == 0 && types & 1u8.checked_shl(u32::from(mana::ty(key))).unwrap_or(0) != 0
}

/// CR 500.5: unspent mana empties from each seat's pool as the step ends;
/// `EmptyPool` is emitted only for a pool that holds something that does not
/// stay. Mana a retained-mana rule keeps (CR 106.4) is added back, cell by
/// cell, after the pool empties.
pub(super) fn empty_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
) -> Result<(), StepError> {
    let n = cx.seats();
    for s in 0..n {
        let full =
            cx.g.regions()
                .seats
                .get(s)
                .is_some_and(|x| x.mana_pool.iter().any(|&v| v != 0));
        if !full {
            continue;
        }
        let seat = s as u8;
        let types = kept(cx, seat)?;
        if types == 0 {
            cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
            continue;
        }
        let cells = crate::mana::pool(cx.g, seat);
        // Everything in the pool stays: nothing empties.
        if cells
            .iter()
            .all(|&c| mana::count(c) == 0 || keeps(c, types))
        {
            continue;
        }
        cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
        for &c in cells
            .iter()
            .filter(|c| mana::count(**c) != 0 && keeps(**c, types))
        {
            let mut left = mana::count(c);
            while left > 0 {
                let step = left.min(255) as u8;
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(mana::key_of(c), step));
                cx.emit_with(&ev, &[])?;
                left -= u16::from(step);
            }
        }
    }
    Ok(())
}
