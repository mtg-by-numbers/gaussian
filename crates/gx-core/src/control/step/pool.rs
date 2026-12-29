//! `gx-core::control::step::pool`: unspent mana empties as a step ends (CR
//! 500.5, 106.4), except the types a seat's retained-mana rule keeps
//! (`gx_prog::player_rule::kind::RETAIN_MANA`) and the units that persist (CR 106.4, 611.2a):
//! `gx_prog::mana_rider::persists_turn` until the cleanup step's 514.2 turns them plain ([`wear`]),
//! `persists_combat` until the step that ends the combat phase does (CR 511.3). What would empty
//! becomes mana of another type while a rule of the seat says so, with what it carries (CR 614.1a).
//!
//! Cost: a pool that holds nothing emits nothing. A pool that holds something
//! pays one `Program::has_retain_mana` flag test; only a program with such a
//! rule walks the battlefield for it, once per full pool.

use gx_prog::mana_rider::{self as rider, persists_combat, persists_turn};
use gx_prog::player_rule::retain::BECOMES;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, StepError};
use crate::control::player_rules;

/// What a seat's rules do with its unspent mana as a step ends (CR 500.5).
#[derive(Clone, Copy, Default)]
struct Kept {
    /// The types it keeps, bit `t` for type `t` (W U B R G C).
    types: u8,
    /// The type that the rest becomes instead of being lost.
    becomes: Option<u8>,
}

/// What seat `s` keeps through a step end: the `n` of each of its retained-mana rules (CR 500.5).
fn kept<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: u8,
) -> Result<Kept, StepError> {
    // Wrong engine (scenario mutant): the rule is ignored.
    if !cx.env.derive.prog.has_retain_mana() || gx_state::mutant::on("retain-mana-ignored") {
        return Ok(Kept::default());
    }
    kept_types(cx, s)
}

/// [`kept`] in a program with such a rule.
#[cold]
#[inline(never)]
fn kept_types<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: u8,
) -> Result<Kept, StepError> {
    let (mut out, mut two) = (Kept::default(), false);
    player_rules::each(cx, s, gx_prog::player_rule::kind::RETAIN_MANA, |r| {
        match r.n.checked_sub(BECOMES) {
            None => out.types |= 1u8.checked_shl(u32::from(r.n)).unwrap_or(0),
            // Engine point (CR 614.1a): wrong, what would be lost is lost.
            Some(_) if gx_state::mutant::on("unspent-mana-does-not-change") => {}
            Some(t) => {
                two |= out.becomes.is_some_and(|b| b != t);
                out.becomes = Some(t);
            }
        }
    })?;
    // CR 616.1: which of two such rules changes the mana is its player's choice, which nothing asks for:
    // the game stops rather than choose.
    if two {
        return Err(StepError::Stall(gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::Pool,
            need: 2,
            free: 1,
        }));
    }
    Ok(out)
}

/// Whether a pool cell is mana the seat keeps: of a kept type, whatever it may be spent on and
/// whatever spending it does (CR 500.5, 106.6), or a persisting unit (CR 106.4, 611.2a), one that
/// persists until end of combat only while `combat` goes on (CR 511.3), and after it by a kept
/// type alone (the caller turns it plain). What is kept keeps its class.
fn keeps(cell: u32, types: u8, combat: bool) -> bool {
    let key = mana::key_of(cell);
    let class = mana::class(key);
    // Engine points (CR 500.5): wrong, a kept type does not count for a unit that persisted, or for one
    // with a restriction or a rider.
    let counts = match class {
        0 => true,
        c if persists_combat(c) => !gx_state::mutant::on("mana-combat-persist-kept-type-ignored"),
        _ => !gx_state::mutant::on("mana-restricted-kept-type-ignored"),
    };
    (persists_turn(class) && !gx_state::mutant::on("mana-persist-ignored"))
        || (persists_combat(class) && combat)
        || (counts && types & 1u8.checked_shl(u32::from(mana::ty(key))).unwrap_or(0) != 0)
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
    let Kept { types, becomes } = kept(cx, seat)?;
    // Wrong engines (scenario mutants): such mana goes with its step, or stays past combat.
    let combat = !gx_state::mutant::on("mana-combat-persist-ignored")
        && (!super::super::turn_end::combat_ends(cx, step)
            || gx_state::mutant::on("mana-combat-persist-past-combat"));
    let cells = crate::mana::pool(cx.g, seat);
    let stays = |c: &u32| mana::count(*c) != 0 && keeps(*c, types, combat);
    // CR 614.1a: what would be lost is of another type instead, and carries what it carried.
    let left = |c: &u32| match becomes {
        _ if stays(c) => Some(*c),
        Some(t) if mana::count(*c) != 0 => Some(of_type(*c, t)),
        _ => None,
    };
    if cells.iter().all(|c| left(c).is_none()) {
        cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
        return Ok(());
    }
    // As combat ends its units turn plain. Engine point (CR 511.3): wrong, they stay marked.
    let worn = |c: u8| {
        !combat && persists_combat(c) && !gx_state::mutant::on("mana-combat-persist-never-worn")
    };
    let same = |c: &u32| !worn(mana::class(mana::key_of(*c)));
    // Everything in the pool stays as it is: nothing empties.
    if cells
        .iter()
        .all(|c| mana::count(*c) == 0 || left(c) == Some(*c) && same(c))
    {
        return Ok(());
    }
    cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
    add_back(cx, b, seat, cells.iter().filter_map(left), worn)
}

/// The pool cell `c` as mana of type `t`, with its restriction, its rider and what else it is (CR 106.6).
fn of_type(c: u32, t: u8) -> u32 {
    // Engine point (CR 106.6): wrong, the mana loses what it carried.
    if gx_state::mutant::on("changed-mana-loses-its-restriction") {
        return c & !0x0FFF | (t as u32) << 8;
    }
    c & !0x0F00 | (t as u32) << 8
}

/// No row says where worn mana came from.
const NO_ROW: gx_state::journal::CapacityExceeded = gx_state::journal::CapacityExceeded {
    what: gx_state::journal::Capacity::Pool,
    need: 1,
    free: 0,
};

/// Adds each cell of `cells` back to `seat`'s emptied pool (the fold joins equal keys); a unit
/// of a persisting class that is `worn` turns plain (CR 511.3, 514.2), and still says where it came from
/// (CR 106.3; `gx_prog::mana_rider::Mark`).
fn add_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    seat: u8,
    cells: impl Iterator<Item = u32>,
    worn: impl Fn(u8) -> bool,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (riders, only) = (prog.mana_riders(), prog.mana_only());
    for c in cells {
        let mut key = mana::key_of(c);
        if !mana::of_type(mana::attr(key)) && worn(mana::class(key)) {
            let from = rider::from_of(riders, only, mana::class(key));
            let plain = rider::marked(riders, only, 0, from).ok_or(StepError::Stall(NO_ROW))?;
            key = key & !0xFF | u16::from(plain);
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
            |c: &u32| mana::count(*c) != 0 && persists_turn(mana::class(mana::key_of(*c)));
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
            persists_turn,
        )?;
    }
    Ok(())
}
