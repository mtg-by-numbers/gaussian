//! `gx-compile::routine::discard_this_way`: "for each card discarded this way"
//! (CR 701.9a, 608.2c, 400.7j) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Discard::Cards { One(p), Fixed(n), random: false }` effect `i` that a later `Moved(i)` or `MovedWhere(i, f)` reads | `ADD rK, seat, #(n << 8)`; `CHOOSE_HAND sN, #0, rK`; `MOVE_SET sN, #3, #4`: the discarding player picks exactly `n` cards (every card when the hand holds fewer, CR 609.3) as one pick list, and one batch with cause discard puts them into their owners' graveyards, as `DISCARD` does; `sN` then holds the cards discarded, wherever a replacement sent them (CR 702.35a) | 701.9a, 701.9b, 101.3 |
//! | `Discard::Cards { One(p), Count(p's hand) }` ("discard your hand") | `SET_OP sN, sN, #0`; `FOR_EACH_OBJ ...; SET_ADD sN, r, #0; NEXT`; `MOVE_SET sN, #3, #4`: every card, no choice | 701.9a, 101.3 |
//! | `Discard::Cards { One(p), Fixed(1), random: true }` | `CHOOSE_RANDOM rK, any, seat`; `SET_OP sN, sN, #0`; `SET_ADD sN, rK, #0`; `MOVE_SET sN, #3, #4`: one card drawn from the hand, nobody asked; an empty hand leaves `rK` dead and the set empty | 701.9b |
//!
//! A card a replacement sent elsewhere (madness exiles it) was still
//! discarded, so it stays in the set (CR 702.35a, 701.9c) and a count, a sum
//! or a move over the set reads it wherever it now is (CR 400.7j), unlike a
//! mill's set, which also tests the graveyard (`mill_this_way`). A discard by several players, a count that is neither a
//! constant of 1 to 31 nor the hand, one in a batch (the choice suspends the
//! routine) or of more than one card at random refuse by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, each_obj, emit_choose_hand_word, filter_ref, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjSet, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::choose_hand;

/// The most cards one `CHOOSE_HAND` picks (bits 8-12 of its seat word).
const PICK_MAX: i32 = 31;
/// `MOVE_SET`'s zone operand: the owner's graveyard.
const GRAVEYARD: u8 = 3;
/// `MOVE_SET`'s cause operand: `Cause::Discard` (`gx-state::zone`).
const DISCARD: u8 = 4;

/// Compiles a discard by `players` of `count` cards that a later instruction
/// reads into `t` (module docs).
pub(super) fn line(
    players: &PlayerSet,
    count: &Value,
    random: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:discard this way in a batch".into());
    }
    let PlayerSet::One(who) = players else {
        return Err("engine:discard this way players".into());
    };
    let reg = sacrifice::free_set(t, "discard")?;
    // CR 701.9a: a discarded card goes to its owner's graveyard. Test-only
    // wrong compile: the move carries no discard cause, so no discard
    // watcher hears it (CR 603.2).
    let cause = if crate::toggle::on("discard-this-way-no-cause") {
        0
    } else {
        DISCARD
    };
    match count {
        // CR 701.9b: the card is drawn, nobody is asked.
        Value::Fixed(1) if random => {
            let any = filter_ref(c, &Filter::Any, t.st)?;
            let seat = player(who, t)?;
            let k = t.reg()?;
            t.lines.push(format!("CHOOSE_RANDOM r{k}, {any}, {seat}"));
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            t.lines.push(format!("SET_ADD s{reg}, r{k}, #0"));
        }
        _ if random => return Err("engine:discard random this way".into()),
        Value::Fixed(n) if (1..=PICK_MAX).contains(n) => {
            let any = filter_ref(c, &Filter::Any, t.st)?;
            let seat = player(who, t)?;
            let k = t.reg()?;
            let n = u8::try_from(*n).map_err(|_| "engine:discard this way count")?;
            emit_choose_hand_word(k, &seat, n, n, choose_hand::HAND, c, t);
            t.lines.push(format!("CHOOSE_HAND r{reg}, {any}, r{k}"));
        }
        Value::Count(s)
            if matches!(&**s, ObjSet::Zone { zone: Zone::Hand, players: Some(p), filter: Filter::Any | Filter::Card }
                if p == players) =>
        {
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            each_obj(s, true, false, t, c, |o| format!("SET_ADD s{reg}, {o}, #0"))?;
        }
        _ => return Err("engine:discard this way count".into()),
    }
    t.lines
        .push(format!("MOVE_SET s{reg}, #{GRAVEYARD}, #{cause}"));
    sacrifice::record_this_way(t);
    t.this_way.note_milled();
    t.this_way.note_discarded();
    if *who == gx_ir::filter::PlayerRef::You {
        t.this_way.note_yours();
    }
    Ok(())
}
