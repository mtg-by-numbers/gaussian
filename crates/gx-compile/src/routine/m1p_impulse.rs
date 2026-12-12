//! `gx-compile::routine::m1p_impulse`: exile the top cards of a library, to be
//! played for a time (CR 406.1, 601.2, 305.1, 611.2a, 513.1).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Library::ExilePlayable { player, n, until }` | `IMPULSE_EXILE player, #n, #window` | 406.1, 601.2, 305.1 |
//!
//! The window operand is `choose_one | until << 1`, `until` 0 this turn, 1 the
//! end of the player's next turn, 2 the player's next end step
//! (`gx_core::control::cast::origin::exile_permit`). The op exiles the top `n`
//! cards (all there are when the library is shorter, CR 121.6a) and marks each
//! for the player. The count is a constant, X or a count of objects (read as
//! the op runs); a bound or shared number refuses `engine:impulse amount`, as
//! does a negative constant; a mana ability refuses `engine:impulse in a mana
//! ability` (it exiles a card from a library); `choose_one` refuses
//! `engine:impulse choose one` until a lane builds the choice (the release has
//! no parse tree for it, so no card reaches this refusal).
//!
//! `Library::ExileHeld { owner, n, player: You, until, cast_only, any_mana, any_colour }` is
//! `IMPULSE_EXILE owner, #n, #window` too (CR 611.2a, 400.7, 609.4b): the window
//! adds `until` 3 (while the card stays in exile), bit 3 cast only, bit 4 mana of
//! any type, bit 5 "the controller plays, not the library's owner", bit 6 any
//! colour (not {C}; not with bit 4) and bit 7 face down, with the look for that
//! player alone (CR 406.3). Any of them but bit 5 with a window that ends on time
//! refuses `engine:impulse held window`, a player other than the controller `engine:impulse held player`.

use crate::filter::Refusal;
use crate::routine::{Compiled, Text, player};
use gx_ir::filter::PlayerRef;
use gx_ir::library::{HeldUntil, Library, PlayUntil};
use gx_ir::value::Value;
use gx_prog::spell::impulse_bits::window as w;

/// Compiles `who` exiling the top `n` cards, playable until `until`.
pub(crate) fn line(
    who: &PlayerRef,
    n: &Value,
    choose_one: bool,
    until: PlayUntil,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let until = match until {
        PlayUntil::ThisTurn => 0,
        PlayUntil::EndOfYourNextTurn => 1,
        PlayUntil::YourNextEndStep => 2,
    };
    emit(who, n, choose_one, until << 1, c, t)
}

/// Compiles `owner` exiling the top `n` cards for the controller to play
/// (`Library::ExileHeld`, CR 611.2a, 400.7, 609.4b).
pub(crate) fn held(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::ExileHeld {
        owner,
        n,
        player,
        until,
        cast_only,
        any_mana,
        any_colour,
        face_down,
    } = x
    else {
        return Err("engine:impulse held".into());
    };
    let (until, (cast_only, any_mana, any_colour)) = (*until, (*cast_only, *any_mana, *any_colour));
    let face_down = *face_down;
    if *player != PlayerRef::You {
        return Err("engine:impulse held player".into());
    }
    let until = match until {
        HeldUntil::ThisTurn => 0,
        HeldUntil::EndOfYourNextTurn => 1,
        HeldUntil::YourNextEndStep => 2,
        HeldUntil::WhileExiled => 3,
    };
    let timed = cast_only || any_mana || any_colour || face_down;
    if until != 3 && timed || any_mana && any_colour {
        return Err("engine:impulse held window".into());
    }
    let window = w::UNTIL.put(until)
        | w::CAST_ONLY.put(u16::from(cast_only))
        | w::ANY_TYPE.put(u16::from(any_mana))
        | w::ANY_COLOUR.put(u16::from(any_colour))
        | w::CONTROLLER.put(1)
        | w::FACE_DOWN.put(u16::from(face_down));
    emit(owner, n, false, window, c, t)
}

/// The `IMPULSE_EXILE` line of `who`'s library, `n` cards and `window` (the
/// operand without `choose_one`).
fn emit(
    who: &PlayerRef,
    n: &Value,
    choose_one: bool,
    window: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Value::Fixed(k) = n
        && *k < 0
    {
        return Err("engine:impulse amount".into());
    }
    if choose_one {
        return Err("engine:impulse choose one".into());
    }
    if !c.adds.is_empty() {
        return Err("engine:impulse in a mana ability".into());
    }
    let who = player(who, t)?;
    // CR 107.1b, 121.6a: a counted amount is read as the op runs; the op
    // stages two rows a card and fails by name past its batch
    // (`gx-core::exec::m1p_impulse`).
    let n = match n {
        Value::Fixed(k) => format!("#{k}"),
        Value::Bound(_) | Value::Share(_) | Value::Kicks | Value::When(..) => {
            return Err("engine:impulse amount".into());
        }
        other => crate::routine::value::amount(other, c, t)?,
    };
    c.library = true;
    t.lines.push(format!("IMPULSE_EXILE {who}, {n}, #{window}"));
    Ok(())
}
