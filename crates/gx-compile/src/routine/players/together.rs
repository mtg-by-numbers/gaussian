//! `gx-compile::routine::players::together`: "each player searches their
//! library for a card, puts it onto the battlefield, then shuffles" (CR 101.4,
//! 701.23): every seat makes its choice in turn order, then the cards are put
//! at once and every library is shuffled.
//!
//! | IR body | Ops |
//! |---|---|
//! | `Search`, `Put { Selected(0), Battlefield }`, `Shuffle` of the bound seat | `SET_OP s0, s0, #0`; `SET_OP sP, sP, #0`; `FOR_EACH_SEAT r, #seats, #e`, the search, `SET_OP sP, s0, #2`, `NEXT`; `BATCH_OPEN`; `FOR_EACH_IN o, sP, #e2`; `PUT_ONTO_BATTLEFIELD o, ctx.controller, #(tapped \| owner)`; `NEXT`; `BATCH_CLOSE`; `SHUFFLE` of each seat |
//!
//! `sP` (`s2` to `s5`: `s1` is the look's) is a set register no earlier line names: each seat's pick waits there
//! while the next seat chooses, in its library (a search suspends the
//! routine, so it cannot sit inside the batch). The search is of the seat's
//! own library, so each card is put under its owner, the seat that found it.
//! Any other body keeps `players::line`'s loop.

use super::super::{Compiled, Text, each_seat, line as effect, sacrifice};
use super::bind;
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::players::{ForEach, Seats};
use gx_prog::filter::seats;

/// `PUT_ONTO_BATTLEFIELD`'s owner-control flag bit (`gx-core::exec::library::put_flag::OWNER`, CR 110.2a).
const PUT_OWNER: u8 = 32;

/// Whether the body of `x` is one search of the bound seat's own library, the
/// put of what it found onto the battlefield, and any shuffles of that seat;
/// then whether the put is tapped.
fn shape(x: &ForEach) -> Option<bool> {
    let me = PlayerRef::Bound(x.binding);
    let [Effect::Library(search), Effect::Library(put), rest @ ..] = &x.body[..] else {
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
    let Library::Put {
        from: Chosen::Selected(0),
        to: Dest::Battlefield,
        tapped,
        controller,
    } = &**put
    else {
        return None;
    };
    let shuffles = rest.iter().all(|e| {
        matches!(e, Effect::Library(l)
            if matches!(&**l, Library::Shuffle(PlayerSet::One(p)) if *p == me))
    });
    (searched && *controller == me && shuffles).then_some(*tapped)
}

/// Compiles `x` as one round of choices and one simultaneous put when its body
/// has that shape (CR 101.4); `Ok(false)` leaves `x` to the loop of `players::line`.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    // Wrong compile (scenario mutant, CR 101.4): each seat searches, puts and
    // shuffles before the next one chooses.
    if t.batched || crate::toggle::on("each-search-in-turn") {
        return Ok(false);
    }
    let Some(tapped) = shape(x) else {
        return Ok(false);
    };
    let Some(picks) = (2..6).find(|&i| !sacrifice::names_set(t, i)) else {
        return Err("engine:each player searches beside a set register".into());
    };
    let code = match x.seats {
        Seats::All => seats::ALL,
        Seats::Opponents => seats::OPPONENTS,
    };
    let mark = t.next;
    t.lines.push("SET_OP s0, s0, #0".into());
    t.lines.push(format!("SET_OP s{picks}, s{picks}, #0"));
    let s = t.reg()?;
    let body_mark = t.next;
    let head = t.pc();
    t.lines.push(String::new());
    t.bound.push((x.binding, s));
    let done = effect(&bind(&x.body[0], x.binding, s), c, t);
    t.bound.pop();
    done?;
    t.release(body_mark, c);
    t.lines.push(format!("SET_OP s{picks}, s0, #2"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    t.release(mark, c);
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
    if x.body.len() > 2 {
        let who = if x.seats == Seats::All {
            PlayerSet::All
        } else {
            PlayerSet::Opponents(PlayerRef::You)
        };
        each_seat(&who, true, t, |p| format!("SHUFFLE {p}"))?;
    }
    Ok(true)
}
