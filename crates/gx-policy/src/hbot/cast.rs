//! The cast stage of `hbot` (HB3): gorge's cast ranking (`bots/botpolicy/cast.go`,
//! `castScore`, `cardWorth`, `commandTax` and `chooseCast`), ported to this
//! crate's seat view and printed-facts table.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are tabled in [`super`]. Under auto-pay the priority list already offers
//! only the casts the seat's mana potential pays (CR 601.2g), so this stage
//! ranks the listed `CAST` codes and never asks whether one is affordable.
//!
//! # The rules
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | C1 creature worth | `30 + 4 x printed power` (gorge `CreatureBase` 30, `CreaturePower` 4) | a creature attacks every turn, so the body outranks a one-shot | 508.1 |
//! | C2 non-creature worth | `1 x printed mana value` (gorge `NonCreatureCMC` 1) | the biggest one-shot the pool pays is the bot's best guess at the bigger effect | 601.2 |
//! | C3 alternative cost | `+6` for another cast mode of the card, `+4` for a cast from another zone by a permission (gorge `Kicked` 6, `Flashback` 4) | the seat commits to the second use anyway, so the premium only breaks a tie inside one card class | 118.9 |
//! | C4 mana reserve | `+5 x reserve` when producible mana less the cast's cost stays at or above the reserve (gorge `ReserveScale` 5) | keep an answer up, but never refuse a clearly better cast | 601.2 |
//! | C5 a counter | never cast a counter (`COUNTER` bit) unless another seat's spell is on the stack | with no foreign spell it can only counter its own caster's spell | 701.5a, 405.1 |
//! | C6 command zone | worth minus `5 x casts x mana value` (gorge `CommanderTaxScale` 5), refused below zero, never held for the reserve | a recast must still be worth the taxed mana | 903.8 |
//! | C7 when | any main phase of the seat's own turn with an empty stack, and a response window on its own turn; an opponent's end step keeps `heuristic-v0`'s highest-mana-value instant | gorge casts in every priority window; nothing off the seat's own turn changes in this lane | 307.5, 513.1, 117.1a |
//! | C8 tie | the lowest listed index | nothing here draws | 117.3d |
//!
//! The default profile's hold threshold (`CastThreshold`, `MinInt32/2`) is
//! unreachable by the arithmetic, so no cast is ever held: every weight the
//! context features of `cast.go`'s `chooseCast` carry is 0 in
//! `DefaultCastWeights`, and this port adds no term for one. A card whose
//! printed facts the table does not hold scores as a non-creature of mana
//! value 0 (gorge's unreadable degenerate shape), never a crash; the table
//! reads the printed face 0, so an action naming another face is priced from
//! the front face.
//!
//! The command-zone cast count is `SeatFacts::commander_casts` (HB1a): the
//! seat's highest count over its commander slots, exactly the one commander's
//! count for a one-commander deck (CR 903.3) and an over-count for a partner
//! pair. The listed action carries no cost, so the tax is not read off it.
//!
//! The reserve counts the hand's and the command zone's instant-speed cards
//! (gorge's `Castable` set for a card that costs more than 0); the mana it is
//! measured against is the board's producible mana (proposal Q3: the pool plus
//! one from every untapped source), not the pool alone, because a cast is
//! offered here only when the potential pays it.

use gx_compile::layout::types::INSTANT;
use gx_core::legal::class;
use gx_encode::facts::kind;
use gx_encode::view::{Named, Place};
use gx_encode::{Pending, SeatView};
use gx_state::event::emit::cast_as;

use super::board::{Board, CastCard};
use crate::repeat::TurnHistory;

/// gorge `DefaultCastWeights.CreatureBase` (`bots/botpolicy/cast.go`).
const CREATURE_BASE: i32 = 30;
/// gorge `DefaultCastWeights.CreaturePower`: the worth of one printed power.
const CREATURE_POWER: i32 = 4;
/// gorge `DefaultCastWeights.NonCreatureCMC`: the worth of one mana value.
const NON_CREATURE_MV: i32 = 1;
/// gorge `DefaultCastWeights.Kicked`: the premium of another cast mode.
const KICKED: i32 = 6;
/// gorge `DefaultCastWeights.Flashback`: the premium of a second use from
/// another zone.
const FLASHBACK: i32 = 4;
/// gorge `DefaultCastWeights.ReserveScale`: the premium of one held mana.
const RESERVE_SCALE: i32 = 5;
/// gorge `DefaultCastWeights.CommanderTaxScale`: the price of one taxed mana.
const COMMAND_TAX_SCALE: i32 = 5;
/// The cast-as mode of a spell cast from its owner's graveyard by a flashback
/// permission (CR 702.34a), past the modes of `gx_state`'s [`cast_as`]
/// (`gx_core::control::cast::origin::FLASHBACK`).
const FLASHBACK_MODE: u8 = 8;
/// The cast-as mode of a spell cast from its owner's graveyard by a permission
/// at its own mana cost (CR 601.3, `gx_core::control::cast::origin::YARD`).
const YARD_MODE: u8 = 9;

/// The listed cast C1 to C8 pick (skipping any code `repeat` dropped at `key`),
/// or `None` when the rules refuse every one.
pub(super) fn choose(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    repeat: &TurnHistory,
    key: u64,
) -> Option<usize> {
    // C7: off the seat's own turn the stage keeps `heuristic-v0`'s end-step
    // rule, so behaviour off its own turn does not change in this lane.
    if v.active() != 0 {
        return instant(v, p, b, repeat, key);
    }
    let o = v.options(p).ok()?;
    // CR 903.8: the seat's highest command-zone cast count, the tax per cast.
    let casts = i32::from(v.seat_facts(0).commander_casts);
    let mut best: Option<(i32, usize)> = None;
    for (i, a) in o.iter().enumerate() {
        if a.class != class::CAST || repeat.is_banned_at(p, key, i) {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        // The board's candidate row, never a walk of the object list per
        // option; a candidate the fill did not keep (a table overflow, which
        // answers with the fallback before this ranking runs) scores as the
        // unreadable card.
        let row = b.cast_at(at);
        if row.is_some_and(|c| c.kind & kind::COUNTER != 0) && !b.foreign_spell {
            continue; // C5
        }
        let mut s = row.map_or(0, worth) + premium(a.mode);
        let in_cmd = row.is_some_and(|c| c.place == Place::Command);
        let mv = row.map_or(0, |c| i32::from(c.mv));
        if in_cmd {
            s -= COMMAND_TAX_SCALE * casts * mv; // C6
            if s < 0 {
                continue; // C6: the recast has priced itself out
            }
        } else if let Some(res) = reserve_bonus(b, mv) {
            s += res; // C4
        }
        if best.is_none_or(|(x, _)| s > x) {
            best = Some((s, i)); // C8: a tie keeps the lower index
        }
    }
    best.map(|(_, i)| i)
}

/// C4: the reserve bonus a cast of printed mana value `cost` earns, or `None`
/// when it does not keep the reserve. The reserve is inert with no
/// instant-speed card held; the mana it is measured against is the board's
/// producible mana (proposal Q3).
fn reserve_bonus(b: &Board, cost: i32) -> Option<i32> {
    let res = i32::from(b.reserve);
    if res == 0 || i32::from(b.producible) - cost < res {
        return None;
    }
    Some(res * RESERVE_SCALE)
}

/// C1 and C2: a creature's worth is its base plus its printed power, every
/// other card's its printed mana value.
fn worth(c: CastCard) -> i32 {
    if c.kind & kind::CREATURE != 0 {
        CREATURE_BASE + CREATURE_POWER * i32::from(c.power)
    } else {
        NON_CREATURE_MV * i32::from(c.mv)
    }
}

/// C3: the premium of a cast that is not the card's ordinary cast. A cast from
/// another zone by a permission (a flashback or yard cast) is gorge's
/// `Flashback` shape; every other cast-as mode is another cost for the same
/// card, gorge's `Kicked` shape.
fn premium(mode: u8) -> i32 {
    match mode {
        cast_as::NORMAL => 0,
        FLASHBACK_MODE | YARD_MODE => FLASHBACK,
        _ => KICKED,
    }
}

/// C7: `heuristic-v0`'s rule off the seat's own turn: the listed instant of
/// the highest mana value, the first listed on a tie (CR 513.1). The object's
/// current mana value and card types are the board's row, so the rule reads
/// the same facts `heuristic-v0` reads, without a per-option walk.
fn instant(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    repeat: &TurnHistory,
    key: u64,
) -> Option<usize> {
    let o = v.options(p).ok()?;
    let mut best: Option<(u8, usize)> = None;
    for (i, a) in o.iter().enumerate() {
        if a.class != class::CAST || repeat.is_banned_at(p, key, i) {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        let Some(row) = b.cast_at(at) else {
            continue;
        };
        if row.types & INSTANT == 0 {
            continue;
        }
        if best.is_none_or(|(mv, _)| row.mana_value > mv) {
            best = Some((row.mana_value, i));
        }
    }
    best.map(|(_, i)| i)
}
