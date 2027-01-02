//! `gx-compile::routine::hidden`: playing a card linked under a link, and the
//! hideaway look (CR 305.2, 305.3, 118.9, 702.75a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PlayHidden { link }` | `HIDDEN #link` | 305.2, 305.3, 118.9 |
//! | `PlayHidden { link }` as the cast of a `MayCast` | `HIDDEN #link \| 0x100` | 305.9, 608.2g |
//! | `Library::Hideaway { n, link }` | `TAKE_TOP s1, ctx.controller, #n`; a `LOOK_AT` of each, one batch; `LOAD rK, #1 \| 1 << 8 \| 0x8000`; `SEARCH rK, #any, ctx.controller` (a forced pick of one among `s1`, into `s0`); `SET_OP s1, s0, #3`; `HIDEAWAY s0, #link`; `MOVE_SET s1, #1024, #0` | 702.75a, 607.2a, 401.4 |
//!
//! The look's choice is `SEARCH` with the look flag (`0x8000`): `min` and
//! `max` are both 1, so the controller exiles exactly one of the top `n`
//! when any card is there (CR 702.75a) and none when the library is empty.
//! `HIDEAWAY` exiles the picked card face down, linked to the source under
//! `link`; `MOVE_SET`'s zone `#1024` sends the rest to the bottom in a
//! random order from the game's chance source (CR 401.4).
//!
//! `HIDDEN` plays the linked card: a land is played as the turn's land play
//! on its controller's turn (CR 305.2, 305.3), any other card is cast
//! without paying its mana cost (CR 118.9). A missing or stale link, a card
//! that has left exile, and a land when the turn's land play is used or it
//! is another player's turn are all nothing.

use super::{Compiled, Text, filter_ref};
use crate::filter::Refusal;
use gx_ir::filter::Filter;

/// `SEARCH`'s counts flag: the look's choice among `s1`.
const LOOK: u16 = 0x8000;
/// `MOVE_SET`'s zone operand: the library, position 4 (random).
const RANDOM_BOTTOM: u16 = 4 << 8;

/// `HIDDEN`'s operand bit for "cast", not "play" (`cast_flag::HIDDEN_CAST`).
const CAST_ONLY: u16 = 0x100;
/// The register the player's pick of a face is delivered into
/// (`begin_cast::PICK_REG`): it holds no value over a `CAST` or `HIDDEN`.
pub(super) const PICK_REG: u8 = 7;

/// Whether the routine so far holds a look or reveal-until (it names `s1`).
fn looked(t: &Text<'_>) -> bool {
    t.lines.iter().any(|l| l.contains(" s1,"))
}

/// The checks every hideaway makes: its own library, not in a mana ability,
/// and no other library set in the body.
fn guard(c: &Compiled, t: &Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:hideaway in a mana ability".into());
    }
    let other = t
        .lines
        .iter()
        .any(|l| l.starts_with("SEARCH ") || l.starts_with("SCRY ") || l.starts_with("SURVEIL "));
    if other || looked(t) {
        return Err("engine:two library sets".into());
    }
    Ok(())
}

/// One op per member of set register `s` in register `r`, between
/// `BATCH_OPEN` and `BATCH_CLOSE` (one batch, CR 608.2c).
fn each_in(s: u8, r: u8, op: &str, t: &mut Text<'_>) {
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(op.replace("{o}", &format!("r{r}")));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{s}, #{end}");
    }
}

/// Compiles playing the card linked under `link` into `t` (CR 305.2, 305.3,
/// 118.9), or with `cast` casting it, which a land never is (CR 305.9).
pub(super) fn line(link: u8, cast: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    // With more registers `fit` keeps this one free.
    if t.next > PICK_REG && t.limit != super::fit::WIDE {
        return Err("compile:registers".into());
    }
    let cast = if cast { CAST_ONLY } else { 0 };
    t.lines.push(format!("HIDDEN #{}", u16::from(link) | cast));
    Ok(())
}

/// Compiles looking at the top `n` and exiling one under `link` into `t`
/// (CR 702.75a, 607.2a, 401.4).
pub(super) fn hideaway(n: u8, link: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    guard(c, t)?;
    // CR 702.75a: Hideaway 0 looks at no cards and exiles none.
    if n == 0 {
        return Ok(());
    }
    c.library = true;
    let r = t.reg()?;
    t.lines.push(format!("TAKE_TOP s1, ctx.controller, #{n}"));
    each_in(1, r, "LOOK_AT {o}, ctx.controller", t);
    let f = filter_ref(c, &Filter::Any, t)?;
    let k = t.reg()?;
    // Exactly one of the looked-at cards, when any is there.
    t.lines
        .push(format!("LOAD r{k}, #{}", u32::from(LOOK) | 1 << 8 | 1));
    t.lines.push(format!("SEARCH r{k}, {f}, ctx.controller"));
    // The unchosen looked-at cards: s1 = s1 - s0.
    t.lines.push("SET_OP s1, s0, #3".into());
    t.lines.push(format!("HIDEAWAY s0, #{link}"));
    t.lines.push(format!("MOVE_SET s1, #{RANDOM_BOTTOM}, #0"));
    Ok(())
}
