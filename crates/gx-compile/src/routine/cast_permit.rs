//! `gx-compile::routine::cast_permit`: a permission to play cards for a time
//! (CR 601.3, 601.2f).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `MayPlayThisTurn(Moved(k) \| MovedWhere(k, f), cast_only)` after a mill `k` | `PERMIT o, ctx.controller, #i` for each card the mill put in a graveyard that passes `f` | 305.1, 601.3, 701.17a |
//! | `Library::MayPlayLinked { link, until, cast_only, owned }` | `LINKED_SET s0, #link`; for each card (that the controller owns, when `owned`) `PERMIT o, ctx.controller, #i` | 607.2a, 305.1, 601.3, 611.2a |
//! | `PlayGrant(x)` | `PERMIT o, seat, #i` for each card of the set (a move's, or one an `ExileUntil` or a pick kept), `i` the permission in `Compiled::permits` | 601.3, 611.2a |
//! | the same over the cards exiled with the source | one `PERMIT ctx.self, seat, #i` with [`Permit::exiled_with`]: cards exiled later in the turn are covered too; one card of them, [`Permit::one`] | 607.2a, 611.2c, 601.3 |
//! | `ExiledGains(set, Suspend \| Plotted)` | `MAY_PLAY o, #8` or `#16` for each card of the set | 702.62a, 702.170d |
//!
//! The operand is an object the `Resolve` frame has already rechecked
//! (CR 608.2b): a card that left the graveyard before this resolved is a new
//! object, and the op does nothing for it (CR 400.7).

use super::guards::resolve_obj;
use super::{Compiled, Text, filter_ref};
use crate::filter::Refusal;
use gx_ir::effect::{ExiledGain, GrantCount, GrantPrice, GrantUntil, PlayGrant};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};
use gx_ir::library::{Library, PlayUntil};
use gx_prog::casting::exiled_gains;
use gx_prog::side::{ONE_ROWS, Permit, price, until};
use gx_prog::spell::Cond;

/// The number of permission `row` in its routine (`Compiled::permits`).
pub(super) fn made(row: Permit, c: &mut Compiled) -> Result<u8, Refusal> {
    // The loop fingerprint tells apart what its condition does (CR 104.4b, 733.4).
    c.tally.row(&row.cond);
    let i = u8::try_from(c.permits.len()).map_err(|_| "engine:play permissions of a routine")?;
    c.permits.push(row);
    Ok(i)
}

/// The permission to play a card for its own cost until `until`.
pub(super) fn own(until: PlayUntil, cast_only: bool) -> Permit {
    Permit {
        until: match until {
            PlayUntil::ThisTurn => until::END_OF_TURN,
            PlayUntil::EndOfYourNextTurn => until::END_OF_YOUR_NEXT_TURN,
            PlayUntil::YourNextEndStep => until::YOUR_NEXT_END_STEP,
        },
        cast_only,
        ..Permit::PLAIN
    }
}

/// Compiles `PlayGrant`: the permission is a row of the program, and each card of the set gets a
/// mark that names it.
pub(super) fn grant(x: &PlayGrant, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let row = Permit {
        until: match x.until {
            GrantUntil::EndOfTurn => until::END_OF_TURN,
            GrantUntil::EndOfNextTurn => until::END_OF_YOUR_NEXT_TURN,
            GrantUntil::NextEndStep => until::YOUR_NEXT_END_STEP,
            GrantUntil::NextTurn => until::YOUR_NEXT_TURN,
            GrantUntil::DuringNextTurn => until::DURING_YOUR_NEXT_TURN,
            GrantUntil::WhileThere => until::WHILE_THERE,
        },
        cast_only: x.cast_only,
        price: match x.price {
            GrantPrice::Own => price::OWN,
            GrantPrice::AnyType => price::ANY_TYPE,
            GrantPrice::AnyColour => price::ANY_COLOUR,
            GrantPrice::Free => price::FREE,
        },
        spells: match &x.spells {
            Filter::Any => None,
            f => Some(crate::filter::compile(f, crate::filter::Site::Other, t.st)?),
        },
        cond: match &x.cond {
            Some(k) => {
                super::m1p::castcond::asked(k, t.st).ok_or("engine:play permission condition")?
            }
            None => Cond::NONE,
        },
        into_exile: x.into_exile,
        ..Permit::PLAIN
    };
    if let Some((link, rest)) = super::linked::picked(&x.cards) {
        return grant_exiled_with(x, row, link, &rest, c, t);
    }
    if x.count != GrantCount::Each {
        return Err("engine:play permission for a number of cards".into());
    }
    // CR 611.2a: a permission for the source is for the card the cost put into exile, nowhere else.
    if x.cards == ObjSet::One(ObjRef::SourceBecame) && t.became != gx_ir::filter::Zone::Exile {
        return Err("engine:permission for a source not in exile".into());
    }
    let i = made(row, c)?;
    // Wrong compile (scenario mutant, CR 601.3): the controller may play them, whoever the text names.
    let who = if crate::toggle::on("play-grant-to-the-controller") {
        super::value::player(&gx_ir::filter::PlayerRef::You, t)?
    } else {
        super::value::player(&x.player, t)?
    };
    // Wrong compile (scenario mutant, CR 406.3): the player may play the cards and not look at them.
    if x.look && !crate::toggle::on("play-grant-hides-the-cards") {
        super::each_obj::each_obj(&x.cards, false, false, t, c, |o| {
            format!("LOOK_AT {o}, {who}")
        })?;
    }
    super::each_obj::each_obj(&x.cards, false, false, t, c, |o| {
        format!("PERMIT {o}, {who}, #{i}")
    })
}

/// [`grant`] over the cards exiled with the source under `link`: one mark names the source (there or
/// gone, CR 607.2a), since the permission changes no characteristics of the cards and so covers those
/// exiled after it began (CR 611.2c).
fn grant_exiled_with(
    x: &PlayGrant,
    mut row: Permit,
    link: u8,
    rest: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let plain = row.until == until::END_OF_TURN
        && row.cond == Cond::NONE
        && !(row.into_exile || x.look)
        && *rest == Filter::Any;
    row.one = x.count == GrantCount::One;
    // Which of two prices a card is cast at names the permission that is used up.
    let priced = !row.one || matches!(row.price, price::OWN | price::FREE);
    // The engine reads the first link of a face, and no other.
    if !plain || !priced || super::linked::mapped(link) != 0 {
        return Err("engine:permission over the cards exiled with the source".into());
    }
    // Wrong compile (scenario mutant, CR 611.2c): it covers the cards that are in exile as it begins.
    if crate::toggle::on("exiled-with-permit-locks-its-cards") {
        let i = made(row, c)?;
        let who = super::value::player(&x.player, t)?;
        return super::each_obj::each_obj(&x.cards, false, false, t, c, |o| {
            format!("PERMIT {o}, {who}, #{i}")
        });
    }
    row.exiled_with = true;
    let i = made(row, c)?;
    if row.one {
        for _ in 1..ONE_ROWS {
            made(row, c)?;
        }
    }
    let who = super::value::player(&x.player, t)?;
    t.lines.push(format!("PERMIT ctx.self, {who}, #{i}"));
    Ok(())
}

/// Compiles `ExiledGains`: each card of `set` still in exile gains suspend or becomes plotted.
pub(super) fn gains(
    set: &ObjSet,
    gain: ExiledGain,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let flag = match gain {
        ExiledGain::Suspend => exiled_gains::SUSPEND,
        ExiledGain::Plotted => exiled_gains::PLOTTED,
    };
    super::each_obj::each_obj(set, false, false, t, c, |o| {
        format!("MAY_PLAY {o}, #{flag}")
    })
}

/// Compiles a play permission of `Library` (CR 305.1, 601.3, 611.2a).
pub(super) fn permit(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Library::MayPlayLinked { .. } => play_linked(x, c, t),
        _ => play_until(x, c, t),
    }
}

/// Compiles `Library::MayPlayUntil` (CR 305.1, 601.3, 611.2a): marks one card
/// in exile (or a graveyard) playable for `until`.
fn play_until(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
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
    let until = match crate::toggle::on("may-play-until-this-turn") {
        true => PlayUntil::ThisTurn,
        false => until,
    };
    let i = made(own(until, cast_only), c)?;
    super::if_there(&obj, t, |t| {
        t.lines.push(format!("PERMIT {obj}, ctx.controller, #{i}"));
        Ok(())
    })
}

/// Compiles `Library::MayPlayLinked` (CR 607.2a, 305.1, 601.3, 611.2a): the
/// cards in exile linked to the source under `link` as it resolves, each
/// (the controller's own, when `owned`) with one permission.
fn play_linked(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::MayPlayLinked {
        link,
        until,
        cast_only,
        owned,
    } = *x
    else {
        return Err("compile:not a play permission".into());
    };
    if t.found_live {
        return Err("engine:linked set in a batch".into());
    }
    let mark = t.next;
    let flt = if owned {
        Some(filter_ref(c, &Filter::Owner(Relation::You), t)?)
    } else {
        None
    };
    let link = super::linked::mapped(link);
    let o = t.reg()?;
    let yes = t.reg()?;
    t.lines.push(format!("LINKED_SET s0, #{link}"));
    let head = t.pc();
    t.lines.push(String::new());
    let skip = t.pc();
    if let Some(f) = &flt {
        t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
        t.lines.push(String::new());
    }
    let i = made(own(until, cast_only), c)?;
    t.lines.push(format!("PERMIT r{o}, ctx.controller, #{i}"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    if flt.is_some()
        && let Some(l) = t.lines.get_mut(skip + 1)
    {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// Compiles the play permission over the cards a mill moved, or a look exiled (CR 305.1, 601.3):
/// one `PERMIT` per card still in the public zone it went to (CR 701.17c).
/// Any other set refuses.
pub(super) fn play(
    set: &ObjSet,
    cast_only: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    use super::results::fact::{EXILED, MILLED};
    let Some(r) = super::results::read(set)
        .filter(|r| super::results::facts(r.k, t) & (MILLED | EXILED) != 0)
    else {
        return Err(super::results::THIS_WAY.into());
    };
    let i = made(own(PlayUntil::ThisTurn, cast_only), c)?;
    super::mill_this_way::each_moved(r.k, r.filter_or_any(), false, c, t, |o| {
        format!("PERMIT {o}, ctx.controller, #{i}")
    })
}
