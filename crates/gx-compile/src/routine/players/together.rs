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
//! card this way may", "each of them" of two target players) tests the seat before it
//! is asked and jumps past the rest; only a seat that passed shuffles.
//!
//! "Shuffles and puts that card on top" (CR 401.4) is the shuffles, then `MOVE_SET sP, #0, #0`.
//!
//! A scry or surveil in the place of the search (CR 701.22c) is three rounds: the seats answer,
//! all that act look (`TAKE_TOP sP, rs, #n`; a `LOOK_AT` of each), then each decides (`SCRY`).
//! Any other loop with a scry or surveil of its own seat is refused ([`left`]): it would take the
//! players one by one.
//!
//! "Each player may discard their hand and draw" (CR 608.2e) has a round for each step: the seats
//! answer, the hands of all that said yes are discarded as one batch, then they draw one after the
//! other (CR 121.2c). So have a hand every player discards, and tokens each of them may create.
//!
//! `sP` (`s2` to `s5`: `s1` is the look's) is a set register no earlier line names: each seat's pick waits there
//! while the next seat chooses, in its library (a search suspends the
//! routine, so it cannot sit inside the batch). The search is of the seat's
//! own library, so each card is put under its owner, the seat that found it.
//! Any other body keeps `players::line`'s loop.

use super::super::flow;
use super::super::library::look::{each_in, reveal_mask};
use super::super::{Compiled, Text, each_seat, line as effect, sacrifice};
use super::{bind, cond, gather, kept};
use crate::filter::Refusal;
use crate::walk;
use gx_ir::arith::Expr;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::filter::prop;

/// `PUT_ONTO_BATTLEFIELD`'s owner-control flag bit (`gx-core::exec::library::put_flag::OWNER`, CR 110.2a).
const PUT_OWNER: u8 = 32;

/// Where the body puts what each seat found.
#[derive(Clone, Copy)]
enum Into {
    Battlefield {
        tapped: bool,
    },
    Hand {
        revealed: bool,
    },
    /// On top of their owner's library, after the shuffle.
    Top,
    /// Nowhere: the act is a scry or surveil of this many cards.
    Look(i32),
    /// Nowhere: each step of the "may" is one round of those who said yes.
    Rounds,
}

/// What [`shape`] found: the search (or scry) and where its cards go; `may` when each
/// seat is asked first (CR 608.2d).
struct Found<'a> {
    search: &'a Effect,
    into: Into,
    may: bool,
    shuffles: bool,
    /// The seats that are asked, when not every looped one is.
    only: Option<&'a Cond>,
}

/// The body of `x` without what decides whether the seat acts: the test, when only some seats may
/// or must, and whether the seat is asked.
fn asked(x: &ForEach) -> (Option<&Cond>, bool, &[Effect]) {
    // "Each player who discarded a card this way may": the test of a seat, then its "may".
    let (only, steps) = match &x.body[..] {
        [
            Effect::If {
                cond,
                then,
                otherwise,
            },
        ] if otherwise.is_empty() => (Some(cond), &then[..]),
        body => (None, body),
    };
    match steps {
        [Effect::MayBy(who, steps)] if *who == PlayerRef::Bound(x.binding) => {
            (only, true, &steps[..])
        }
        body => (only, false, body),
    }
}

/// Whether the body of `x` is one search of the bound seat's own library, the
/// put of what it found onto the battlefield or into its hand (revealed first
/// or not), and any shuffles of that seat, with or without that seat's "may"
/// around them.
fn shape(x: &ForEach) -> Option<Found<'_>> {
    let me = PlayerRef::Bound(x.binding);
    let (only, may, body) = asked(x);
    if let Some(steps) = rounds(may, only.is_some(), body, me) {
        return Some(Found {
            search: &steps[0],
            into: Into::Rounds,
            may,
            shuffles: false,
            only,
        });
    }
    let [found @ Effect::Library(search), rest @ ..] = body else {
        return None;
    };
    if let (Library::Scry(who, Value::Fixed(n)) | Library::Surveil(who, Value::Fixed(n)), []) =
        (&**search, rest)
        && *who == me
    {
        return Some(Found {
            search: found,
            into: Into::Look(*n),
            may,
            shuffles: false,
            only,
        });
    }
    let revealed = matches!(rest.first(), Some(Effect::Library(l))
        if matches!(**l, Library::RevealFound(0)));
    let after = rest.get(usize::from(revealed)..)?;
    let shuffled = |e: &Effect| {
        matches!(e, Effect::Library(l)
            if matches!(&**l, Library::Shuffle(PlayerSet::One(p)) if *p == me))
    };
    let (put, rest) = match after {
        [first, Effect::Library(put)] if shuffled(first) && !revealed => (put, &after[..1]),
        [Effect::Library(put), rest @ ..] => (put, rest),
        _ => return None,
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
        Library::PutFoundOnTop(0) if shuffled(&after[0]) && one(search) => Into::Top,
        _ => return None,
    };
    (searched && rest.iter().all(shuffled)).then_some(Found {
        search: found,
        into,
        may,
        shuffles: !rest.is_empty(),
        only,
    })
}

/// The steps `body` when each is one round of the seats that act: nothing in them is asked. A lone
/// draw is `draws`'s, which asks every seat first too, but for one that `some` seats alone may do.
fn rounds(may: bool, some: bool, body: &[Effect], me: PlayerRef) -> Option<&[Effect]> {
    let theirs = matches!(body, [Effect::Draw(..)]) && !some;
    let takes = !theirs && !body.is_empty() && body.iter().all(|e| unasked(e, me));
    (takes && (may || discards(body, me))).then_some(body)
}

/// Whether `e` asks nothing of player `me`: a draw, the discard of their hand, tokens they create, or
/// one more in a count of the players. A draw is of a printed number of cards, or of the greatest
/// number among cards no discard or draw moves ([`stays`]). An amount that reads the discard would
/// count what all discarded: not taken here.
fn unasked(e: &Effect, me: PlayerRef) -> bool {
    match e {
        Effect::Draw(PlayerSet::One(p), Value::Fixed(_)) => *p == me,
        Effect::Draw(PlayerSet::One(p), Value::Expr(n)) => {
            *p == me && matches!(&**n, Expr::Most(_, z) if stays(z))
        }
        Effect::CreateTokens(x) => x.who == me,
        Effect::CreateTokenCopies(x) => x.who == me,
        Effect::BindValue(..) => true,
        e => gather::whole_hand(e, &PlayerSet::One(me)),
    }
}

/// Whether one of `steps` is the discard of the hand of `me`.
fn discards(steps: &[Effect], me: PlayerRef) -> bool {
    let hand = |e: &Effect| gather::whole_hand(e, &PlayerSet::One(me));
    steps.iter().any(hand)
}

/// Whether `z` holds objects of the battlefield and the command zone only.
fn stays(z: &ObjSet) -> bool {
    match z {
        ObjSet::Zone { zone, .. } => matches!(zone, Zone::Battlefield | Zone::Command),
        ObjSet::Union(arms) => arms.iter().all(stays),
        _ => false,
    }
}

/// Whether the search `s` finds one card at most, so no order is asked.
fn one(s: &Library) -> bool {
    matches!(s, Library::Search { max: 1, .. })
}

/// Refuses the loop `x` that [`line`] left when each player looks at their own library in it, or
/// answers and then discards their hand or pays, or chooses a permanent and puts counters on it: the plain loop would
/// let one act before the next
/// has chosen (CR 101.4, 608.2e, 701.22c).
pub(super) fn left(x: &ForEach) -> Result<(), Refusal> {
    // The wrong compiles of the choices are the plain loop's to write.
    if [
        "each-search-in-turn",
        "split-found-choice-skipped",
        "may-by-controller-decides",
    ]
    .iter()
    .any(|w| crate::toggle::on(w))
    {
        return Ok(());
    }
    let me = PlayerRef::Bound(x.binding);
    let looks = |e: &&Effect| {
        matches!(e, Effect::Library(l)
            if matches!(&**l, Library::Scry(p, _) | Library::Surveil(p, _) if *p == me))
    };
    if walk::all(&x.body).iter().any(looks) {
        return Err("engine:several players look at once".into());
    }
    let steps = walk::all(&x.body);
    if steps
        .iter()
        .any(|e| matches!(e, Effect::ChoosePermanent(..)))
        && steps.iter().any(|e| {
            matches!(
                e,
                Effect::AddCounters {
                    on: ObjSet::One(gx_ir::filter::ObjRef::Picked(_)),
                    ..
                }
            )
        })
    {
        return Err("engine:each player picks".into());
    }
    let (only, may, steps) = asked(x);
    if (may || only.is_some()) && discards(steps, me) {
        return Err("engine:several players discard their hands at once".into());
    }
    match &x.body[..] {
        [
            Effect::PayBy(p),
            Effect::If {
                cond: Cond::Not(k), ..
            },
        ] if p.payer == me && matches!(**k, Cond::Paid(_)) => {
            Err("engine:several players pay at once".into())
        }
        _ => Ok(()),
    }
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
    let code = super::super::seats::code(x.seats);
    let mark = t.next;
    // The seats that act, one bit for each.
    let yes = if found.may || found.only.is_some() {
        let mask = t.reg()?;
        t.lines.push(format!("SUB r{mask}, r{mask}, r{mask}"));
        Some(mask)
    } else {
        None
    };
    match (found.into, yes) {
        // Nobody is asked, and no seat is passed over.
        (Into::Rounds, None) => t.lines.push(format!("SET_OP s{picks}, s{picks}, #0")),
        _ => choose(x, &found, (code, picks), yes, c, t)?,
    }
    match found.into {
        Into::Look(n) => looks(x, &found, n, (code, picks), yes, c, t)?,
        Into::Rounds => {
            for step in asked(x).2 {
                round(step, x.binding, (code, picks), yes, c, t)?;
            }
        }
        Into::Top => {}
        Into::Battlefield { tapped } => put(tapped, picks, c, t)?,
        Into::Hand { revealed } => to_hand(revealed, picks, c, t)?,
    }
    match yes {
        _ if !found.shuffles => {}
        Some(_) => each_yes(code, yes, c, t, |s, _, t| {
            t.lines.push(format!("SHUFFLE r{s}"));
            Ok(())
        })?,
        None => {
            let who = if x.seats == Seats::All {
                PlayerSet::All
            } else {
                PlayerSet::Opponents(PlayerRef::You)
            };
            each_seat(&who, true, t, |p| format!("SHUFFLE {p}"))?;
        }
    }
    if matches!(found.into, Into::Top) {
        t.lines.push(format!("MOVE_SET s{picks}, #0, #0"));
        // Each one stays known to the player who found it, in their own library (CR 701.24a).
        if !crate::toggle::on("found-card-lost-in-shuffle") {
            let (o, seat) = (t.reg()?, t.reg()?);
            let see = format!("GET r{seat}, {{o}}, #5\nLOOK_AT {{o}}, r{seat}");
            super::super::library::look::each_in(picks, o, &see, t);
        }
        t.clear_found();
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
    let skip = match found.may {
        true => {
            let d = t.reg()?;
            t.lines.push(format!("CHOOSE_MAY r{d}, r{s}"));
            let at = t.pc();
            t.lines.push(String::new());
            t.release(body_mark, c);
            Some((at, d))
        }
        false => None,
    };
    if !matches!(found.into, Into::Look(_) | Into::Rounds) {
        seated(found.search, (x.binding, s), c, t)?;
        t.release(body_mark, c);
        t.lines.push(format!("SET_OP s{picks}, s0, #2"));
    }
    if let Some(mask) = yes {
        let bit = t.reg()?;
        t.lines.push(seat_bit(bit, s));
        t.lines.push(format!("ADD r{mask}, r{mask}, r{bit}"));
        t.release(body_mark, c);
    }
    if let Some((at, d)) = skip {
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
    t.clear_found();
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
    let cause = u16::from(revealed) * gx_prog::op::SHOWN_MOVE;
    t.lines.push(format!("MOVE_SET s{picks}, #1, #{cause}"));
    t.clear_found();
    t.release(mark, c);
    Ok(())
}

/// `GET` of the bit of the seat in `s` into `bit`.
pub(super) fn seat_bit(bit: u8, s: u8) -> String {
    format!("GET r{bit}, r{s}, #{}", prop::SEAT_BIT)
}

/// The scry or surveil of `n` cards by each seat of `yes` (all of them without one): every one
/// looks at the top of their library, then each in turn order decides (CR 701.22c, 101.4).
fn looks(
    x: &ForEach,
    found: &Found<'_>,
    n: i32,
    (code, top): (u16, u8),
    yes: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    each_yes(code, yes, c, t, |s, _, t| {
        let o = t.reg()?;
        t.lines.push(format!("TAKE_TOP s{top}, r{s}, #{n}"));
        each_in(top, o, &format!("LOOK_AT {{o}}, r{s}"), t);
        Ok(())
    })?;
    each_yes(code, yes, c, t, |s, c, t| {
        effect(&bind(found.search, x.binding, s), c, t)
    })
}

/// One `step` of a "may" by all the seats of `yes`: their hands are discarded as one batch (CR
/// 701.9a, 608.2e); of a draw, each performs all of theirs in turn order (CR 121.2c).
fn round(
    step: &Effect,
    me: u8,
    (code, set): (u16, u8),
    yes: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !matches!(step, Effect::Discard(_)) {
        // The tokens of all are created at once.
        let batch = super::makes_or_moves(step) || matches!(step, Effect::CreateTokenCopies(_));
        if batch {
            t.lines.push("BATCH_OPEN".into());
            t.after_batch.clear();
        }
        t.batched = batch;
        let done = each_yes(code, yes, c, t, |s, c, t| seated(step, (me, s), c, t));
        t.batched = false;
        done?;
        if batch {
            t.lines.push("BATCH_CLOSE".into());
            super::super::dest::flush_after_batch(t)?;
        }
        return Ok(());
    }
    each_yes(code, yes, c, t, |s, c, t| {
        gather::hold_hands(&PlayerSet::One(PlayerRef::Target(s)), set, c, t)
    })?;
    gather::discarded(set, t);
    Ok(())
}

/// Compiles `e` for the looped player `k`, who is in register `s`.
pub(super) fn seated(
    e: &Effect,
    (k, s): (u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    t.bound.push((k, s));
    let done = effect(&bind(e, k, s), c, t);
    t.bound.pop();
    done
}

/// What `act` writes for the seat in a register, for each seat whose bit of `mask` is set, or for
/// each seat of `code` when there is no mask.
pub(super) fn each_yes(
    code: u16,
    mask: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
    act: impl FnOnce(u8, &mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let s = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    let skip = match mask {
        Some(mask) => {
            let odd = kept::bit_of(mask, &format!("r{s}"), t)?;
            let at = t.pc();
            t.lines.push(String::new());
            Some((at, odd))
        }
        None => None,
    };
    act(s, c, t)?;
    if let Some((at, odd)) = skip {
        let next = t.pc();
        t.lines[at] = format!("JUMP_IF_NOT r{odd}, #{next}");
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    t.release(mark, c);
    Ok(())
}
