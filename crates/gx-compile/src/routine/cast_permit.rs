//! `gx-compile::routine::cast_permit`: a cast permission for the turn
//! (CR 601.3, 601.2f).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `MayCastThisTurn(o)` | `MAY_CAST o` | 601.3 |
//! | `MayPlayThisTurn(Moved(k) \| MovedWhere(k, f), cast_only)` after a mill `k` | `MAY_PLAY o, #cast_only` for each card the mill put in a graveyard that passes `f` | 305.1, 601.3, 701.17a |
//!
//! The permission's one instruction records that its controller may cast the
//! card `o` names from its graveyard until the turn ends: `MAY_CAST` marks
//! the card for the ability's controller (`gx-core`'s
//! `marks::link::CAST_THIS_TURN`), and the cast listing offers it from then
//! on at its own mana cost and with its normal timing
//! (`gx-core`'s `control::cast::origin`). Nothing else is priced here: the
//! permission names no cost to replace (CR 118.9 does not apply), so stage 5
//! locks the card's printed cost.
//!
//! The operand is an object the `Resolve` frame has already rechecked
//! (CR 608.2b): a card that left the graveyard before this resolved is a new
//! object, and the op does nothing for it (CR 400.7).

use super::guards::resolve_obj;
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::library::{Library, PlayUntil};

/// Compiles the permission `o` grants into `t`.
pub(super) fn line(o: ObjRef, _c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let card = resolve_obj(o, t)?;
    t.lines.push(format!("MAY_CAST {card}"));
    Ok(())
}

/// Compiles `Library::MayPlayUntil` (CR 305.1, 601.3, 611.2a): marks one card
/// in exile (or a graveyard) playable for `until` with `MAY_PLAY`.
pub(super) fn play_until(x: &Library, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::MayPlayUntil {
        card,
        until,
        cast_only,
    } = *x
    else {
        return Err("compile:not a play permission".into());
    };
    let obj = resolve_obj(card, t)?;
    // Wrong compile (CR 611.2a): permission expires this turn instead of later.
    let window = if crate::toggle::on("may-play-until-this-turn") {
        0u8
    } else {
        match until {
            PlayUntil::ThisTurn => 0,
            PlayUntil::EndOfYourNextTurn => 1,
            PlayUntil::YourNextEndStep => 2,
        }
    };
    let flags = (window << 1) | u8::from(cast_only);
    t.lines.push(format!("MAY_PLAY {obj}, #{flags}"));
    Ok(())
}

/// Compiles the play permission over the cards a mill put in a graveyard
/// (CR 305.1, 601.3): one `MAY_PLAY` per card still there (a card a replacement
/// sent elsewhere was not milled, CR 701.17a). Any other set refuses.
pub(super) fn play(
    set: &ObjSet,
    cast_only: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (k, f) = match set {
        ObjSet::Moved(k) => (*k, Filter::Any),
        ObjSet::MovedWhere(k, f) => (*k, (**f).clone()),
        _ => return Err(super::sacrifice::THIS_WAY.into()),
    };
    if !t.this_way.is_milled(k) {
        return Err(super::sacrifice::THIS_WAY.into());
    }
    super::mill_this_way::each_moved(k, &f, false, c, t, |o| {
        format!("MAY_PLAY {o}, #{}", u8::from(cast_only))
    })
}
