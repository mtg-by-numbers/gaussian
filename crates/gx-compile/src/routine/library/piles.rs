//! `gx-compile::routine::piles`: reveal the top of your library, an opponent separates the
//! cards into two piles, you take one pile into your hand and put the other on the bottom
//! (CR 700.3, 701.20a, 401.4) as routine ops.
//!
//! `Library::RevealPiles { player, n }` effect `i`:
//!
//! | Step | Ops | CR |
//! |---|---|---|
//! | the cards | `TAKE_TOP s1, ctx.controller, #n`, a `REVEAL` of each to every seat | 701.20a, 700.3c |
//! | the opponent | `CHOOSE_SEAT` by the controller among the other seats (the mask `255 - 2^controller`), the picked mask turned to its seat by seven `LT`/`SUB` steps; no opponent left ends the routine. It is asked where the card first names the opponent: before the split when the opponent separates, after it when the opponent chooses the pile (`RevealPilesChosen`) | 608.2c, 608.2d, 700.3, 800.4a |
//! | the split | `SEARCH` of any number of `s1`'s cards by the separator (the look-choice bit) into `s0`; `SET_OP s1, s0, #3`: `s0` is one pile, `s1` the other, either may be empty | 700.3a, 700.3d |
//! | the pick | a yes or no by the controller, or a choice of two options by an opponent ([`pick`]): 1 (yes) takes `s0`, 0 takes `s1` (the two are swapped through a free set register) | 700.3, 800.4g |
//! | the piles | the pile taken `MOVE_SET` to the hand; the other ordered onto the bottom one card at a time by the controller (`m1p_look::order_rest`, rest `BottomChosen`) or `MOVE_SET` to the graveyard (rest `Graveyard`) | 401.4, 400.6 |
//!
//! The cards never leave the library while they are separated (CR 700.3c). Refused by name: a
//! batch, a mana ability, a second library set in the body, any other rest.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::look::{LOOK, each_in, guard, reveal_mask};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text, filter_ref, sacrifice};
use gx_ir::filter::{Filter, PlayerRef};
use gx_ir::library::{Library, Rest};
use gx_prog::op::OPTION_BASE;

/// `MOVE_SET`'s zone operand: the owner's hand.
const HAND: u16 = 1;
/// `MOVE_SET`'s zone operand: the owner's library, position 1 (bottom).
const LIBRARY_BOTTOM: u16 = 256;
/// `MOVE_SET`'s zone operand: the owner's graveyard.
const GRAVEYARD: u16 = 3;
/// The seats the mask arithmetic reads.
const SEATS: u16 = 8;

/// Who separates and who chooses (the controller is the other one, CR 700.3).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Roles {
    /// `RevealPiles`: an opponent separates, the controller chooses.
    OpponentSeparates,
    /// `RevealPilesChosen`: the controller separates, an opponent chooses.
    OpponentChooses,
}

/// Compiles `Library::RevealPiles` and `RevealPilesChosen`.
pub(super) fn of(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Library::RevealPiles { player, n, rest } => {
            line(player, *n, *rest, Roles::OpponentSeparates, c, t)
        }
        Library::RevealPilesChosen { player, n, rest } => {
            line(player, *n, *rest, Roles::OpponentChooses, c, t)
        }
        _ => Ok(()),
    }
}

/// The separator and the chooser, as operands, for `roles` (`seat` is the opponent's register).
fn actors(roles: Roles, seat: u8) -> (String, String) {
    let (you, opponent) = ("ctx.controller".to_owned(), format!("r{seat}"));
    match roles {
        Roles::OpponentSeparates if crate::toggle::on("piles-you-separate") => (you.clone(), you),
        Roles::OpponentSeparates => (opponent, you),
        // CR 700.3: the chooser is an opponent; the wrong compile chooses the pile itself.
        Roles::OpponentChooses if crate::toggle::on("piles-you-choose") => (you.clone(), you),
        Roles::OpponentChooses => (you, opponent),
    }
}

fn line(
    who: &PlayerRef,
    n: u8,
    rest: Rest,
    roles: Roles,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    guard(who, c, t)?;
    if !matches!(rest, Rest::BottomChosen | Rest::Graveyard) {
        return Err("engine:piles rest".into());
    }
    if t.batched {
        return Err("engine:piles in a batch".into());
    }
    if n == 0 {
        return Ok(());
    }
    c.library = true;
    let r = t.reg()?;
    t.lines.push(format!("TAKE_TOP s1, ctx.controller, #{n}"));
    each_in(1, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    let any = filter_ref(c, &Filter::Any, t.st)?;
    let split = |separator: &str, t: &mut Text<'_>| {
        t.lines.push(format!("LOAD r{r}, #{}", 255 | LOOK));
        t.lines.push(format!("SEARCH r{r}, {any}, {separator}"));
        // CR 700.3a: the rest is what the separator left out; the wrong compile keeps every card.
        if !crate::toggle::on("piles-overlap") {
            t.lines.push("SET_OP s1, s0, #3".into());
        }
    };
    // CR 608.2c, 608.2d: an opponent who chooses a pile is named with the piles made; the
    // wrong compile names them first.
    let late = roles == Roles::OpponentChooses && !crate::toggle::on("piles-name-chooser-first");
    if late {
        split("ctx.controller", t);
    }
    let Opponent {
        mask,
        tmp,
        seat,
        none,
    } = opponent(t)?;
    // CR 700.3: the separator is an opponent; the wrong compile separates it yourself.
    let (separator, chooser) = actors(roles, seat);
    if !late {
        split(&separator, t);
    }
    // CR 700.3: the chooser takes a pile; option 1 is the separator's picks (`s0`).
    let spare = sacrifice::free_set(t, "piles")?;
    t.lines.push(pick(tmp, &chooser));
    let keep = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("SET_OP s{spare}, s0, #1"));
    t.lines.push("SET_OP s0, s1, #1".into());
    t.lines.push(format!("SET_OP s1, s{spare}, #1"));
    let take = t.pc();
    // CR 700.3b: the wrong compile treats the chosen pile as one object: one card of it goes
    // to the hand and the rest of the pile is disposed of with the other pile.
    if crate::toggle::on("pile-is-one-object") {
        t.lines.push("SET_OP s1, s0, #1".into());
        t.lines.push(format!("LOAD r{tmp}, #{}", 1 | LOOK));
        t.lines
            .push(format!("SEARCH r{tmp}, {any}, ctx.controller"));
    }
    t.lines.push(format!("MOVE_SET s0, #{HAND}, #0"));
    if let Some(l) = t.lines.get_mut(keep) {
        *l = format!("JUMP_IF r{tmp}, #{take}");
    }
    if rest == Rest::Graveyard {
        t.lines.push(format!("MOVE_SET s1, #{GRAVEYARD}, #0"));
    } else {
        crate::routine::m1p::look::order_rest(LIBRARY_BOTTOM, "ctx.controller", c, t)?;
    }
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(none) {
        *l = format!("JUMP_IF_NOT r{mask}, #{end}");
    }
    Ok(())
}

/// The choice of a pile by `chooser` into `r{to}`, 1 or 0. The controller's is a yes or no: the
/// spell leaves the game with them. Another player's is one of two options, which another
/// player makes when the chooser has left (CR 800.4g); a yes or no would be declined, as a
/// choice whether to pay is (CR 800.4f).
pub(super) fn pick(to: u8, chooser: &str) -> String {
    // The wrong compile (CR 800.4g) poses every chooser a yes or no.
    if chooser == "ctx.controller" || crate::toggle::on("pile-choice-lost-with-its-chooser") {
        return format!("CHOOSE_MAY r{to}, {chooser}");
    }
    format!("CHOOSE_VALUE r{to}, #{}, {chooser}", OPTION_BASE + 2)
}

/// The registers of [`opponent`].
pub(in crate::routine) struct Opponent {
    /// The register holding the picked seat's bit (`2^seat`, 0 when no opponent is left).
    pub mask: u8,
    /// A scratch register, free to reuse.
    pub tmp: u8,
    /// The register holding the picked opponent's seat.
    pub seat: u8,
    /// The line the caller patches with a jump to its end when no opponent is left.
    pub none: usize,
}

/// The controller picks one of the other seats (`CHOOSE_SEAT` over `255 - 2^controller`, the
/// picked mask turned to its seat by seven `LT`/`SUB` steps; CR 700.3, 800.4a).
pub(in crate::routine) fn opponent(t: &mut Text<'_>) -> Result<Opponent, Refusal> {
    let (mask, tmp, pow, cand) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    // The seats other than the controller: 255 - 2^controller.
    t.lines.push(format!("LOAD r{pow}, #1"));
    for k in 1..SEATS {
        t.lines.push(format!("LT r{tmp}, ctx.controller, #{k}"));
        t.lines.push(format!("LOAD r{mask}, #1"));
        t.lines.push(format!("SUB r{mask}, r{mask}, r{tmp}"));
        t.lines.push(format!("MUL r{mask}, r{mask}, r{pow}"));
        t.lines.push(format!("ADD r{pow}, r{pow}, r{mask}"));
    }
    t.lines.push(format!("LOAD r{cand}, #255"));
    t.lines.push(format!("SUB r{cand}, r{cand}, r{pow}"));
    // The controller chooses one of them; CHOOSE_SEAT's `who` packs chooser, min 1, max 1.
    t.lines.push(format!("LOAD r{tmp}, #256"));
    t.lines.push(format!("MUL r{tmp}, r{tmp}, #257"));
    t.lines.push(format!("ADD r{tmp}, r{tmp}, ctx.controller"));
    t.lines
        .push(format!("CHOOSE_SEAT r{mask}, r{cand}, r{tmp}"));
    let none = t.pc();
    t.lines.push(String::new());
    // The picked mask 2^s becomes the seat s: 7 less the seats whose bit is above it.
    let seat = pow;
    t.lines.push(format!("LOAD r{seat}, #{}", SEATS - 1));
    for k in 1..SEATS {
        t.lines.push(format!("LT r{tmp}, r{mask}, #{}", 1u32 << k));
        t.lines.push(format!("SUB r{seat}, r{seat}, r{tmp}"));
    }
    Ok(Opponent {
        mask,
        tmp,
        seat,
        none,
    })
}
