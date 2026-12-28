//! `gx-compile::routine::players::attacking`: "for each opponent, create a
//! token that enters attacking that player" (CR 508.4, 608.2c, 603.2c): one
//! token for each seat, all created as one batch, then each put onto the
//! attack at its own seat.
//!
//! | IR body | Ops |
//! |---|---|
//! | one `TokensEnter` that makes one token `Attacking(Some(Bound))` (or `AttackingOrWalker`) | `COLLECT_NEXT s0`; `FOR_EACH_SEAT` pushes each seat plus one on a base-16 list `l`; `BATCH_OPEN`; one `CREATE_TOKEN` per digit; `BATCH_CLOSE`; `FOR_EACH_IN o, s0`: the digit of the same list is the seat, `ENTER_ATTACKING o, seat` and, "or a planeswalker", `RESELECT o, #512`: the player it attacks and their planeswalkers |
//!
//! The tokens are in creation order, the order the list is popped in, so token
//! `i` attacks the `i`-th seat. One that a replacement adds is on the attack of the token it was added to
//! already (`gx-core::act::joins`), so the list says nothing to it. Any other body keeps `players::line`'s loop.

use super::super::{Compiled, Text, tokens};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::players::ForEach;
use gx_ir::tokens::EnterState;

/// `r{d}` = the low base-16 digit of `r{l}`, `r{l}` = the rest.
fn pop(t: &mut Text<'_>, l: u8, d: u8, q: u8) {
    t.lines.push(format!("DIV r{q}, r{l}, #16"));
    t.lines.push(format!("MUL r{d}, r{q}, #16"));
    t.lines.push(format!("SUB r{d}, r{l}, r{d}"));
    t.lines.push(format!("LOAD r{l}, r{q}"));
}

/// Compiles `x` as one batch of creations and one entering each when its body
/// has that shape; `Ok(false)` leaves `x` to the loop of `players::line`.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    // Wrong compile (scenario mutant, CR 603.2c): each seat's token is its own batch.
    if t.batched || crate::toggle::on("each-opponent-token-in-turn") {
        return Ok(false);
    }
    let me = PlayerRef::Bound(x.binding);
    let (k, walker) = match &x.body[..] {
        [Effect::TokensEnter(x)] => match x.state {
            EnterState::Attacking(Some(p)) if p == me => (&x.make, false),
            EnterState::AttackingOrWalker(p) if p == me => (&x.make, true),
            _ => return Ok(false),
        },
        _ => return Ok(false),
    };
    if !tokens::makes_one(k) || !c.adds.is_empty() {
        return Ok(false);
    }
    let code = super::super::seats::code(x.seats);
    const COLLECT: &str = "COLLECT_NEXT s0";
    if t.lines.last().map(String::as_str) != Some(COLLECT) {
        t.lines.push(COLLECT.into());
    }
    let mark = t.next;
    let (l, s, d, q) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{l}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("MUL r{l}, r{l}, #16"));
    t.lines.push(format!("ADD r{d}, r{s}, #1"));
    t.lines.push(format!("ADD r{l}, r{l}, r{d}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    // The tokens, together.
    let p = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    t.lines.push(format!("LOAD r{p}, r{l}"));
    let top = t.pc();
    t.lines.push(String::new());
    pop(t, p, d, q);
    // Wrong compile (scenario mutant, CR 508.4): the token is never put onto the attack.
    let attacks = !crate::toggle::on("attacking-token-not-attacking");
    if attacks {
        // It attacks as it enters (611.3c).
        t.lines.push(format!("SUB r{q}, r{d}, #1"));
        t.lines.push(tokens::next_attack(&format!("r{q}"), 0));
    }
    t.batched = true;
    let made = tokens::make(k, c, t);
    t.batched = false;
    made?;
    t.lines.push(format!("JUMP #{top}"));
    t.lines[top] = format!("JUMP_IF_NOT r{p}, #{}", t.lines.len());
    t.lines.push("BATCH_CLOSE".into());
    if attacks {
        t.lines.push(tokens::NEXT_ATTACK_OFF.into());
    }
    // Each token at its own seat.
    let o = t.reg()?;
    t.lines.push(format!("LOAD r{p}, r{l}"));
    let each = t.pc();
    t.lines.push(String::new());
    pop(t, p, d, q);
    t.lines.push(format!("SUB r{d}, r{d}, #1"));
    if attacks {
        t.lines.push(format!("ENTER_ATTACKING r{o}, r{d}"));
        if walker && !crate::toggle::on("attacking-walker-not-offered") {
            t.lines
                .push(format!("RESELECT r{o}, #{}", tokens::ITS_PLAYER));
        }
    }
    t.lines.push(format!("NEXT #{each}"));
    t.lines[each] = format!("FOR_EACH_IN r{o}, s0, #{}", t.lines.len());
    t.release(mark, c);
    Ok(true)
}
