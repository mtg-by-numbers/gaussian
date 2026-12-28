//! `gx-compile::routine::pick_player`: a player chosen as an instruction is followed
//! (CR 608.2d, 102.3), as routine ops: `CHOOSE_SEAT` over a mask of seats, and the
//! picked mask turned into a seat.
//!
//! The one compiler of that choice: the opponent of a clash (701.30b), of a pile
//! (700.3), and the player a text names later ([`bind`]). The engine drops who left
//! the game from the mask (800.4a), and asks nothing when no seat is left.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, Text, player};
use gx_ir::filter::{PlayerRef, PlayerSet};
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

/// `chooser` picks one of `from` (every player, or the opponents of one).
pub(super) fn pick(
    chooser: &PlayerRef,
    from: &PlayerSet,
    t: &mut Text<'_>,
) -> Result<Pick, Refusal> {
    // A choice inside an open batch would split it (D4).
    if t.batched {
        return Err("engine:chosen player in a batch".into());
    }
    let who = player(chooser, t)?;
    let but = excluded(from, t)?;
    let (mask, tmp, seat) = (t.reg()?, t.reg()?, t.reg()?);
    candidates(seat, tmp, but, t);
    // CHOOSE_SEAT's `who` packs the chooser, min 1 and max 1.
    t.lines.push(format!("LOAD r{tmp}, #256"));
    t.lines.push(format!("MUL r{tmp}, r{tmp}, #257"));
    t.lines.push(format!("ADD r{tmp}, r{tmp}, {who}"));
    t.lines
        .push(format!("CHOOSE_SEAT r{mask}, r{seat}, r{tmp}"));
    // The picked mask 2^s becomes the seat s: 7 less the seats whose bit is above it.
    t.lines.push(format!("LOAD r{seat}, #{}", SEATS - 1));
    for k in 1..SEATS {
        t.lines.push(format!("LT r{tmp}, r{mask}, #{}", 1u32 << k));
        t.lines.push(format!("SUB r{seat}, r{seat}, r{tmp}"));
    }
    Ok(Pick { mask, seat, tmp })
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
pub(super) fn opponent(t: &mut Text<'_>) -> Result<(Pick, usize), Refusal> {
    let you = PlayerRef::You;
    let p = pick(&you, &PlayerSet::Opponents(you), t)?;
    let none = t.pc();
    t.lines.push(String::new());
    Ok((p, none))
}

/// `chooser` picks one of `from`, whom the instructions after this one name by
/// `binding`. With nobody to pick the register is dead, so an op that reads it does
/// nothing (CR 800.4a).
pub(super) fn bind(
    binding: u8,
    chooser: &PlayerRef,
    from: &PlayerSet,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    fresh(binding, t)?;
    let Pick { mask, seat, .. } = pick(chooser, from, t)?;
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
    chosen(binding, seat, from, t);
    Ok(())
}
