//! `gx-compile::routine::players::draws`: "each player draws up to N cards"
//! (CR 101.4, 608.2e, 121.2c): every seat names its number in turn order, then
//! the seats draw.
//!
//! | IR body | Ops |
//! |---|---|
//! | one `DrawUpTo { player: bound seat, n }` | `LOAD rA, #0`; `FOR_EACH_SEAT rS, #seats, #e`, the seat's `CHOOSE_VALUE rD`, `rD` times 8 once per seat number, `ADD rA, rA, rD`, `NEXT`; then `FOR_EACH_SEAT rS, #seats, #e2`, `rA` divided by 8 once per seat number, its lowest octal digit into `rD`, `DRAW rS, rD`, `NEXT` |
//!
//! `rA` holds one octal digit per seat (a number is at most `OPTION_MAX - 1`,
//! 7, and there are at most 8 seats), at the place of the seat's number, so a
//! seat that leaves after naming its number moves no other seat's (CR 800.4a).
//! The active player performs all of their draws first, then each other player
//! in turn order (CR 121.2c). Any other body keeps `players::line`'s loop.

use super::super::{Compiled, Text, draw_up_to};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::players::{ForEach, Seats};
use gx_prog::filter::seats;

// One octal digit holds every answer.
const _: () = assert!(gx_prog::op::OPTION_MAX <= 8);

/// Compiles `x` as one round of numbers and then the draws when its body has
/// that shape; `Ok(false)` leaves `x` to the loop of `players::line`.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    let [Effect::DrawUpTo { player, n }] = &x.body[..] else {
        return Ok(false);
    };
    // Wrong compile (scenario mutant, CR 101.4, 608.2e): each seat draws
    // before the next one names its number.
    if *player != PlayerRef::Bound(x.binding)
        || t.batched
        || crate::toggle::on("each-draw-up-to-in-turn")
    {
        return Ok(false);
    }
    let mark = t.next;
    let all = t.reg()?;
    t.lines.push(format!("LOAD r{all}, #0"));
    let s = t.reg()?;
    let body_mark = t.next;
    // The numbers.
    let head = open(t);
    let d = draw_up_to::ask(&format!("r{s}"), n, c, t)?;
    per_seat("MUL", d, s, t)?;
    t.lines.push(format!("ADD r{all}, r{all}, r{d}"));
    close(head, s, x.seats, t);
    t.release(body_mark, c);
    // The draws.
    let head = open(t);
    let (d, rest) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{d}, r{all}"));
    per_seat("DIV", d, s, t)?;
    t.lines.push(format!("DIV r{rest}, r{d}, #8"));
    t.lines.push(format!("MUL r{rest}, r{rest}, #8"));
    t.lines.push(format!("SUB r{d}, r{d}, r{rest}"));
    draw_up_to::draw(&format!("r{s}"), n, d, t);
    close(head, s, x.seats, t);
    t.release(mark, c);
    Ok(true)
}

/// The line [`close`] fills with the loop's head.
fn open(t: &mut Text<'_>) -> usize {
    let head = t.pc();
    t.lines.push(String::new());
    head
}

/// Ends the loop over `who` that [`open`] began at `head`, its seat in `s`.
fn close(head: usize, s: u8, who: Seats, t: &mut Text<'_>) {
    let code = match who {
        Seats::All => seats::ALL,
        Seats::Opponents => seats::OPPONENTS,
    };
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
}

/// `op r{d}, r{d}, #8` as many times as the number of the seat in `s`.
fn per_seat(op: &str, d: u8, s: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    let left = t.reg()?;
    t.lines.push(format!("LOAD r{left}, r{s}"));
    let at = t.pc();
    t.lines.push(format!("JUMP_IF_NOT r{left}, #{}", at + 4));
    t.lines.push(format!("{op} r{d}, r{d}, #8"));
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("JUMP #{at}"));
    Ok(())
}
