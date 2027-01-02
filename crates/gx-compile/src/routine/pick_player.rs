//! `gx-compile::routine::pick_player`: a player chosen as an instruction is followed
//! (CR 608.2d, 102.3), as routine ops: `CHOOSE_SEAT` over a mask of seats, and the
//! picked mask turned into a seat.
//!
//! The one compiler of that choice: the opponent of a clash (701.30b), of a pile
//! (700.3), and the player a text names later ([`bind`]). The engine drops who left
//! the game from the mask (800.4a), and asks nothing when no seat is left. "A player with the most life or tied for
//! most life" puts into the mask only those of whom it is true ([`those_who`]).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Refusal, Text, filter_ref, player};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::players::Seats;
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::choose_hand;

/// Seats in a mask.
const SEATS: u8 = 8;

/// A picked player.
pub(super) struct Pick {
    /// The register holding the picked seat's bit, 0 when nobody was left to pick.
    pub mask: u8,
    /// The register holding the picked seat.
    pub seat: u8,
    /// A scratch register, free to reuse.
    pub tmp: u8,
}

/// `chooser` picks one of `from` (every player, or the opponents of one). With the count of a register
/// `there` at 0 nobody is asked, as when no player is left.
fn pick(
    chooser: &PlayerRef,
    from: Among<'_>,
    there: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Pick, Refusal> {
    let Pick { mask, seat, tmp } = question(chooser, from, there, c, t)?;
    // The picked mask 2^s becomes the seat s: 7 less the seats whose bit is above it.
    t.lines.push(format!("LOAD r{seat}, #{}", SEATS - 1));
    for k in 1..SEATS {
        t.lines.push(format!("LT r{tmp}, r{mask}, #{}", 1u32 << k));
        t.lines.push(format!("SUB r{seat}, r{seat}, r{tmp}"));
    }
    Ok(Pick { mask, seat, tmp })
}

/// The players to choose from: a set, and what is asked of each of them beside it.
pub(super) type Among<'a> = (&'a PlayerSet, Option<&'a (u8, Cond)>);

/// The question of [`pick`], its last line, whose answer is the picked seat's bit: `seat` holds no seat yet.
pub(super) fn question(
    chooser: &PlayerRef,
    (from, only): Among<'_>,
    there: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Pick, Refusal> {
    // A choice inside an open batch would split it (D4).
    if t.batched {
        return Err("engine:chosen player in a batch".into());
    }
    let who = player(chooser, t)?;
    let but = excluded(from, t)?;
    let (mask, tmp, seat) = (t.reg()?, t.reg()?, t.reg()?);
    match only {
        Some(only) => those_who(from, only, (seat, tmp), c, t)?,
        None => candidates(seat, tmp, but, t),
    }
    if let Some(n) = there {
        t.lines.push(format!("MUL r{seat}, r{seat}, r{n}"));
    }
    // CHOOSE_SEAT's `who` packs the chooser, min 1 and max 1.
    t.lines.push(format!("LOAD r{tmp}, #256"));
    t.lines.push(format!("MUL r{tmp}, r{tmp}, #257"));
    t.lines.push(format!("ADD r{tmp}, r{tmp}, {who}"));
    t.lines
        .push(format!("CHOOSE_SEAT r{mask}, r{seat}, r{tmp}"));
    Ok(Pick { mask, seat, tmp })
}

/// Puts into `mask` the players of `from` of whom the condition is true (CR 608.2d): every seat is asked before the
/// choice, as the game is then, and one of whom it asks something that has no answer is left out.
fn those_who(
    from: &PlayerSet,
    (k, only): &(u8, Cond),
    (mask, tmp): (u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let seats = match from {
        PlayerSet::All => Seats::All,
        PlayerSet::Opponents(PlayerRef::You) => Seats::Opponents,
        _ => return Err("engine:chosen player set".into()),
    };
    let code = super::seats::code(seats);
    t.lines.push(format!("LOAD r{mask}, #0"));
    let mark = t.next;
    let s = t.reg()?;
    let head = super::players::open(t);
    let over = super::players::passed_over((*k, only), s, c, t)?;
    t.lines
        .push(format!("GET r{tmp}, r{s}, #{}", prop::SEAT_BIT));
    t.lines.push(format!("ADD r{mask}, r{mask}, r{tmp}"));
    let next = t.pc();
    super::flow::fill(t, over, format!("JUMP #{next}"));
    let line = |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    super::players::close(head, line, t);
    t.release(mark, c);
    Ok(())
}

/// The player `from` leaves out, if any.
fn excluded(from: &PlayerSet, t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    match from {
        PlayerSet::All => Ok(None),
        PlayerSet::Opponents(p) => player(p, t).map(Some),
        _ => Err("engine:chosen player set".into()),
    }
}

/// Every seat but `but`, as a mask in `dst`.
fn candidates(dst: u8, tmp: u8, but: Option<String>, t: &mut Text<'_>) {
    t.lines.push(format!("LOAD r{dst}, #255"));
    if let Some(p) = but {
        t.lines
            .push(format!("GET r{tmp}, {p}, #{}", prop::SEAT_BIT));
        let end = t.pc() + 2;
        t.lines.push(format!("JUMP_IF r{tmp}, #{end}"));
        t.lines.push(format!("LOAD r{tmp}, #0"));
        t.lines.push(format!("SUB r{dst}, r{dst}, r{tmp}"));
    }
}

/// Chance picks one of `from`, whom the instructions after this one name by `binding`:
/// nobody chooses (CR 608.2c). With nobody left the register is dead.
pub(super) fn bind_random(binding: u8, from: &PlayerSet, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:chosen player in a batch".into());
    }
    fresh(binding, t)?;
    let but = excluded(from, t)?;
    let (seat, tmp) = (t.reg()?, t.reg()?);
    candidates(seat, tmp, but, t);
    // The word of `CHOOSE_RANDOM`: the mask, and the mode in the top byte.
    let mode = u16::from(choose_hand::SEATS) << 8;
    t.lines.push(format!("LOAD r{tmp}, #{mode}"));
    for _ in 0..2 {
        t.lines.push(format!("MUL r{tmp}, r{tmp}, #256"));
    }
    t.lines.push(format!("ADD r{tmp}, r{tmp}, r{seat}"));
    t.lines.push(format!("CHOOSE_RANDOM r{seat}, #0, r{tmp}"));
    chosen(binding, seat, from, t);
    Ok(())
}

/// The player picked from `from` is in the register `seat`.
fn chosen(binding: u8, seat: u8, from: &PlayerSet, t: &mut Text<'_>) {
    t.picks.push((binding, seat));
    if matches!(from, PlayerSet::Opponents(PlayerRef::You)) {
        t.rivals.push(seat);
    }
}

/// A list inside another counts its instructions anew, so two choices can share a number,
/// and what comes after the inner list would read the wrong one.
fn fresh(binding: u8, t: &Text<'_>) -> Result<(), Refusal> {
    if t.picks.iter().any(|&(k, _)| k == binding) {
        return Err("engine:two chosen players".into());
    }
    Ok(())
}

/// The controller picks an opponent. The second answer is the line the caller patches
/// with a jump, taken when the mask is 0 (nobody left).
pub(super) fn opponent(c: &mut Compiled, t: &mut Text<'_>) -> Result<(Pick, usize), Refusal> {
    let you = PlayerRef::You;
    let p = pick(&you, (&PlayerSet::Opponents(you), None), None, c, t)?;
    let none = t.pc();
    t.lines.push(String::new());
    Ok((p, none))
}

/// `chooser` picks one of `from`, whom the instructions after this one name by
/// `binding`. With nobody to pick the register is dead, so an op that reads it does
/// nothing (CR 800.4a). So it is when the player would only gain control of `gains`, and nothing of
/// that is left: the choice could do nothing (CR 608.2d, 400.7).
pub(super) fn bind(
    binding: u8,
    chooser: &PlayerRef,
    (from, gains): (Among<'_>, Option<&ObjSet>),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    fresh(binding, t)?;
    let gains = gains.filter(|_| !crate::toggle::on("new-controller-of-nothing-is-chosen"));
    let there = gains
        .map(|set| {
            let n = t.reg()?;
            if let ObjSet::One(on) = set {
                let live = filter_ref(c, &super::seam::gain_control::there(*on), t)?;
                t.lines.push(format!("COUNT r{n}, {live}"));
            } else {
                let count = super::amount(&Value::Count(Box::new(cards(set))), c, t)?;
                t.lines.push(format!("LOAD r{n}, {count}"));
            }
            t.lines.push(format!("MIN r{n}, r{n}, #1"));
            Ok::<_, Refusal>(n)
        })
        .transpose()?;
    let Pick { mask, seat, .. } = pick(chooser, from, there, c, t)?;
    let at = t.pc();
    t.lines.push(format!("JUMP_IF r{mask}, #{}", at + 2));
    // No object is attached to nothing: a read with no value.
    t.lines
        .push(format!("GET r{seat}, r{mask}, #{}", prop::ATTACHED));
    // The wrong compile names the controller, whoever was picked.
    if crate::toggle::on("picked-player-is-you") {
        let you = player(&PlayerRef::You, t)?;
        t.lines.push(format!("LOAD r{seat}, {you}"));
    }
    chosen(binding, seat, from.0, t);
    Ok(())
}

/// The set `moved` without its tokens: one that has left the battlefield can't come back (CR 111.8).
fn cards(moved: &ObjSet) -> ObjSet {
    let card = Filter::Not(Box::new(Filter::Token));
    match moved {
        ObjSet::Moved(i) => ObjSet::MovedWhere(*i, Box::new(card)),
        ObjSet::MovedWhere(i, f) => {
            ObjSet::MovedWhere(*i, Box::new(Filter::AllOf(vec![(**f).clone(), card])))
        }
        set => set.clone(),
    }
}
