//! `gx-compile::routine::m1p_impulse`: exile the top cards of a library, to be
//! played for a time (CR 406.1, 601.2, 305.1, 611.2a, 513.1).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Library::ExilePlayable { owner, n, play, .. }` | `IMPULSE_EXILE owner, #n, #window` | 406.1, 601.2, 305.1 |
//!
//! The window operand (`gx_prog::spell::impulse_bits`) names the permission the cards get, a row
//! of the program (`Compiled::permits`, [`terms`](crate::routine::cast_permit::terms)). The op exiles
//! the top `n` cards (all there are when the library is shorter, CR 121.6a) and marks each
//! for the player, who is the controller whoever owns the library; any other player refuses
//! `engine:impulse held player`. The count is a constant, X or a count of objects (read as
//! the op runs), or a number kept before; a shared number refuses `engine:impulse amount`, as
//! does a negative constant; a mana ability refuses `engine:impulse in a mana
//! ability` (it exiles a card from a library).
//!
//! Face down, with the look for that player alone (CR 406.3), only with a permission that lasts
//! while the card stays, else `engine:impulse held window`.

use crate::filter::Refusal;
use crate::routine::cast_permit::{made_for, terms};
use crate::routine::library::EXILED;
use crate::routine::{Compiled, Text, filter_ref, player};
use gx_ir::effect::PlayTerms;
use gx_ir::filter::{Filter, PlayerRef};
use gx_ir::value::Value;
use gx_prog::side::{Permit, until};
use gx_prog::spell::impulse_bits::window as w;

/// `SEARCH`'s counts flag for a look's choice among `s1`.
const SEARCH_LOOK: u32 = 0x8000;

/// Compiles the top `n` cards of `owner`'s library exiled, for the controller to play as `play` says
/// (`Library::ExilePlayable`); `choose_one`: one of them that they choose.
pub(crate) fn line(
    (owner, n): (&PlayerRef, &Value),
    choose_one: bool,
    play: &PlayTerms,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if play.player != PlayerRef::You {
        return Err("engine:impulse held player".into());
    }
    let row = terms(play, c, t)?;
    let lasts = row.until == until::WHILE_THERE;
    // `PERMIT` alone asks what its source exiled or whether it is still its player's.
    let source = [until::ANOTHER_IS_EXILED, until::ITS_EXILER_IS_CONTROLLED].contains(&row.until);
    if play.look && !lasts || source {
        return Err("engine:impulse held window".into());
    }
    // The op's own player is the library's: the controller, for a turn or so and lands too.
    let own = *owner == PlayerRef::You && !lasts && !row.cast_only;
    let window = w::CONTROLLER.put(u16::from(!own)) | w::FACE_DOWN.put(u16::from(play.look));
    emit(owner, n, choose_one, (window, row), c, t)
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
    if c.in_mana_ability() {
        return Err("engine:impulse in a mana ability".into());
    }
    let who = player(who, t)?;
    // CR 107.1b, 121.6a: a counted amount is read as the op runs; the op
    // stages two rows a card and fails by name past its batch
    // (`gx-core::exec::m1p_impulse`).
    let n = match n {
        Value::Fixed(k) => format!("#{k}"),
        Value::Share(_) | Value::Kicks | Value::When(..) => {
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
    let i = made_for(row, c)?;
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
