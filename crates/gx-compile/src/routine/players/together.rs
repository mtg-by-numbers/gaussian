//! `gx-compile::routine::players::together`: "each player searches their
//! library for a card, puts it onto the battlefield or into their hand, then
//! shuffles" (CR 101.4, 608.2e, 701.23): every seat makes its choice in turn
//! order, then the cards are revealed (when the text says so) and moved at once
//! and every library is shuffled. In "each player may search", each seat
//! answers and searches before the next is asked, and only a seat that said yes
//! shuffles.
//!
//! | IR body | Ops |
//! |---|---|
//! | `Search`, `Put { Selected(0), Battlefield }`, `Shuffle` of the bound seat | `SET_OP s0, s0, #0`; `SET_OP sP, sP, #0`; `FOR_EACH_SEAT r, #seats, #e`, the search, `SET_OP sP, s0, #2`, `NEXT`; `BATCH_OPEN`; `FOR_EACH_IN o, sP, #e2`; `PUT_ONTO_BATTLEFIELD o, ctx.controller, #(tapped \| owner)`; `NEXT`; `BATCH_CLOSE`; `SHUFFLE` of each seat |
//!
//! A body that puts into the hand has `MOVE_SET sP, #1, #0` for the battlefield
//! put, after a batch of `REVEAL o` over `sP` when the cards are revealed
//! (CR 701.20a).
//!
//! A "may" body (`MayBy` the bound seat over those steps) adds `CHOOSE_MAY r, rs`
//! and a jump past the search. The seats that said yes are the bits of `rM`,
//! each seat's own bit (`GET rB, rs, #SEAT_BIT`), since a player may leave the
//! game between its answer and the end (CR 104.3a, 800.4a); a second
//! `FOR_EACH_SEAT` after the put shuffles the seats whose bit is set.
//!
//! A body under an [`Effect::If`] of the looped seat ("each player who discarded a
//! card this way may") tests the seat before it is asked and jumps past the rest.
//!
//! `sP` (`s2` to `s5`: `s1` is the look's) is a set register no earlier line names: each seat's pick waits there
//! while the next seat chooses, in its library (a search suspends the
//! routine, so it cannot sit inside the batch). The search is of the seat's
//! own library, so each card is put under its owner, the seat that found it.
//! Any other body keeps `players::line`'s loop.

use super::super::flow;
use super::super::library::look::{each_in, reveal_mask};
use super::super::{Compiled, Text, each_seat, line as effect, sacrifice};
use super::{bind, cond};
use crate::filter::Refusal;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::players::{ForEach, Seats};
use gx_prog::filter::{prop, seats};

/// `PUT_ONTO_BATTLEFIELD`'s owner-control flag bit (`gx-core::exec::library::put_flag::OWNER`, CR 110.2a).
const PUT_OWNER: u8 = 32;

/// Where the body puts what each seat found.
#[derive(Clone, Copy)]
enum Into {
    Battlefield { tapped: bool },
    Hand { revealed: bool },
}

/// What [`shape`] found: the search and where its cards go; `may` when each
/// seat is asked first (CR 608.2d).
struct Found<'a> {
    search: &'a Effect,
    into: Into,
    may: bool,
    shuffles: bool,
    /// The seats that are asked, when not every looped one is.
    only: Option<&'a Cond>,
}

/// Whether the body of `x` is one search of the bound seat's own library, the
/// put of what it found onto the battlefield or into its hand (revealed first
/// or not), and any shuffles of that seat, with or without that seat's "may"
/// around them.
fn shape(x: &ForEach) -> Option<Found<'_>> {
    let me = PlayerRef::Bound(x.binding);
    // "Each player who discarded a card this way may": the test of a seat, then its "may".
    let (only, steps) = match &x.body[..] {
        [
            Effect::If {
                cond,
                then,
                otherwise,
            },
        ] if otherwise.is_empty() && matches!(then[..], [Effect::MayBy(..)]) => {
            (Some(cond), &then[..])
        }
        body => (None, body),
    };
    let (may, body) = match steps {
        [Effect::MayBy(who, steps)] if *who == me => (true, &steps[..]),
        body => (false, body),
    };
    let [found @ Effect::Library(search), rest @ ..] = body else {
        return None;
    };
    let revealed = matches!(rest.first(), Some(Effect::Library(l))
        if matches!(**l, Library::RevealFound(0)));
    let [Effect::Library(put), rest @ ..] = rest.get(usize::from(revealed)..)? else {
        return None;
    };
    let searched = match &**search {
        Library::Search {
            searcher,
            owner,
            into: 0,
            ..
        }
        | Library::SearchUpTo {
            searcher,
            owner,
            into: 0,
            ..
        } => *searcher == me && *owner == me,
        _ => false,
    };
    let into = match &**put {
        Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Battlefield,
            tapped,
            controller,
        } if *controller == me && !revealed => Into::Battlefield { tapped: *tapped },
        Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Zone(Destination::Hand),
            ..
        } => Into::Hand { revealed },
        _ => return None,
    };
    let shuffles = rest.iter().all(|e| {
        matches!(e, Effect::Library(l)
            if matches!(&**l, Library::Shuffle(PlayerSet::One(p)) if *p == me))
    });
    (searched && shuffles).then_some(Found {
        search: found,
        into,
        may,
        shuffles: !rest.is_empty(),
        only,
    })
}

/// Compiles `x` as one round of choices and one simultaneous put when its body
/// has that shape (CR 101.4); `Ok(false)` leaves `x` to the loop of `players::line`.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    // Wrong compile (scenario mutant, CR 101.4): each seat searches, puts and
    // shuffles before the next one chooses.
    if t.batched || crate::toggle::on("each-search-in-turn") {
        return Ok(false);
    }
    let Some(found) = shape(x) else {
        return Ok(false);
    };
    // The wrong compiles of an asked "may" are the plain loop's to write.
    if found.may
        && (crate::toggle::on("split-found-choice-skipped")
            || crate::toggle::on("may-by-controller-decides"))
    {
        return Ok(false);
    }
    let Some(picks) = (2..6).find(|&i| !sacrifice::names_set(t, i)) else {
        return Err("engine:each player searches beside a set register".into());
    };
    let code = match x.seats {
        Seats::All => seats::ALL,
        Seats::Opponents => seats::OPPONENTS,
    };
    let mark = t.next;
    // The yes answers, one bit for each seat.
    let yes = if found.may {
        let mask = t.reg()?;
        t.lines.push(format!("SUB r{mask}, r{mask}, r{mask}"));
        Some(mask)
    } else {
        None
    };
    choose(x, &found, (code, picks), yes, c, t)?;
    match found.into {
        Into::Battlefield { tapped } => put(tapped, picks, c, t)?,
        Into::Hand { revealed } => to_hand(revealed, picks, c, t)?,
    }
    match yes {
        _ if !found.shuffles => {}
        Some(mask) => shuffle_yes(code, mask, c, t)?,
        None => {
            let who = if x.seats == Seats::All {
                PlayerSet::All
            } else {
                PlayerSet::Opponents(PlayerRef::You)
            };
            each_seat(&who, true, t, |p| format!("SHUFFLE {p}"))?;
        }
    }
    t.release(mark, c);
    Ok(true)
}

/// The loop of choices: each seat in turn order is asked, when it may, and
/// searches; what it finds joins the set `picks`.
fn choose(
    x: &ForEach,
    found: &Found<'_>,
    (code, picks): (u16, u8),
    yes: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    t.lines.push("SET_OP s0, s0, #0".into());
    t.lines.push(format!("SET_OP s{picks}, s{picks}, #0"));
    let s = t.reg()?;
    let body_mark = t.next;
    let head = t.pc();
    t.lines.push(String::new());
    // Wrong compile (scenario mutant, CR 608.2c): every looped seat is asked.
    let only = found
        .only
        .filter(|_| !crate::toggle::on("per-player-asks-everyone"));
    let out = match only {
        Some(k) => {
            t.bound.push((x.binding, s));
            let d = flow::test(&cond(k, x.binding, s), c, t);
            t.bound.pop();
            let d = d?;
            let at = flow::hole(t);
            t.release(body_mark, c);
            Some((at, d))
        }
        None => None,
    };
    let skip = match yes {
        Some(_) => {
            let d = t.reg()?;
            t.lines.push(format!("CHOOSE_MAY r{d}, r{s}"));
            let at = t.pc();
            t.lines.push(String::new());
            t.release(body_mark, c);
            Some((at, d))
        }
        None => None,
    };
    t.bound.push((x.binding, s));
    let done = effect(&bind(found.search, x.binding, s), c, t);
    t.bound.pop();
    done?;
    t.release(body_mark, c);
    t.lines.push(format!("SET_OP s{picks}, s0, #2"));
    if let (Some(mask), Some((at, d))) = (yes, skip) {
        let bit = t.reg()?;
        t.lines.push(seat_bit(bit, s));
        t.lines.push(format!("ADD r{mask}, r{mask}, r{bit}"));
        t.release(body_mark, c);
        let past = t.pc();
        t.lines[at] = format!("JUMP_IF_NOT r{d}, #{past}");
    }
    if let Some((at, d)) = out {
        let past = t.pc();
        flow::fill(t, at, format!("JUMP_IF_NOT {d}, #{past}"));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    t.release(mark, c);
    Ok(())
}

/// Puts the cards of the set `picks` onto the battlefield at once, each under
/// its owner.
fn put(tapped: bool, picks: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    let o = t.reg()?;
    let flags = u8::from(tapped) | PUT_OWNER;
    t.lines.push("BATCH_OPEN".into());
    let at = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!(
        "PUT_ONTO_BATTLEFIELD r{o}, ctx.controller, #{flags}"
    ));
    t.lines.push(format!("NEXT #{at}"));
    let out = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    t.lines[at] = format!("FOR_EACH_IN r{o}, s{picks}, #{out}");
    t.found_live = false;
    t.release(mark, c);
    Ok(())
}

/// Reveals the cards of the set `picks` at once when `revealed`, then moves
/// them to their owners' hands at once (CR 701.20a, 608.2e).
fn to_hand(revealed: bool, picks: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    if revealed {
        let o = t.reg()?;
        each_in(picks, o, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    }
    t.lines.push(format!("MOVE_SET s{picks}, #1, #0"));
    t.found_live = false;
    t.release(mark, c);
    Ok(())
}

/// `GET` of the bit of the seat in `s` into `bit`.
fn seat_bit(bit: u8, s: u8) -> String {
    format!("GET r{bit}, r{s}, #{}", prop::SEAT_BIT)
}

/// Shuffles the library of each seat whose bit of `mask` is set.
fn shuffle_yes(code: u16, mask: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    let (s, bit, odd) = (t.reg()?, t.reg()?, t.reg()?);
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(seat_bit(bit, s));
    // `odd` is the low bit of `mask / bit`.
    t.lines.push(format!("DIV r{bit}, r{mask}, r{bit}"));
    t.lines.push(format!("DIV r{odd}, r{bit}, #2"));
    t.lines.push(format!("ADD r{odd}, r{odd}, r{odd}"));
    t.lines.push(format!("NE r{odd}, r{bit}, r{odd}"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("SHUFFLE r{s}"));
    let next = t.pc();
    t.lines[skip] = format!("JUMP_IF_NOT r{odd}, #{next}");
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    t.release(mark, c);
    Ok(())
}
