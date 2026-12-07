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
//! does a constant over [`MOST`]; a mana ability refuses `engine:impulse in a mana
//! ability` (it exiles a card from a library); `choose_one` refuses
//! `engine:impulse choose one` until a lane builds the choice (the release has
//! no parse tree for it, so no card reaches this refusal).

use crate::filter::Refusal;
use crate::routine::{Compiled, Text, player};
use gx_ir::filter::PlayerRef;
use gx_ir::library::PlayUntil;
use gx_ir::value::Value;

/// The most cards one impulse exiles: the count is a 4-bit field of the op's
/// walk, and no card names more.
const MOST: i32 = 15;

/// Compiles `who` exiling the top `n` cards, playable until `until`.
pub(crate) fn line(
    who: &PlayerRef,
    n: &Value,
    choose_one: bool,
    until: PlayUntil,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Value::Fixed(k) = n
        && !(0..=MOST).contains(k)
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
    // CR 107.1b, 121.6a: a counted amount is read as the op runs; a count past
    // the op's bound exiles `MOST` cards (see `gx-core::exec::m1p_impulse`).
    let n = match n {
        Value::Fixed(k) => format!("#{k}"),
        Value::Bound(_) | Value::Share(_) | Value::Kicks | Value::When(..) => {
            return Err("engine:impulse amount".into());
        }
        other => crate::routine::value::amount(other, c, t)?,
    };
    c.library = true;
    let until = match until {
        PlayUntil::ThisTurn => 0,
        PlayUntil::EndOfYourNextTurn => 1,
        PlayUntil::YourNextEndStep => 2,
    };
    t.lines
        .push(format!("IMPULSE_EXILE {who}, {n}, #{}", until << 1));
    Ok(())
}
