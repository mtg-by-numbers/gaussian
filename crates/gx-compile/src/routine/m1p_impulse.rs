//! `gx-compile::routine::m1p_impulse`: exile the top cards of a library, to be
//! played for a time (CR 406.1, 601.2, 305.1, 611.2a, 513.1).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Library::ExilePlayable { player, n, until }` | `IMPULSE_EXILE player, #n, #window` | 406.1, 601.2, 305.1 |
//!
//! The window operand (`gx_prog::spell::impulse_bits`) names the permission the cards get, a row
//! of the program (`Compiled::permits`) that says how long it lasts and what a cast costs
//! (`gx_core::control::cast::origin::exile_permit`). The op exiles the top `n`
//! cards (all there are when the library is shorter, CR 121.6a) and marks each
//! for the player. The count is a constant, X or a count of objects (read as
//! the op runs); a bound or shared number refuses `engine:impulse amount`, as
//! does a negative constant; a mana ability refuses `engine:impulse in a mana
//! ability` (it exiles a card from a library); `choose_one` refuses
//! `engine:impulse choose one` until a lane builds the choice (the release has
//! no parse tree for it, so no card reaches this refusal).
//!
//! `Library::ExileHeld { owner, n, player: You, .. }` is `IMPULSE_EXILE owner, #n, #window` too (CR
//! 611.2a, 400.7, 609.4b): the window adds "the controller plays, not the library's owner", and face
//! down, with the look for that player alone (CR 406.3). Mana of any type or colour, or face down,
//! with a window that ends on time refuses `engine:impulse held window`, a player other than the
//! controller `engine:impulse held player`.
//!
//! A `condition` (#4402, "during any turn you attacked with a token") is
//! `Compare(Watched { .. }, Ge, 1)`: the permission's own condition, the seat's tally of a watch of
//! the routine. Any other condition, or one with a window that ends on time, refuses
//! `engine:impulse held condition`.

use crate::filter::Refusal;
use crate::routine::cast_permit::{made, own};
use crate::routine::library::EXILED;
use crate::routine::{Compiled, Text, filter_ref, player};
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, PlayerRef};
use gx_ir::flow::Cond;
use gx_ir::library::{HeldUntil, Library, PlayUntil};
use gx_ir::value::{Cmp, Value};
use gx_prog::side::{Permit, price, until};
use gx_prog::spell::{self as row, impulse_bits::window as w};

/// `SEARCH`'s counts flag for a look's choice among `s1`.
const SEARCH_LOOK: u32 = 0x8000;

/// Compiles `who` exiling the top `n` cards, playable until `until`.
pub(crate) fn line(
    who: &PlayerRef,
    n: &Value,
    choose_one: bool,
    until: PlayUntil,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    emit(who, n, choose_one, (0, own(until, false)), c, t)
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
        condition,
    } = x
    else {
        return Err("engine:impulse held".into());
    };
    let (until, (cast_only, any_mana, any_colour)) = (*until, (*cast_only, *any_mana, *any_colour));
    let (face_down, condition) = (*face_down, condition.as_ref());
    if *player != PlayerRef::You {
        return Err("engine:impulse held player".into());
    }
    let until = match until {
        HeldUntil::ThisTurn => until::END_OF_TURN,
        HeldUntil::EndOfYourNextTurn => until::END_OF_YOUR_NEXT_TURN,
        HeldUntil::YourNextEndStep => until::YOUR_NEXT_END_STEP,
        HeldUntil::WhileExiled => until::WHILE_THERE,
    };
    let timed = until != until::WHILE_THERE;
    if timed && (any_mana || any_colour || face_down) || any_mana && any_colour {
        return Err("engine:impulse held window".into());
    }
    let row = Permit {
        until,
        cast_only,
        price: match (any_mana, any_colour) {
            (true, _) => price::ANY_TYPE,
            (_, true) => price::ANY_COLOUR,
            _ => price::OWN,
        },
        spells: None,
        cond: match condition {
            None => row::Cond::NONE,
            Some(_) if timed => return Err("engine:impulse held condition".into()),
            Some(cond) => watched(cond, c, t)?,
        },
        ..Permit::PLAIN
    };
    let window = w::CONTROLLER.put(1) | w::FACE_DOWN.put(u16::from(face_down));
    emit(owner, n, false, (window, row), c, t)
}

/// A held permission's condition: the controller's tally of a watched filter is at least 1 (#4402).
fn watched(cond: &Cond, c: &mut Compiled, t: &Text<'_>) -> Result<row::Cond, Refusal> {
    let Cond::Compare(Value::Expr(e), Cmp::Ge, Value::Fixed(1)) = cond else {
        return Err("engine:impulse held condition".into());
    };
    let Expr::Watched { edge, filter } = &**e else {
        return Err("engine:impulse held condition".into());
    };
    // It counts without a source, so a watch that leaves out its source's own entry is refused.
    let id = super::history::watch_in(*edge, filter, &mut c.watches, t.st)?;
    Ok(row::turn_history(id, gx_prog::filter::cmp::GE, 1))
}

/// The `IMPULSE_EXILE` line of `who`'s library, `n` cards, `window` (the operand without its
/// choice, its result and its permission) and the permission `row`.
fn emit(
    who: &PlayerRef,
    n: &Value,
    choose_one: bool,
    (window, row): (u16, Permit),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Value::Fixed(k) = n
        && *k < 0
    {
        return Err("engine:impulse amount".into());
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
    if choose_one {
        // The pick is among the cards the exile takes, made as it runs.
        let k = t.reg()?;
        let f = filter_ref(c, &Filter::Any, t)?;
        t.lines.push(format!("TAKE_TOP s1, {who}, {n}"));
        t.lines
            .push(format!("LOAD r{k}, #{}", SEARCH_LOOK | 1 << 8 | 1));
        // Wrong compile (CR 608.2d): the player is never asked, the exile
        // marks every card.
        if crate::toggle::on("impulse-choose-skips-the-pick") {
            t.lines.push("SET_OP s0, s1, #1".into());
        } else {
            t.lines.push(format!("SEARCH r{k}, {f}, ctx.controller"));
        }
    }
    let i = made(row, c)?;
    let mut window = window | w::CHOOSE.put(u16::from(choose_one)) | w::PERMIT.put(u16::from(i));
    // CR 608.2c, 603.7c: a later instruction that reads these cards (a delayed trigger that holds
    // them) finds them in a set register the op leaves them in.
    // CR 607.2a: so do the link rows of a face that reads the cards exiled with it.
    let linked = crate::routine::linked::face_link().is_some();
    let result = if t.this_way.read() || linked {
        if choose_one {
            return Err("engine:impulse choose one".into());
        }
        let reg = crate::routine::sacrifice::free_set(t, "impulse")?;
        t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        window |= w::RESULT.put(u16::from(reg) + 1);
        Some(reg)
    } else {
        None
    };
    t.lines.push(format!("IMPULSE_EXILE {who}, {n}, #{window}"));
    if let Some(reg) = result {
        if t.this_way.read() {
            crate::routine::sacrifice::record_this_way_reg(t, reg);
        }
        crate::routine::linked::moved(reg, EXILED, t)?;
    }
    Ok(())
}
