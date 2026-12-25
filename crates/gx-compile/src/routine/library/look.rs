//! `gx-compile::routine::library::look`: looking at and revealing the top of
//! a library, the rest on the bottom in a random order (CR 401.4, 701.20a,
//! 701.20e), as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `LookTake { n, pick, upto, reveal, to, tapped }` | `TAKE_TOP s1, ctx.controller, #n`; a `LOOK_AT` of each, one batch; `LOAD rK, #upto \| 0x8000`; `SEARCH rK, #pick, ctx.controller` (the look's choice among `s1`, into `s0`); `SET_OP s1, s0, #3`; a `REVEAL` of each pick, one batch, when `reveal`; the picks to `to`; to the battlefield, a pick still in the library back into `s1` ([`not_entered`](crate::routine::m1p::look)); `MOVE_SET s1, #1024, #0` | 701.20e, 701.20a, 401.4, 303.4g |
//! | `LookTake { to: BattlefieldAttacking, .. }` | the same, the picks put one at a time: `PUT_ONTO_BATTLEFIELD r, ctx.controller, #tapped` then `ENTER_ATTACKING r, <the source's defending seat>` | 508.4, 508.3a, 506.3 |
//! | `RevealUntil { filter, to, tapped }` | `SET_OP s1, s1, #0` (the set starts empty); `LOAD rI, #256`; `MUL rI, rI, #256` (the one-card flag, bit 16); loop: `ADD rI, rI, #1`; `TAKE_TOP s0, ctx.controller, rI` (the card at that depth); `FOR_EACH_IN rC, s0, #end` (none left: the library is done); `REVEAL rC, #255`; `SET_ADD s1, rC, #0`; `TEST rT, #filter, rC`; `JUMP_IF_NOT rT, #loop`; `SET_ADD s1, rC, #1`; it to `to`; end: `MOVE_SET s1, #1024, #0` | 701.20a, 401.4 |
//! | `RevealFound(0)` | `BATCH_OPEN`; `FOR_EACH_IN r, s0, #end`; `REVEAL r, #255`; `NEXT`; `BATCH_CLOSE` | 701.20a |
//!
//! The look's choice is `SEARCH` with the look flag (`0x8000` in its counts,
//! `gx-core::exec::library::SEARCH_LOOK`): it offers only the looked-at cards
//! of `s1` that pass the filter, picks none to `upto` of them (it is a "may"),
//! and looks at nothing more. `TAKE_TOP`'s count bit 16 (`0x10000`, a
//! register value) takes the one card at that depth. `MOVE_SET`'s zone `#1024` is the library at
//! position 4, random (`gx-core::exec::position::RANDOM`): the set's cards go
//! to the bottom in an order drawn from the game's chance source. `REVEAL`'s
//! mask `#255` is every player (CR 701.20a).
//!
//! One library set per body: a look or reveal-until uses set registers `s0`
//! and `s1`, so it refuses beside a search, scry, surveil or another look
//! (`engine:two library sets`). Only your own library, by you (`engine:look
//! another library`); not in a mana ability (`engine:look in a mana
//! ability`); a look's count is a constant (`engine:look amount`), none or a
//! negative one looks at nothing (no ops), past [`TAKE_MAX`] refuses. A
//! `RevealFound` with no search before it refuses `compile:reveal without
//! search`.
//!
//! A reveal-until clears `s1` at its head: the random `MOVE_SET` that bottoms
//! the rest leaves every bit as it was (`gx-core::exec::sets::random`), so a
//! routine that runs the same reveal-until twice (a seat loop) would carry the
//! first run's cards into the second.

use super::super::{Compiled, Text, filter_ref_regs, player};
use super::{put_found, searched};
use crate::filter::Refusal;
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjRef, PlayerRef};
use gx_ir::library::{Dest, Library};
use gx_ir::value::Value;

/// The most cards one look takes from the top: a `LibraryOrder` row lists at
/// most 255 cards.
pub(in crate::routine) const TAKE_MAX: i32 = 255;

/// `SEARCH`'s counts flag: the look's choice.
pub(in crate::routine) const LOOK: u16 = 0x8000;
/// `TAKE_TOP`'s count flag, bit 16, is this squared: the one card at that
/// depth (an immediate holds 16 bits).
pub(in crate::routine) const ONE_ROOT: u16 = 256;
/// `MOVE_SET`'s zone operand: the library, position 4 (random).
pub(in crate::routine) const RANDOM_BOTTOM: u16 = 4 << 8;
/// `REVEAL`'s mask: every player (CR 701.20a).
const ALL: u8 = 0xff;

/// The seat mask of every `REVEAL` line the compiler writes (CR 701.20a: a
/// revealed card is shown to every player). Every site takes it from here, so
/// the scoped wrong compile `reveal-to-first-seat` (the first seat only) reaches
/// them all.
pub(in crate::routine) fn reveal_mask() -> u8 {
    if crate::toggle::on("reveal-to-first-seat") {
        0x01
    } else {
        ALL
    }
}

/// Records on `t` if any line emitted from `start` onward used a library set
/// (`s1`, `SEARCH`, `SCRY`, or `SURVEIL`).
pub(in crate::routine) fn note_lines(start: usize, t: &mut Text<'_>) {
    if t.lines[start..].iter().any(|l| {
        l.contains(" s1,")
            || l.starts_with("SEARCH ")
            || l.starts_with("SCRY ")
            || l.starts_with("SURVEIL ")
    }) {
        t.look_used = true;
    }
}

/// Whether the routine so far holds a look or reveal-until (it names `s1`).
pub(in crate::routine) fn looked(t: &Text<'_>) -> bool {
    t.lines.iter().any(|l| l.contains(" s1,"))
}

/// The checks every look and reveal-until makes.
pub(in crate::routine) fn guard(
    player: &PlayerRef,
    c: &Compiled,
    t: &Text<'_>,
) -> Result<(), Refusal> {
    if *player != PlayerRef::You {
        return Err("engine:look another library".into());
    }
    if !c.adds.is_empty() {
        return Err("engine:look in a mana ability".into());
    }
    if t.look_used {
        return Err("engine:two library sets".into());
    }
    Ok(())
}

/// One op per member of set register `s` in register `r`, between
/// `BATCH_OPEN` and `BATCH_CLOSE` (one batch, CR 608.2c).
pub(in crate::routine) fn each_in(s: u8, r: u8, op: &str, t: &mut Text<'_>) {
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

/// The rest, `s1`, to the bottom in a random order (CR 401.4).
pub(in crate::routine) fn random_bottom(t: &mut Text<'_>) {
    t.lines.push(format!("MOVE_SET s1, #{RANDOM_BOTTOM}, #0"));
}

/// Compiles a `LookTake` (CR 701.20e, 701.20a, 401.4).
pub(super) fn take(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::LookTake {
        player,
        n,
        pick,
        upto,
        reveal,
        to,
        tapped,
    } = x
    else {
        return Err("compile:look".into());
    };
    guard(player, c, t)?;
    let Value::Fixed(k) = n else {
        return Err("engine:look amount".into());
    };
    if *k > TAKE_MAX {
        return Err("engine:look amount".into());
    }
    // CR 107.1b: no cards, or a negative number of them, is nothing to look at.
    if *k <= 0 {
        return Ok(());
    }
    c.library = true;
    let r = t.reg()?;
    t.lines.push(format!("TAKE_TOP s1, ctx.controller, #{k}"));
    each_in(1, r, "LOOK_AT {o}, ctx.controller", t);
    if *upto > 0 {
        let f = filter_ref_regs(c, pick, t)?;
        let n = t.reg()?;
        t.lines
            .push(format!("LOAD r{n}, #{}", u16::from(*upto) | LOOK));
        t.lines.push(format!("SEARCH r{n}, {f}, ctx.controller"));
        t.lines.push("SET_OP s1, s0, #3".into());
        if *reveal {
            each_in(0, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
        }
        if *to == Dest::BattlefieldAttacking {
            put_attacking(*tapped, r, c, t)?;
        } else {
            put_found(*to, *tapped, "ctx.controller", Some(r), t)?;
            if !matches!(to, Dest::Zone(_)) {
                // CR 303.4g, 608.2c: a card that could not enter goes with the rest.
                crate::routine::m1p::look::not_entered(0, r, c, t)?;
            }
        }
    }
    random_bottom(t);
    Ok(())
}

/// Puts each taken card onto the battlefield and, as it arrives, onto the attack
/// at the source's defending player, the player the event names (CR 508.4,
/// 508.3a, 506.3): `PUT_ONTO_BATTLEFIELD` leaves the new object in its register.
fn put_attacking(tapped: bool, r: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() || t.batched {
        return Err("engine:put attacking in a mana ability or batch".into());
    }
    let mark = t.next;
    let at = PlayerRef::DefendingPlayerOf(ObjRef::Source);
    let seat = player(&at, t)?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!(
        "PUT_ONTO_BATTLEFIELD r{r}, ctx.controller, #{}",
        u8::from(tapped)
    ));
    if crate::toggle::on("look-put-attacking-not-attacking") {
        // Wrong compile (scenario mutant, CR 508.4): the card enters and is
        // never put onto the attack.
    } else if crate::toggle::on("look-put-attacking-asks-defender") {
        // Wrong compile (scenario mutant, CR 508.4): the controller picks the
        // defender, as for a put with no player named.
        t.lines.push(format!("ENTER_ATTACKING r{r}, {seat}"));
        t.lines.push(format!("RESELECT r{r}, #0"));
    } else {
        t.lines.push(format!("ENTER_ATTACKING r{r}, {seat}"));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s0, #{end}");
    }
    t.release(mark, c);
    t.found_live = false;
    Ok(())
}

/// Compiles a `RevealUntil` (CR 701.20a, 401.4).
pub(super) fn until(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::RevealUntil {
        player,
        filter,
        to,
        tapped,
    } = x
    else {
        return Err("compile:reveal until".into());
    };
    guard(player, c, t)?;
    // CR 401.4: the random bottom leaves `s1`'s bits as they were, so a second
    // run of this routine in the same frame starts from an empty set here.
    t.lines.push("SET_OP s1, s1, #0".into());
    let put = match to {
        Dest::Battlefield => format!(
            "PUT_ONTO_BATTLEFIELD {{o}}, ctx.controller, #{}",
            u8::from(*tapped)
        ),
        Dest::Zone(Destination::Hand) => "MOVE {o}, #1, #0".into(),
        Dest::Zone(Destination::Graveyard) => "MOVE {o}, #3, #0".into(),
        Dest::BattlefieldUnderOwner
        | Dest::BattlefieldTransformed
        | Dest::BattlefieldAttacking
        | Dest::Zone(_) => {
            return Err("engine:put zone".into());
        }
    };
    let f = filter_ref_regs(c, filter, t)?;
    c.library = true;
    let (i, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{i}, #{ONE_ROOT}"));
    t.lines.push(format!("MUL r{i}, r{i}, #{ONE_ROOT}"));
    let again = t.pc();
    t.lines.push(format!("ADD r{i}, r{i}, #1"));
    t.lines.push(format!("TAKE_TOP s0, ctx.controller, r{i}"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("REVEAL r{o}, #{}", reveal_mask()));
    t.lines.push(format!("SET_ADD s1, r{o}, #0"));
    t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
    t.lines.push(format!("JUMP_IF_NOT r{yes}, #{again}"));
    t.lines.push(format!("SET_ADD s1, r{o}, #1"));
    t.lines.push(put.replace("{o}", &format!("r{o}")));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    random_bottom(t);
    Ok(())
}

/// Compiles a `RevealFound(into)` (CR 701.20a): the search's finds, in `s0`.
pub(super) fn found(into: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if into != 0 || !searched(t) {
        return Err("compile:reveal without search".into());
    }
    c.library = true;
    let r = t.reg()?;
    each_in(0, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    Ok(())
}
