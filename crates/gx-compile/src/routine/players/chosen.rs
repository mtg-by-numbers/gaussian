//! `gx-compile::routine::players::chosen`: "each player chooses cards from
//! their hand and moves them" (CR 101.4, 608.2d): every seat chooses in turn
//! order, then all the chosen cards move at once.
//!
//! | IR body | Ops |
//! |---|---|
//! | one `ChooseCards { player: bound seat, set: that seat's hand or graveyard, to: hand, graveyard, exile, (one card) library or the battlefield }` | `SET_OP sP, sP, #0`; `FOR_EACH_SEAT r, #seats, #e`, the seat's `CHOOSE_HAND`, `SET_OP sP, s, #2`, `NEXT`; `MOVE_SET sP, #zone, #cause`, or for the battlefield `BATCH_OPEN`; `FOR_EACH_IN o, sP, #e2`; `PUT_ONTO_BATTLEFIELD o, ctx.controller, #(tapped \| owner)`; `NEXT`; `BATCH_CLOSE` |
//!
//! The same under one `If` of the loop's player ("each player who received no votes may put a card"): the choice of
//! a seat the condition does not hold for is jumped over, before anything moves (CR 101.4, 608.2c).
//!
//! `sP` is a set register no earlier line names; a seat's pick waits there
//! while the next seat chooses, so a later chooser sees none of the earlier
//! moves. Several cards a seat puts into its library refuse by name (their
//! order is its owner's to choose, CR 401.4, and the union has no owner).
//! Any other body keeps `players::line`'s loop.

use super::super::{Compiled, Text, put_from_hand, results, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseCards, Destination, Effect};
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::players::ForEach;

/// `PUT_ONTO_BATTLEFIELD`'s owner-control flag bit (`gx-core::exec::library::put_flag::OWNER`, CR 110.2a).
const PUT_OWNER: u8 = 32;

/// Whether the body of `x` is a pick this module compiles: by the bound seat, or by the
/// controller of a card of each seat's graveyard (CR 608.2d), and not put attached.
pub(super) fn takes(x: &ForEach) -> bool {
    let Some((Effect::ChooseCards(pick), _)) = super::gather::sole(&x.body) else {
        return false;
    };
    let bound = PlayerRef::Bound(x.binding);
    let theirs = matches!(
        &pick.set,
        ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::One(p)), .. } if *p == bound
    );
    (pick.player == bound || (theirs && pick.player == PlayerRef::You))
        && !matches!(pick.to, Some(Destination::BattlefieldAttached(_)))
}

/// Compiles `x` as one round of choices and one simultaneous move when its
/// body has that shape; `Ok(false)` leaves `x` to the loop of `players::line`.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    let Some((Effect::ChooseCards(pick), only)) = super::gather::sole(&x.body) else {
        return Ok(false);
    };
    if !takes(x) || t.batched {
        return Ok(false);
    }
    let theirs = pick.player == PlayerRef::You;
    // `to: None` is the battlefield (CR 110.2a): every card enters under its
    // owner, the seat that chose it from its own hand or graveyard.
    let moved = match pick.to {
        Some(Destination::BattlefieldYours) => None,
        Some(d) => Some(put_from_hand::set_move(d, pick.n, c)?),
        None => None,
    };
    let Some(all) = (1..6).find(|&i| !sacrifice::names_set(t, i)) else {
        return Err("engine:each player chooses cards beside a set register".into());
    };
    let code = super::super::seats::code(x.seats);
    // Wrong compile (scenario mutant, CR 101.4): each seat's cards move
    // before the next one chooses.
    let in_turn = crate::toggle::on("each-choose-move-in-turn");
    let mark = t.next;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let s = t.reg()?;
    let body_mark = t.next;
    let head = t.pc();
    t.lines.push(String::new());
    let gather = if in_turn { None } else { Some(all) };
    // Wrong compile (scenario mutant): every seat chooses, whatever the condition says of it.
    let only = only.filter(|_| !crate::toggle::on("each-chooses-whatever-is-asked"));
    let over = only.map(|k| super::gather::passed_over((x.binding, k), s, c, t));
    let over = over.transpose()?;
    self::pick(pick, s, gather, c, t)?;
    if let Some(over) = over {
        let next = t.pc();
        super::super::flow::fill(t, over, format!("JUMP #{next}"));
    }
    t.release(body_mark, c);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    t.release(mark, c);
    if in_turn {
        return Ok(true);
    }
    match moved {
        Some(to) => move_all(all, to, t)?,
        None => {
            // Wrong compile (scenario mutant): each card enters under its owner.
            let owners = crate::toggle::on("yours-put-under-chooser");
            put_all(
                all,
                (pick.tapped, owners || (pick.to.is_none() && !theirs)),
                t,
            )?;
        }
    }
    Ok(true)
}

/// The seat in register `s` makes the pick `x` of a loop over the players, of its own cards or, when the
/// ability's controller picks, of a card of its graveyard. The picks join `gather`, or move at once.
pub(super) fn pick(
    x: &ChooseCards,
    s: u8,
    gather: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mut one = x.clone();
    let seat = PlayerRef::Target(s);
    if let ObjSet::Zone {
        zone: Zone::Graveyard,
        players,
        ..
    } = &mut one.set
        && matches!(players, Some(PlayerSet::One(PlayerRef::Bound(_))))
    {
        *players = Some(PlayerSet::One(seat));
    }
    if one.player != PlayerRef::You {
        one.player = seat;
    }
    // CR 608.2d: a card that its own player puts onto the battlefield is chosen and put in one instruction.
    let enter = x.player != PlayerRef::You && put_from_hand::enters_battlefield(&one);
    put_from_hand::cards_into(&one, gather, enter, c, t)
}

/// Whether `x` is a pick by the looped player `me` of cards of their own graveyard, for exile.
pub(super) fn takes_own(x: &ChooseCards, me: PlayerRef) -> bool {
    let own = matches!(
        &x.set,
        ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::One(p)), .. } if *p == me
    );
    own && x.player == me && !x.upto && x.to == Some(Destination::Exile)
}

/// Moves the cards of `s{all}`, picked for `x` by every player, at once (CR 101.4).
pub(super) fn moved(
    x: &ChooseCards,
    all: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let to = x.to.ok_or("engine:choose cards set")?;
    let to = put_from_hand::set_move(to, x.n, c)?;
    move_all(all, to, t)
}

/// Moves the cards of `s{all}` to the zone, and with the cause, of `to`.
fn move_all(all: u8, (zone, cause, _): (u16, u8, bool), t: &mut Text<'_>) -> Result<(), Refusal> {
    t.lines.push(format!("MOVE_SET s{all}, #{zone}, #{cause}"));
    results::record_this_way_reg(t, all);
    crate::routine::linked::moved(all, zone, t)
}

/// Puts every card of `s{all}` onto the battlefield as one batch (CR 101.4,
/// 603.2: an "enters" trigger sees all of them), each under its owner
/// (`PUT_OWNER`) or, when `owners` is false, under the ability controller
/// (CR 110.2a), tapped when `tapped`.
fn put_all(all: u8, (tapped, owners): (bool, bool), t: &mut Text<'_>) -> Result<(), Refusal> {
    let enter = crate::routine::entering::take(t);
    let o = t.reg()?;
    // CR 400.7, 608.2c: a later instruction reads the permanents that arrived.
    let arrived = if t.this_way.read() {
        let set = sacrifice::free_set(t, "each player chooses cards")?;
        t.lines.push(format!("COLLECT_NEXT s{set}"));
        Some(set)
    } else {
        None
    };
    t.lines.push("BATCH_OPEN".into());
    let at = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!(
        "PUT_ONTO_BATTLEFIELD r{o}, ctx.controller, #{}",
        u8::from(tapped) | if owners { PUT_OWNER } else { 0 }
    ));
    crate::routine::entering::with(&enter, &format!("r{o}"), &mut t.lines);
    t.lines.push(format!("NEXT #{at}"));
    let out = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    t.lines[at] = format!("FOR_EACH_IN r{o}, s{all}, #{out}");
    if let Some(set) = arrived {
        results::record_this_way_reg(t, set);
    }
    Ok(())
}
