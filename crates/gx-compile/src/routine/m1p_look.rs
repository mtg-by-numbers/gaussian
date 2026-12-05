//! `gx-compile::routine::m1p_look`: looking at the top of a library and
//! arranging it (CR 701.20a, 701.20e, 401.4, 701.23a), as routine ops over
//! the look's helpers (`routine::library::look`).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `LookArrange { n, pick, take, reveal, to, tapped, rest }` | `TAKE_TOP s1, ctx.controller, #n \| ctx.x`; a `LOOK_AT` of each, one batch; `LOAD rK, #k \| 0x8000` (`k` the up-to count, 255 for any number); `SEARCH rK, #pick, ctx.controller` (the look's choice among `s1`, into `s0`); `SET_OP s1, s0, #3`; a `REVEAL` of each pick, one batch, when `reveal`; the picks to `to`; then the rest | 701.20e, 701.20a, 400.6 |
//! | rest `Bottom` | `MOVE_SET s1, #1024, #0` (the library at position 4, random) | 401.4 |
//! | rest `Graveyard` | `MOVE_SET s1, #3, #0` | 701.20a |
//! | rest `Top`, `n` is 1 | none: the one card not taken is still on top | 401.4 |
//! | `PutFoundOnTop(0)` after a search of one card | `MOVE_SET s0, #0, #0` (the library, position 0: top) | 701.23a, 401.4 |
//!
//! Refused by name: another library or not by you, a mana ability, a second
//! library set in the body (`guard`, as a look-take); a count that is not a
//! constant or X (`engine:look amount`), a constant past `TAKE_MAX` the same;
//! a constant of none or fewer looks at nothing (no ops); the rest left on top
//! in a number other than one card (`engine:look arrange top order`: CR 401.4
//! lets the looker order several, and no op reaches that choice); a
//! `PutFoundOnTop` with no search before it (`compile:put found without
//! search`) or after a search of several cards (`engine:look arrange top
//! order`, the same reason).

use super::super::{Compiled, Text, filter_ref_regs};
use crate::filter::Refusal;
use crate::routine::library::look::{ALL, LOOK, TAKE_MAX, each_in, guard, random_bottom};
use crate::routine::library::{put_found, searched};
use gx_ir::library::{Library, Rest, Take};
use gx_ir::value::Value;

/// `MOVE_SET`'s zone operand: the owner's graveyard.
const GRAVEYARD: u16 = 3;
/// `MOVE_SET`'s zone operand: the owner's library, position 0 (top).
const LIBRARY_TOP: u16 = 0;
/// `SEARCH`'s count for any number of cards.
const ANY: u16 = 255;

/// Compiles a `Library::LookArrange` (CR 701.20, 401.4).
pub(crate) fn arrange(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::LookArrange {
        player,
        n,
        pick,
        take,
        reveal,
        to,
        tapped,
        rest,
    } = x
    else {
        return Err("compile:look arrange".into());
    };
    guard(player, c, t)?;
    let count = match n {
        Value::Fixed(k) if *k > TAKE_MAX => return Err("engine:look amount".into()),
        // CR 107.1b: no cards, or a negative number of them, is nothing to look at.
        Value::Fixed(k) if *k <= 0 => return Ok(()),
        Value::Fixed(k) => format!("#{k}"),
        Value::X => {
            c.x = true;
            "ctx.x".into()
        }
        _ => return Err("engine:look amount".into()),
    };
    // CR 401.4: the cards left on top are put back in any order the looker
    // chooses; one card has only one order.
    if *rest == Rest::Top && *n != Value::Fixed(1) {
        return Err("engine:look arrange top order".into());
    }
    c.library = true;
    let r = t.reg()?;
    t.lines
        .push(format!("TAKE_TOP s1, ctx.controller, {count}"));
    each_in(1, r, "LOOK_AT {o}, ctx.controller", t);
    let most = match take {
        Take::UpTo(k) => u16::from(*k),
        Take::Any => ANY,
    };
    if most > 0 {
        let f = filter_ref_regs(c, pick, t)?;
        let k = t.reg()?;
        t.lines.push(format!("LOAD r{k}, #{}", most | LOOK));
        t.lines.push(format!("SEARCH r{k}, {f}, ctx.controller"));
        t.lines.push("SET_OP s1, s0, #3".into());
        if *reveal {
            each_in(0, r, &format!("REVEAL {{o}}, #{ALL}"), t);
        }
        put_found(*to, *tapped, "ctx.controller", Some(r), t)?;
    }
    match rest {
        Rest::Bottom => random_bottom(t),
        Rest::Graveyard => t.lines.push(format!("MOVE_SET s1, #{GRAVEYARD}, #0")),
        // The one card not taken has not moved.
        Rest::Top => {}
    }
    Ok(())
}

/// The most cards the routine's search may find: its `LOAD`'s low byte.
fn searched_most(t: &Text<'_>) -> Option<u32> {
    let at = t.lines.iter().position(|l| l.starts_with("SEARCH "))?;
    let reg = t.lines[at].strip_prefix("SEARCH ")?.split(',').next()?;
    let load = t.lines.get(at.checked_sub(1)?)?;
    let v = load.strip_prefix(&format!("LOAD {reg}, #"))?;
    v.parse::<u32>().ok().map(|v| v & 0xff)
}

/// Compiles a `Library::PutFoundOnTop(n)` (CR 701.23a, 401.4): the search's
/// finds, in `s0`, to the top of their owner's library.
pub(crate) fn found_on_top(n: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if n != 0 || !searched(t) {
        return Err("compile:put found without search".into());
    }
    // CR 401.4: several cards put on top are ordered by their owner.
    if searched_most(t) != Some(1) {
        return Err("engine:look arrange top order".into());
    }
    c.library = true;
    t.lines.push(format!("MOVE_SET s0, #{LIBRARY_TOP}, #0"));
    Ok(())
}
