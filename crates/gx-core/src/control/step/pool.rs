//! `gx-core::control::step::pool`: unspent mana empties as a step ends (CR
//! 500.5, 106.4), except the types a seat's retained-mana rule keeps
//! (`gx_prog::player_rule::kind::RETAIN_MANA`) and the units that persist (CR 106.4, 611.2a):
//! `gx_prog::mana_rider::PERSIST_CLASS` until the cleanup step's 514.2 turns them plain ([`wear`]),
//! `PERSIST_COMBAT_CLASS` until the step that ends the combat phase does (CR 511.3).
//!
//! Cost: a pool that holds nothing emits nothing. A pool that holds something
//! pays one `Program::has_retain_mana` flag test; only a program with such a
//! rule walks the battlefield for it, once per full pool.

use gx_prog::mana_rider::{PERSIST_CLASS, PERSIST_COMBAT_CLASS};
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
    kept_types(cx, s)
}

/// [`kept`] in a program with such a rule.
#[cold]
#[inline(never)]
fn kept_types<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: u8,
) -> Result<u8, StepError> {
    let mut types = 0u8;
    player_rules::each(cx, s, gx_prog::player_rule::kind::RETAIN_MANA, |r| {
        types |= 1u8.checked_shl(u32::from(r.n)).unwrap_or(0);
    })?;
    Ok(types)
}

/// Whether a pool cell is mana the seat keeps: unrestricted (class 0, CR
/// 106.6) and of a kept type, or a persisting unit (CR 106.4, 611.2a), one that
/// persists until end of combat only while `combat` goes on (CR 511.3), and after it as
/// plain mana does: by a kept type (CR 500.5; the caller turns it plain).
fn keeps(cell: u32, types: u8, combat: bool) -> bool {
    let key = mana::key_of(cell);
    let class = mana::class(key);
    // Engine point (CR 500.5): wrong, a kept type does not count for a unit that persisted.
    let plain = class == 0
        || class == PERSIST_COMBAT_CLASS
            && !gx_state::mutant::on("mana-combat-persist-kept-type-ignored");
    (class == PERSIST_CLASS && !gx_state::mutant::on("mana-persist-ignored"))
        || (class == PERSIST_COMBAT_CLASS && combat)
        || (plain && types & 1u8.checked_shl(u32::from(mana::ty(key))).unwrap_or(0) != 0)
}

/// CR 500.5: unspent mana empties from each seat's pool as the step ends;
/// `EmptyPool` is emitted only for a pool that holds something that does not
/// stay. Mana a retained-mana rule keeps (CR 106.4), and mana that persists
/// (CR 106.4, 611.2a), is added back, cell by cell, after the pool empties.
/// `step` is the step that ends.
pub(super) fn empty_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    step: u8,
) -> Result<(), StepError> {
    // Engine point (CR 703.4q): wrong, unspent mana stays as a step ends.
    if gx_state::mutant::on("mana-kept-across-steps") {
        return Ok(());
    }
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
        empty_pool(cx, b, step, s as u8)?;
    }
    Ok(())
}

/// [`empty_pools`] of `seat`, whose pool holds something.
#[inline(never)]
fn empty_pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    step: u8,
    seat: u8,
) -> Result<(), StepError> {
    let types = kept(cx, seat)?;
    // Wrong engines (scenario mutants): such mana goes with its step, or stays past combat.
    let combat = !gx_state::mutant::on("mana-combat-persist-ignored")
        && (!super::super::turn_end::combat_ends(cx, step)
            || gx_state::mutant::on("mana-combat-persist-past-combat"));
    let cells = crate::mana::pool(cx.g, seat);
    let stays = |c: &u32| mana::count(*c) != 0 && keeps(*c, types, combat);
    if !cells.iter().any(stays) {
        cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
        return Ok(());
    }
    // As combat ends its units turn plain. Engine point (CR 511.3): wrong, they stay marked.
    let worn = if combat || gx_state::mutant::on("mana-combat-persist-never-worn") {
        0
    } else {
        PERSIST_COMBAT_CLASS
    };
    let same = |c: &u32| worn == 0 || mana::class(mana::key_of(*c)) != worn;
    // Everything in the pool stays as it is: nothing empties.
    if cells
        .iter()
        .all(|c| mana::count(*c) == 0 || stays(c) && same(c))
    {
        return Ok(());
    }
    cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
    add_back(cx, b, seat, cells.iter().copied().filter(stays), worn)
}

/// Adds each cell of `cells` back to `seat`'s emptied pool (the fold joins equal keys); a unit
/// of the persisting class `worn` turns plain (CR 511.3, 514.2), 0 for none.
fn add_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    seat: u8,
    cells: impl Iterator<Item = u32>,
    worn: u8,
) -> Result<(), StepError> {
    for c in cells {
        let mut key = mana::key_of(c);
        if mana::class(key) == worn {
            key &= !0xFF;
        }
        let mut left = mana::count(c);
        while left > 0 {
            let step = left.min(255) as u8;
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, step));
            cx.emit_with(&ev, &[])?;
            left -= u16::from(step);
        }
    }
    Ok(())
}

/// CR 514.2: as the cleanup step's "until end of turn" effects end, each seat's persisting units
/// become plain mana, which the cleanup step's end empties. Mana made later in the cleanup step
/// (CR 514.3a) stays until the next cleanup's 514.2.
#[inline(always)]
pub(super) fn wear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    if gx_state::mutant::on("mana-persist-past-cleanup") {
        return Ok(());
    }
    for s in 0..cx.seats() {
        let cells = crate::mana::pool(cx.g, s as u8);
        let persists =
            |c: &u32| mana::count(*c) != 0 && mana::class(mana::key_of(*c)) == PERSIST_CLASS;
        if !cells.iter().any(persists) {
            continue;
        }
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(s as u8), &[])?;
        add_back(
            cx,
            b,
            s as u8,
            cells.iter().copied().filter(|c| mana::count(*c) != 0),
            PERSIST_CLASS,
        )?;
    }
    Ok(())
}
