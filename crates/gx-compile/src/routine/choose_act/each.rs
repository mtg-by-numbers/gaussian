//! `gx-compile::routine::choose_act::each`: `Effect::ChooseEach`, one permanent
//! is chosen for each player of a set and every pick is then acted on at once
//! (CR 608.2d, 101.4, 800.4a).
//!
//! | `chooser` | Ops |
//! |---|---|
//! | `Seat` | `FOR_EACH_SEAT rS` (every live seat, or every live opponent, in turn order from the active seat); `CHOOSE_OBJ rT, f, rS`, `f` the set with the loop's player read from `rS`; `SET_OP sP, sT, #2`; `NEXT` |
//! | `Controller` | once per opponent offset `i` of the table: `CHOOSE_OBJS` by the controller of the set with `Controller(OpponentSeat(i))` and the loop's player read as that opponent, exactly one; `SET_OP sP, s0, #2` |
//!
//! Then `MOVE_SET sP` or one batch of the act over `sP` (`choose_act::act_on`).
//! Refusals: `engine:choose each in a mana ability`, `... in a batch` (a
//! suspension would split it, D4), `engine:choose each set`, `... controller
//! over every player` and `... beside a set register`.

use super as choose_act;
use super::super::{Compiled, Text, bound_count, filter_ref, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseEach, EachChooser, EachSeats};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_prog::filter::seats;

/// Most opponents a game has (`gx-encode::view::MAX_SEATS` less one): the
/// offsets a controller's pick list per opponent is unrolled over.
const OPPONENTS: u8 = 7;

/// Compiles `Effect::ChooseEach(x)` into `t`.
pub(super) fn line(x: &ChooseEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choose each in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose each in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = &x.set
    else {
        return Err("engine:choose each set".into());
    };
    let moved = choose_act::moved_to(x.act, c)?;
    // CR 701.26, 608.2d: an untap offers only tapped permanents, a tap untapped ones.
    let filter = &choose_act::pick_filter(x.act, filter);
    let mark = t.next;
    let picks = sacrifice::free_set(t, "choose each")?;
    // `CHOOSE_OBJS` delivers to `s0`, so the controller's picks wait in `s1`.
    let picks = if x.chooser == EachChooser::Controller {
        if x.seats != EachSeats::Opponents {
            return Err("engine:choose each controller over every player".into());
        }
        if picks != 0 || sacrifice::names_set(t, 1) {
            return Err("engine:choose each beside a set register".into());
        }
        1
    } else {
        picks
    };
    t.lines.push(format!("SET_OP s{picks}, s{picks}, #0"));
    match x.chooser {
        EachChooser::Seat => by_seat(x, filter, picks, c, t)?,
        EachChooser::Controller => by_controller(x.binding, filter, picks, mark, c, t)?,
    }
    t.next = mark;
    if let Some((zone, cause)) = moved {
        crate::routine::results::capture(picks, true, t)?;
        t.lines.push(format!(
            "MOVE_SET s{picks}, #{zone}, #{}",
            u16::from(cause) | t.this_way.lki_flag()
        ));
        crate::routine::results::record_this_way_reg(t, picks);
        return crate::routine::linked::moved(picks, zone, t);
    }
    choose_act::act_on(x.act, x.chooser == EachChooser::Controller, picks, t)?;
    t.next = mark;
    Ok(())
}

/// Each seat of the loop picks among what it controls: the loop's player is
/// read from the seat register `rS`.
fn by_seat(
    x: &ChooseEach,
    filter: &Filter,
    picks: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let tmp = sacrifice::free_set(t, "choose each")?;
    let s = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    let body = t.next;
    let f = bound_count::own_pick(filter, x.binding, s)?;
    let f = filter_ref(c, &f, t)?;
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): the
    // ability's controller chooses at every seat.
    let who = if crate::toggle::on("choose-each-controller-chooses") {
        "ctx.controller".to_string()
    } else {
        format!("r{s}")
    };
    let k = t.reg()?;
    sacrifice::after_word(k, (&who, 0), picks, c, t);
    t.lines.push(format!("CHOOSE_OBJ r{tmp}, {f}, r{k}"));
    t.lines.push(format!("SET_OP s{picks}, s{tmp}, #2"));
    c.regs = c.regs.max(t.next);
    t.next = body;
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    let code = match x.seats {
        EachSeats::All => seats::ALL,
        EachSeats::Opponents => seats::OPPONENTS,
    };
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    }
    Ok(())
}

/// The controller picks one permanent of each opponent, one pick list per
/// opponent offset (one past the opponents in the game matches nothing).
fn by_controller(
    binding: u8,
    filter: &Filter,
    picks: u8,
    mark: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Test-only wrong compile: the controller picks only among the first opponent's.
    let n = if crate::toggle::on("choose-each-first-opponent") {
        1
    } else {
        OPPONENTS
    };
    for i in 0..n {
        let rel = Relation::OpponentSeat(i);
        let f = Filter::AllOf(vec![
            bound_count::filter(filter, binding, rel),
            Filter::Controller(rel),
        ]);
        let f = filter_ref(c, &f, t)?;
        let seat = player(&PlayerRef::You, t)?;
        let (k, mask) = (t.reg()?, t.reg()?);
        super::super::operand::emit_choose_objs_word(
            k,
            &seat,
            1,
            1,
            gx_prog::op::choose_objs::PLAIN,
            c,
            t,
        );
        t.lines.push("SET_OP s0, s0, #0".into());
        t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
        t.lines.push(format!("SET_OP s{picks}, s0, #2"));
        c.regs = c.regs.max(t.next);
        t.next = mark;
    }
    Ok(())
}
