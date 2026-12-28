//! `gx-front::lower::lanes::m1_t4_range`: the fixed, per-player and ranged target words
//! `m1_t4` spreads (CR 115.1, 115.1c, 115.3, 601.2c, 603.3d, 700.2c).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a `TargetSpec` with `count: Between { minimum: 1, maximum: m }`, both constants, `2 <= m <= 4`, no chooser, constraints or division, in a spell, activated or triggered ability, or a mode of a modal ability | one required target, then `m - 1` places `TargetKind::UpTo(base, k)`, `k` from 1, that continue its word: none may be left out before the first target, none repeats an earlier one | 601.2c, 115.3, 700.2c |
//! | a battlefield object `TargetSpec` with `count: PerPlayer { each: UpTo(Constant 1), players }`, `players` the controller's opponents (`OpponentsOf`) or `All`, plain chooser, constraints and division | 7 (`OpponentsOf`) or 8 (`All`) independent `UpTo(base, 0)` places, filtered by `Relation::You` (for `All`) and `Relation::OpponentSeat(0..7)` | 115.1c, 101.4, 601.2c |
//! | "any number of target ..." with the one constraint `DifferentOwners`, cards in graveyards | the 8 places of the row above: one of each player at most | 601.2c, 108.4a |
//!
//! A range word is the row "up to N other targets" already has, written by one spec. Every
//! reference to the word and to a later target is rewritten as for the other words of `m1_t4`.
//! Any other range is refused. A divided word is `m1_t5`'s.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_t4::{MAX_TARGETS, MAX_WORD};
use crate::json::Value;
use crate::lower::constant;
use crate::lower::total_word::apart;
use gx_ir::filter::Relation;

/// This lane has no hook: its readers are asked by name.
pub const HOOKS: Hooks = Hooks::NONE;

const OPPONENTS: [Relation; 7] = [
    Relation::OpponentSeat(0),
    Relation::OpponentSeat(1),
    Relation::OpponentSeat(2),
    Relation::OpponentSeat(3),
    Relation::OpponentSeat(4),
    Relation::OpponentSeat(5),
    Relation::OpponentSeat(6),
];

const ALL_SEATS: [Relation; 8] = [
    Relation::You,
    Relation::OpponentSeat(0),
    Relation::OpponentSeat(1),
    Relation::OpponentSeat(2),
    Relation::OpponentSeat(3),
    Relation::OpponentSeat(4),
    Relation::OpponentSeat(5),
    Relation::OpponentSeat(6),
];

/// Whether member `k` of spec `t` is absent, null or empty.
fn plain(t: &Value, k: &str) -> bool {
    t.get(k)
        .is_none_or(|v| v.is_null() || v.arr() == Some(&[]))
}


/// The count `n` of a fixed multi-target spec (`Exactly(Constant(n))`,
/// `2 <= n <= MAX_TARGETS`, plain chooser, constraints and distribute, CR 115.1,
/// 115.3, 601.2c) that `m1_t4` spreads into `n` required distinct slots.
pub(super) fn fixed_multi(t: &Value) -> Option<i64> {
    let n = constant(t.get("count")?.get("Exactly")?)?;
    ((2..=MAX_TARGETS as i64).contains(&n) && word_kind(t) && plain_word(t)).then_some(n)
}

/// The seat controller relations of a per-player "up to one target" object spec
/// (`Count::PerPlayer { each: UpTo(1), players }`, CR 115.1c, 101.4) that `m1_t4` lowers.
pub(super) fn per_player(t: &Value) -> Option<&'static [Relation]> {
    let buried = || {
        let zones = t.get("kind")?.get("Object")?.get("zones")?.arr()?;
        Some(matches!(zones, [z] if z.str() == Some("Graveyard")))
    };
    if t.get("count")?.str() == Some("AnyNumber") && apart(t) && buried()? && plain(t, "chooser") {
        // One of each graveyard at most: a card there never changes its owner. A permanent's
        // controller may change, and one of a player's place would be illegal for it (CR 608.2b).
        return plain(t, "distribute").then_some(&ALL_SEATS);
    }
    let pp = t.get("count")?.get("PerPlayer")?;
    let each_one = pp
        .get("each")
        .and_then(|e| e.get("UpTo"))
        .and_then(constant)
        == Some(1);
    let zones = t
        .get("kind")
        .and_then(|k| k.get("Object")?.get("zones")?.arr());
    let battlefield = matches!(zones, Some([z]) if z.str() == Some("Battlefield"));
    if !each_one || !battlefield || !plain_word(t) {
        return None;
    }
    let p = pp.get("players")?;
    match p.get("kind").and_then(Value::str) {
        Some("OpponentsOf")
            if p.get("args")
                .and_then(|a| a.get("kind"))
                .and_then(Value::str)
                == Some("AbilityController") =>
        {
            Some(&OPPONENTS)
        }
        Some("All") if plain(p, "args") => Some(&ALL_SEATS),
        _ => None,
    }
}

fn word_kind(t: &Value) -> bool {
    t.get("kind").is_some_and(|k| {
        k.get("Object").is_some() || matches!(k.str(), Some("Player" | "DamageRecipient"))
    })
}

/// No chooser, division or constraint but one [`shared`](crate::lower::total_word::shared) reads.
fn plain_word(t: &Value) -> bool {
    let free = plain(t, "constraints") || crate::lower::total_word::shared(t).is_some();
    plain(t, "chooser") && free && plain(t, "distribute")
}

/// The most targets of a plain range word this lane lowers (module table).
pub(super) fn range(t: &Value) -> Option<i64> {
    let b = t.get("count")?.get("Between")?;
    let (min, max) = (constant(b.get("minimum")?)?, constant(b.get("maximum")?)?);
    (min == 1 && (2..=MAX_WORD).contains(&max) && word_kind(t) && plain_word(t)).then_some(max)
}

/// The place of target `p` of a range word whose first target is `start`: its place in the
/// word when it may be left unchosen (CR 601.2c), and the earlier targets a required one
/// must differ from (CR 115.3).
pub(super) fn place(p: i64, start: u8) -> (Option<u8>, (u8, u8)) {
    // Scoped wrong lowerings (CR 601.2c, 115.3).
    if crate::toggle::on("range-exact-at-its-maximum") {
        return (None, if p > 0 { (start, start + p as u8) } else { (0, 0) });
    }
    if crate::toggle::on("range-place-may-repeat") && p > 0 {
        return (Some(0), (0, 0));
    }
    let required = p == 0 && !crate::toggle::on("range-minimum-zero");
    ((!required).then_some(p as u8), (0, 0))
}

