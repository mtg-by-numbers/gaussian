//! `gx-compile::routine::cast_permit`: a permission to play cards for a time
//! (CR 601.3, 601.2f).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `MayPlayThisTurn(Moved(k) \| MovedWhere(k, f), cast_only)` after a mill `k` | `PERMIT o, ctx.controller, #i` for each card the mill put in a graveyard that passes `f` | 305.1, 601.3, 701.17a |
//! | `Library::MayPlayLinked { link, until, cast_only, owned }` | `LINKED_SET s0, #link`; for each card (that the controller owns, when `owned`) `PERMIT o, ctx.controller, #i` | 607.2a, 305.1, 601.3, 611.2a |
//! | `PlayGrant(x)` | `PERMIT o, seat, #i` for each card of the set (a move's, or one an `ExileUntil` or a pick kept), `i` the permission in `Compiled::permits` | 601.3, 611.2a |
//! | the same for one of them, [`Permit::one`] | one mark on each card, all of one row and in one batch | 601.3 |
//! | the same over the cards exiled with the source | one `PERMIT ctx.self, seat, #i` with [`Permit::exiled_with`]: cards exiled later in the turn are covered too; one card of them, [`Permit::one`] | 607.2a, 611.2c, 601.3 |
//! | `ExiledGains(set, Look)` | `LOOK_AT o, ctx.controller` for each card of the set | 406.3 |
//! | `ExiledGains(set, Linked)` | `LINK o, #link` for each card of the set | 607.2a |
//! | `ExiledGains(set, Suspend \| Plotted \| Foretold)` | `MAY_PLAY o, #8`, `#16` or `#32` for each card of the set | 702.62a, 702.170d, 702.143d |
//!
//! The operand is an object the `Resolve` frame has already rechecked
//! (CR 608.2b): a card that left the graveyard before this resolved is a new
//! object, and the op does nothing for it (CR 400.7).

use super::guards::resolve_obj;
use super::{Compiled, Text, filter_ref};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::{Effect, ExiledGain, GrantCount, GrantPrice, GrantUntil, PlayGrant, PlayTerms};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Relation};
use gx_ir::library::{Library, PlayUntil};
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::exiled_gains;
use gx_prog::filter::prop;
use gx_prog::side::{ONE_ROWS, Permit, price, until};
use gx_prog::spell::{Cond, turn_history};

/// The number of permission `row` in its routine (`Compiled::permits`).
pub(crate) fn made(row: Permit, c: &mut Compiled) -> Result<u8, Refusal> {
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

/// The rows of the permission `row` (CR 601.3), and the number of the first: one for each time it may be
/// given again before the first is used, when it is for one card ([`ONE_ROWS`]).
pub(super) fn made_for(row: Permit, c: &mut Compiled) -> Result<u8, Refusal> {
    let i = made(row, c)?;
    for _ in 1..if row.one { ONE_ROWS } else { 1 } {
        made(row, c)?;
    }
    Ok(i)
}

/// The condition `k` of a permission: this turn's tally of a watched filter at least 1 (#4402), or what a
/// cast asks ([`asked`](super::m1p::castcond::asked)).
fn holds(k: &gx_ir::flow::Cond, c: &mut Compiled, t: &Text<'_>) -> Result<Cond, Refusal> {
    if let gx_ir::flow::Cond::Compare(Value::Expr(e), Cmp::Ge, Value::Fixed(1)) = k
        && let Expr::Watched { edge, filter } = &**e
    {
        // It counts without a source, so a watch that leaves out its source's own entry is refused.
        let id = super::m1p::history::watch_in(*edge, filter, &mut c.watches, t.st)?;
        return Ok(turn_history(id, gx_prog::filter::cmp::GE, 1));
    }
    super::m1p::castcond::asked(k, t.st).ok_or_else(|| "engine:play permission condition".into())
}

/// The row of a permission's terms (CR 601.3, 611.2a), all but the look, for each op that gives one.
pub(super) fn terms(x: &PlayTerms, c: &mut Compiled, t: &Text<'_>) -> Result<Permit, Refusal> {
    let one = x.count == GrantCount::One;
    // Which of two prices a card is cast at names the permission that is used up.
    if one && matches!(x.price, GrantPrice::AnyType | GrantPrice::AnyColour) {
        return Err("engine:permission for one card with other mana".into());
    }
    Ok(Permit {
        until: match x.until {
            GrantUntil::EndOfTurn => until::END_OF_TURN,
            GrantUntil::EndOfNextTurn => until::END_OF_YOUR_NEXT_TURN,
            GrantUntil::NextEndStep => until::YOUR_NEXT_END_STEP,
            GrantUntil::NextTurn => until::YOUR_NEXT_TURN,
            GrantUntil::DuringNextTurn => until::DURING_YOUR_NEXT_TURN,
            GrantUntil::WhileThere => until::WHILE_THERE,
            GrantUntil::NextUpkeep => until::YOUR_NEXT_UPKEEP,
            GrantUntil::NextTurnCombatEnds => until::END_OF_COMBAT_ON_YOUR_NEXT_TURN,
            GrantUntil::AnotherExiled => until::ANOTHER_IS_EXILED,
            GrantUntil::TurnsExilerAttacked => until::TURNS_ITS_EXILER_ATTACKED,
            GrantUntil::WhileSourceControlled => until::ITS_EXILER_IS_CONTROLLED,
        },
        cast_only: x.cast_only,
        price: match &x.price {
            GrantPrice::Own => price::OWN,
            GrantPrice::AnyType => price::ANY_TYPE,
            GrantPrice::AnyColour => price::ANY_COLOUR,
            GrantPrice::Free => price::FREE,
            GrantPrice::Adventure => price::ADVENTURE,
            GrantPrice::Instead(_) | GrantPrice::More(_) => price::COST,
        },
        cost: match &x.price {
            GrantPrice::Instead(cost) => crate::casting::record_of(cost, t.st)?,
            GrantPrice::More(n) => crate::casting::more(*n),
            _ => Permit::PLAIN.cost,
        },
        spells: match &x.spells {
            Filter::Any => None,
            f => Some(crate::filter::compile(f, crate::filter::Site::Other, t.st)?),
        },
        cond: match &x.cond {
            Some(k) => holds(k, c, t)?,
            None => Cond::NONE,
        },
        into_exile: x.into_exile,
        // Wrong compile (scenario mutant, CR 614.1d): the land enters untapped.
        tapped: x.tapped && !crate::toggle::on("permit-land-enters-untapped"),
        one,
        ..Permit::PLAIN
    })
}

/// Whether the permission lasts as long as what its source exiles or does says, so that the source's
/// exile is linked ([`super::linked`], CR 607.2a).
pub(super) fn reads_exiler(x: &PlayTerms) -> bool {
    matches!(
        x.until,
        GrantUntil::AnotherExiled
            | GrantUntil::TurnsExilerAttacked
            | GrantUntil::WhileSourceControlled
    )
}

/// Refuses a permission of [`reads_exiler`] where the engine can't tell what exiled the card: the face
/// has the one link that is read, and "another card" ends that of one card, exiled alone.
fn refuse_unlinked(x: &PlayTerms, t: &Text<'_>) -> Result<(), Refusal> {
    use super::linked::{face_link, mapped};
    let tops = crate::walk::all(t.effects);
    let mut tops = tops.iter().filter_map(|e| match e {
        Effect::Library(l) => match &**l {
            Library::ExileTop { n, .. } => Some(*n == Value::Fixed(1)),
            _ => None,
        },
        _ => None,
    });
    let alone = tops.next() == Some(true) && tops.next().is_none();
    if reads_exiler(x) && !(alone && face_link() == Some(0) && mapped(0) == 0) {
        return Err("engine:permission that asks what its source exiled".into());
    }
    Ok(())
}

/// Compiles `PlayGrant`: the permission is a row of the program, and each card of the set gets a
/// mark that names it.
pub(super) fn grant(x: &PlayGrant, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let row = terms(&x.play, c, t)?;
    refuse_unlinked(&x.play, t)?;
    if let Some((link, rest)) = super::linked::picked(&x.cards) {
        return grant_exiled_with(&x.play, &x.cards, row, (link, &rest), c, t);
    }
    // The marks of one permission for one of several cards are of one batch: `PERMIT` looks for the
    // first of its rows that no card has yet, and finds the same one for each of them.
    if row.one {
        use super::results::{fact::MILLED, facts, read};
        // Of cards in graveyards the engine knows by which permission a spell is cast, and not a land played.
        let known = |k| row.cast_only || facts(k, t) & MILLED == 0;
        if t.batched || !read(&x.cards).is_some_and(|r| known(r.k)) {
            return Err("engine:play permission for a number of cards".into());
        }
    }
    // CR 611.2a: a permission for the source is for the card in exile or a graveyard, nowhere else.
    if x.cards == ObjSet::One(ObjRef::SourceBecame)
        && !matches!(
            t.became,
            gx_ir::filter::Zone::Exile | gx_ir::filter::Zone::Graveyard
        )
    {
        return Err("engine:permission for a source not in exile or a graveyard".into());
    }
    // Wrong compile (scenario mutant, CR 601.3): each of them may be played.
    let one = row.one && !crate::toggle::on("one-of-moved-cards-is-each");
    let i = made_for(Permit { one, ..row }, c)?;
    // Wrong compile (scenario mutant, CR 601.3): the controller may play them, whoever the text names.
    let who = if crate::toggle::on("play-grant-to-the-controller") {
        super::value::player(&PlayerRef::You, t)?
    } else {
        super::value::player(&x.play.player, t)?
    };
    // A permission for the card a loop binds, said as one of the cards the move exiled (CR 608.2c, 611.2a).
    let cards = match (&x.cards, x.play.player) {
        (
            ObjSet::MovedWhere(_, f),
            PlayerRef::OwnerOf(ObjRef::Bound(n)) | PlayerRef::ControllerOf(ObjRef::Bound(n)),
        ) if **f == Filter::Zone(gx_ir::filter::Zone::Exile) => ObjSet::One(ObjRef::Bound(n)),
        (other, _) => other.clone(),
    };
    let Some(cards) = own_of(&cards, x.play.player) else {
        return super::each_obj::each_obj(&cards, false, false, t, c, |o| {
            format!("PERMIT {o}, {who}, #{i}")
        });
    };
    let own = t.reg()?;
    super::each_obj::each_obj_ops(&cards, (false, false, false), t, c, |o, lines| {
        // Wrong compile (scenario mutant, CR 601.3): each player may play the cards of all.
        if !crate::toggle::on("play-grant-to-each-for-all") {
            lines.push(format!("GET r{own}, {o}, #{}", prop::OWNER));
            lines.push(format!("EQ r{own}, r{own}, {who}"));
            lines.push(format!("JUMP_IF_NOT r{own}, #{}", lines.len() + 2));
        }
        lines.push(format!("PERMIT {o}, {who}, #{i}"));
    })
}

/// The set `cards` without the test that the player `who` of a loop over players owns each, when it has that test: "each
/// opponent ... may play that card" is about the player's own (CR 608.2c).
fn own_of(cards: &ObjSet, who: PlayerRef) -> Option<ObjSet> {
    let (ObjSet::MovedWhere(k, f), PlayerRef::Bound(n)) = (cards, who) else {
        return None;
    };
    let Filter::AllOf(all) = &**f else {
        return None;
    };
    let is = |f: &&Filter| **f == Filter::Owner(Relation::Bound(n));
    let rest: Vec<Filter> = all.iter().filter(|f| !is(f)).cloned().collect();
    (rest.len() + 1 == all.len()).then(|| ObjSet::MovedWhere(*k, Box::new(Filter::AllOf(rest))))
}

/// [`grant`] over the cards exiled with the source under `link`: one mark names the source (there or
/// gone, CR 607.2a), since the permission changes no characteristics of the cards and so covers those
/// exiled after it began (CR 611.2c).
fn grant_exiled_with(
    x: &PlayTerms,
    cards: &ObjSet,
    mut row: Permit,
    (link, rest): (u8, &Filter),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let plain = row.until == until::END_OF_TURN
        && row.cond == Cond::NONE
        && !(row.into_exile || x.look)
        && *rest == Filter::Any;
    // The engine reads the first link of a face, and no other.
    if !plain || super::linked::mapped(link) != 0 {
        return Err("engine:permission over the cards exiled with the source".into());
    }
    // Wrong compile (scenario mutant, CR 611.2c): it covers the cards that are in exile as it begins.
    if crate::toggle::on("exiled-with-permit-locks-its-cards") {
        let i = made(row, c)?;
        let who = super::value::player(&x.player, t)?;
        return super::each_obj::each_obj(cards, false, false, t, c, |o| {
            format!("PERMIT {o}, {who}, #{i}")
        });
    }
    row.exiled_with = true;
    let i = made_for(row, c)?;
    let who = super::value::player(&x.player, t)?;
    t.lines.push(format!("PERMIT ctx.self, {who}, #{i}"));
    Ok(())
}

/// Compiles `ExiledGains`: each card of `set` still in exile gains suspend, becomes plotted or is
/// seen by the controller.
pub(super) fn gains(
    set: &ObjSet,
    gain: ExiledGain,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let flag = match gain {
        // Wrong compile (scenario mutant, CR 406.3): the player may not look at the cards.
        ExiledGain::Look if crate::toggle::on("exiled-cards-unseen") => return Ok(()),
        ExiledGain::Look => {
            let who = super::value::player(&PlayerRef::You, t)?;
            return super::each_obj::each_obj(set, false, false, t, c, |o| {
                format!("LOOK_AT {o}, {who}")
            });
        }
        ExiledGain::Linked => {
            let link = super::linked::face_link().ok_or("engine:linked exile nothing reads")?;
            // Wrong compile (scenario mutant `ExiledSpellUnlinked`): under a link that nothing reads.
            let link = link + u8::from(crate::toggle::on("resolved-spell-unlinked"));
            return super::each_obj::each_obj(set, false, false, t, c, |o| {
                format!("LINK {o}, #{link}")
            });
        }
        ExiledGain::Suspend => exiled_gains::SUSPEND,
        ExiledGain::Plotted => exiled_gains::PLOTTED,
        // Wrong compile (scenario mutant, CR 702.143d): the card is exiled and no more.
        ExiledGain::Foretold if crate::toggle::on("becomes-foretold-dropped") => return Ok(()),
        ExiledGain::Foretold => exiled_gains::FORETOLD,
    };
    if gain != ExiledGain::Foretold {
        return super::each_obj::each_obj(set, false, false, t, c, |o| {
            format!("MAY_PLAY {o}, #{flag}")
        });
    }
    // CR 702.143d: the owner may look at the card as long as it remains in exile.
    let whose = t.reg()?;
    super::each_obj::each_obj_ops(set, (false, false, false), t, c, |o, lines| {
        lines.push(format!("MAY_PLAY {o}, #{flag}"));
        lines.push(format!("GET r{whose}, {o}, #{}", prop::OWNER));
        lines.push(format!("LOOK_AT {o}, r{whose}"));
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
