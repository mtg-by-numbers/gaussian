//! `gx-compile::routine::discard`: discarding cards (CR 701.9) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `AnyNumber` | `routine::m1p_choose` | 701.9b, 608.2d |
//! | `Cards { players, count }` | `DISCARD seat, n, #0` for one seat; `DISCARD ctx.controller, n, #1` for each player, `#2` for each opponent: one APNAP choice, then one batch | 701.9a, 701.9b, 101.4 |
//! | `Picked`, `AllBut`, `Objects` of a hand | `picked` | 608.2d, 609.3, 701.9a |
//! | `ChosenFromShown` | `shown` | 608.2d, 609.3, 701.20a, 701.9a |
//! | `Cards { .., random: true }` | the same with 4 added to the flag: `#4`, `#5`, `#6`; the cards are drawn, no one is asked | 701.9b, 101.4 |
//!
//! The op poses the discarding player's choice of exactly the number of cards
//! (the smaller of `n` and the hand), or discards the whole hand with no choice
//! when `n` reaches every card; the chosen cards are then discarded as one
//! batch (CR 701.9b, 101.3). A discard whose cards a later instruction reads
//! is `routine::discard_this_way`'s. Each player or opponent is one op, not a loop:
//! every seat chooses in APNAP order, then all discard together (CR 101.4). A
//! choice suspends the routine, so the op never sits in a batch (D4). A discard in a mana ability refuses `engine:discard in a mana ability`
//! (a mana ability resolves in its activation, where no choice is posed).

use super::{Compiled, Text, amount, each_obj, each_seat, filter_ref, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::discard::Discard;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;

pub(super) mod picked;
pub(super) use picked::hold_all_but;
mod shown;

/// `DISCARD`'s flag for "at random" (`gx-core::exec::discard::random`, CR 701.9b).
const RANDOM: u8 = 4;

/// `x` as "you may" asks it (CR 608.2d): one pick list whose empty answer is no, never a yes
/// or no first. `None` when `x` is not a pick of the controller's own cards of up to a number
/// or of one.
pub(super) fn may(x: &Discard, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    match x {
        Discard::Picked {
            player: who @ PlayerRef::You,
            filter,
            n,
            upto,
        } if *upto || *n == 1 => Some(picked::picked(*who, filter, (*n, true), c, t)),
        _ => None,
    }
}

/// Compiles a discard instruction `x` into `t`.
pub(super) fn line(x: &Discard, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (players, count, random) = match x {
        Discard::Cards {
            players,
            count,
            random,
        } => (players, count, random),
        // CR 608.2d: any number, the M1P-19 lane's.
        Discard::AnyNumber => return super::m1p::choose::discard_any(c, t),
        // CR 701.9a, 121.6c: discard the specific drawn or picked cards.
        Discard::Objects(s) => {
            let Some(r) = super::results::plain(s) else {
                return picked::matching(s, c, t);
            };
            if let Some(reg) = r.card(t) {
                t.lines.push(format!("DISCARD r{reg}, #0, #0"));
                return Ok(());
            }
            if let Ok(set_reg) = super::results::set_at(usize::from(r.k), false, t) {
                picked::waits(c, t)?;
                t.lines.push(format!("MOVE_SET s{set_reg}, #3, #4"));
                super::results::record_discard(t, false);
                return Ok(());
            }
            return Err("compile:discard objects set".into());
        }
        Discard::Picked {
            player,
            filter,
            n,
            upto,
        } => return picked::picked(*player, filter, (*n, *upto), c, t),
        Discard::AllBut { player, keep } => return picked::all_but(*player, keep, c, t),
        Discard::ChosenFromShown { .. } => return shown::line(x, c, t),
        // CR 608.2d, 609.3, 701.9a, 701.20a, 701.20e: reveal or look at `from`'s
        // hand, `chooser` picks `count` matching cards via one `CHOOSE_OBJS`
        // pick list, and `from` discards them in one batch.
        Discard::ChosenFromHand {
            chooser,
            from,
            filter,
            count,
            reveal,
        } => return chosen_from_hand(*chooser, *from, filter, *count, *reveal, c, t),
    };
    if c.in_mana_ability() {
        return Err("engine:discard in a mana ability".into());
    }
    // CR 608.2c: a later instruction reads the cards discarded this way.
    if t.this_way.read() {
        return super::discard_this_way::line(players, count, *random, c, t);
    }
    // The op draws from the hand as it stands, so it opens its own batch.
    if *random && t.batched {
        return Err("engine:discard random in a batch".into());
    }
    let n = amount(count, c, t)?;
    let draws = if *random { RANDOM } else { 0 };
    // Test-only wrong compile (CR 603.2c, 701.9b): each card is a discard of its own.
    if let (true, PlayerSet::One(_), Value::Fixed(k)) = (*random, players, count)
        && crate::toggle::on("random-discard-card-by-card")
    {
        for _ in 0..*k {
            each_seat(players, true, t, |s| format!("DISCARD {s}, #1, #{RANDOM}"))?;
        }
        return Ok(());
    }
    // CR 101.4: every seat chooses in APNAP order, then all discard at once:
    // one op with a flag, not a loop that discards seat by seat.
    let flag = match players {
        PlayerSet::All => 1,
        PlayerSet::Opponents(PlayerRef::You) => 2,
        PlayerSet::Opponents(_) | PlayerSet::OpponentsExcept(_) => {
            return Err("engine:opponents of another player".into());
        }
        PlayerSet::One(_) => {
            return each_seat(players, true, t, |s| format!("DISCARD {s}, {n}, #{draws}"));
        }
    };
    t.lines
        .push(format!("DISCARD ctx.controller, {n}, #{}", flag | draws));
    Ok(())
}

/// Compiles [`Discard::ChosenFromHand`] into `t` (CR 608.2d, 609.3, 701.9a,
/// 701.20a, 701.20e): reveals (or looks at) every card in `from`'s hand, poses
/// one `CHOOSE_OBJS` pick list to `chooser` over matching cards in that hand,
/// and discards the picks with `MOVE_SET s0, #3, #4` (`Cause::Discard`).
fn chosen_from_hand(
    chooser: PlayerRef,
    from: PlayerRef,
    filter: &Filter,
    count: u8,
    reveal: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:discard in a mana ability".into());
    }
    if t.batched {
        return Err("engine:chosen discard in a batch".into());
    }
    if t.this_way.read() {
        return Err("engine:chosen discard this way".into());
    }
    if count == 0 || count > 127 {
        return Err("engine:chosen discard count".into());
    }
    if !reveal && chooser != PlayerRef::You {
        return Err("engine:chosen discard look chooser".into());
    }
    // `CHOOSE_OBJS` writes its picks into `s0`: `with_s0` parks an earlier live
    // set there around the choice and restores it afterwards.
    let reg = sacrifice::with_s0("chosen discard", c, t, |c, t| {
        let mark = t.next;
        let from_seat = player(&from, t)?;
        let chooser_seat = player(&chooser, t)?;
        let f = filter_ref(c, filter, t)?;
        let hand = ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(from)),
            filter: Filter::Any,
        };
        each_obj(&hand, false, false, t, c, |o| {
            if reveal {
                format!("REVEAL {o}, #{}", super::library::look::reveal_mask())
            } else {
                format!("LOOK_AT {o}, {chooser_seat}")
            }
        })?;
        let (shift, base) = (c.words.len(), c.words.len() + 1);
        c.words.push(1u32 << 28);
        c.words.push(gx_prog::op::choose_objs::pack(
            count,
            count,
            gx_prog::op::choose_objs::HAND,
        ));
        let (w, mask) = (t.reg()?, t.reg()?);
        t.lines.push(format!("MUL r{w}, {from_seat}, k@F{shift}"));
        t.lines.push(format!("ADD r{w}, r{w}, {chooser_seat}"));
        t.lines.push(format!("ADD r{w}, r{w}, k@F{base}"));
        t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{w}"));
        c.regs = c.regs.max(t.next);
        t.next = mark;
        Ok(())
    })?;
    t.lines.push(format!("MOVE_SET s{reg}, #3, #4"));
    Ok(())
}
