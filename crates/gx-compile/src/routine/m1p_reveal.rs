//! `gx-compile::routine::m1p_reveal`: the M1P-3 lane's compile path: reveal
//! until a card passes a filter, the found card cast free or put into a zone,
//! the revealed rest to the graveyard or the bottom (CR 701.20a, 701.57a,
//! 601.2, 118.9).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `RevealUntilRest { player, filter, to, rest, None, 0 }` | [`look::until`](super::super::library::look)'s loop over `TAKE_TOP s0, <player>, rI`, with `SET_OP s1, s1, #0` first; the found card leaves `s1` and goes to `to` (`MOVE r, #1, #0` hand, `#3` graveyard, `PUT_ONTO_BATTLEFIELD` for you); the rest: `MOVE_SET s1, #1024, #0` (bottom, random) or `MOVE_SET s1, #3, #0` (graveyard) | 701.20a, 401.4 |
//! | `RevealUntilRest { to: graveyard, rest: Graveyard, .. }` | the found card stays in `s1`: the whole set, found card included, goes in one `MOVE_SET s1, #3, #0` | 701.20a |
//! | `RevealUntilRest { to: hand, cast_free: Some(v), .. }` (discover) | the loop takes the top card each time, and each card goes to exile as it is taken: `TEST rT, #filter, r`; `MOVE r, #5, #0`; `SET_ADD s1, r, #0` (the move left the old object, CR 400.7: `r` follows it to the new one); the found card: `SET_ADD s1, r, #1`; `GET rT, r, #MANA_VALUE`; `SET_ADD s0, r, #0`; `CAST s0, #(CAST_FREE | CAST_MAY), #v` (its mana value at most `v`, asking only when a face is legally castable); `MOVE r, #1, #0` (not cast, `r` is still live in exile and goes to the hand; a cast one became a new object, CR 400.7); the rest from exile: `MOVE_SET s1, #1024, #0` | 701.57a, 118.9, 601.2, 608.2g, 401.4 |
//! | `RevealUntilRest { to: LibraryBottom, rest: Bottom, cast_free: Some(Expr), .. }` (cascade) | the discover loop, the cap computed into a register before it (`SUB d, rMV, #1`, `MAX d, d, #0` from `GET rMV, ctx.self, #MANA_VALUE`) and named by `CAST s0, #(CAST_FREE | CAST_MAY), r{cap}`; the found card stays in `s1`, so a card not cast goes to the bottom with the rest (a cast one has left every set) | 702.85a, 608.2g, 608.2h, 401.4 |
//! | `RevealUntilRest { to: hand, cast_free: Some(Expr), .. }` (discover of a computed number) | the number computed once before the loop: `ADD r, <number>, #0`, `MAX r, r, #0` (below 0 is 0, CR 107.1b); `CAST` and the filter's compare both name `r` (CR 608.2h) | 701.57a, 107.1b, 608.2h |
//! | `to: BattlefieldUnderOwner` | `PUT_ONTO_BATTLEFIELD r, <player>, #0`: the library's owner, who owns the card; `Battlefield` is you, whose library it is or not | 110.2a, 400.3 |
//! | `rest: BottomChosen` | no last `MOVE_SET`: [`order_rest`](super::look::order_rest)'s loop asks the library's owner for one card of `s1` at a time; `rT` keeps the found card's mana value | 401.4, 608.2h |
//! | `rest: Stay` | no last move: the rest are where they were, for a later shuffle | 701.20b, 701.24a |
//! | `rest: Exile`, no cast | the reveal loop, then `MOVE_SET s1, #5, #0` | 701.20a |
//! | `ExileUntil { player, stop, found, rest }` | each top card to exile as it is taken, until the filter passes or the running total of mana values is reached; the found card and the others in a set register each, for `Moved(id)` | 406.1, 608.2c |
//! | `ObjSet::Found(0)` as a mana value (`Sum` or `Most`) | `rT`, the test's register: `LOAD rT, #0` at the head (a failed test leaves 0), the `GET` when found | 608.2h, 701.57a |
//!
//! The graveyard loop takes one card at a time at depth `rI` (`TAKE_TOP`'s
//! one-card flag), so `s0` holds only the card being tested: once it passes,
//! `s0` is the found card. The exile loop keeps `rI` at the top: each card has
//! left the library before the next is taken. A move takes the moved object
//! out of every set (CR 400.7), so the found card's new object is added to
//! `s0` for `CAST` with `CAST_FREE | CAST_MAY`. `CAST` skips a card over the
//! cap, with no spell, or with no legally castable face without posing a choice
//! (CR 601.2c, 608.2g); a card not cast stays live in exile as `r`'s object and
//! `MOVE r, #1, #0` puts it into the hand (discover, CR 701.57a) or `s1` puts
//! it on the bottom with the rest (cascade, CR 702.85a).
//!
//! The player is `You` (`ctx.controller`) or a seat register (a for-each
//! player's bound seat): that seat's library is revealed from, and its
//! graveyard takes the cards (each goes to its owner's). That player casts
//! the found card and is asked. Refusals: `into` other than 0
//! (`engine:reveal until into`), `rest` top (`engine:reveal until rest top`),
//! a cast limit that is neither a constant of 0 to 65535 nor a computed
//! number (`engine:reveal until cast limit`), a cast with `to` other than the
//! hand or the bottom, or the bottom with a `rest` that is not there
//! (`engine:reveal until cast destination`), a cast or an open batch with a chosen
//! order (`engine:reveal until rest chosen`), and `look::guard`'s (a mana ability, a second library
//! set); a found-card read with no discover before it (`compile:found card
//! without discover`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::library::look::{ONE_ROOT, guard, random_bottom, reveal_mask};
use super::super::operand::filter_ref_regs_with;
use super::super::results::{self, Place};
use super::super::{Compiled, Text, amount, player, sacrifice};
use crate::effects::{CAST_BY, CAST_FREE, CAST_MAY};
use crate::filter::Refusal;
use gx_ir::effect::Destination;
use gx_ir::filter::PlayerRef;
use gx_ir::library::{Dest, ExileStop, Library, Rest};
use gx_ir::value::Value;
use gx_prog::enter::acts;
use gx_prog::filter::prop;

/// `MOVE`'s and `MOVE_SET`'s zone operand: the hand.
const HAND: u16 = 1;
/// The graveyard.
const GRAVEYARD: u16 = 3;
/// Exile.
const EXILE: u16 = 5;
/// The `Text::bound_values` id a discover keeps its found card's mana value
/// under (`ObjSet::Found(0)`); no `Effect::BindValue` numbers this high.
pub(crate) const FOUND: u8 = 0xFF;

/// The op that puts the found card `{o}` where `to` says, for the library of `seat`; empty for one that goes with the rest.
fn put_line(to: &Dest, seat: &str) -> Result<String, Refusal> {
    Ok(match to {
        // CR 400.3, 110.2a: the revealed card is owned by the player whose library it is in.
        Dest::BattlefieldUnderOwner => format!("PUT_ONTO_BATTLEFIELD {{o}}, {seat}, #0"),
        Dest::Battlefield => "PUT_ONTO_BATTLEFIELD {o}, ctx.controller, #0".to_owned(),
        Dest::Zone(Destination::Hand) => {
            format!("MOVE {{o}}, #{HAND}, #{}", gx_prog::op::SHOWN_MOVE)
        }
        Dest::Zone(Destination::Graveyard) => format!("MOVE {{o}}, #{GRAVEYARD}, #0"),
        // A cascade's card not cast goes with the rest.
        Dest::Zone(Destination::LibraryBottom) => String::new(),
        Dest::BattlefieldTurned(_) | Dest::BattlefieldAttacking | Dest::Zone(_) => {
            return Err("engine:put zone".into());
        }
    })
}

/// Compiles a `Library::RevealUntilRest` (CR 701.20a, 701.57a).
pub(crate) fn until_rest(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::RevealUntilRest {
        player: who,
        filter,
        to,
        rest,
        cast_free,
        into,
    } = x
    else {
        return Err("compile:reveal until rest".into());
    };
    if *into != 0 {
        return Err("engine:reveal until into".into());
    }
    if *rest == Rest::Top {
        return Err("engine:reveal until rest top".into());
    }
    // CR 401.4: a chosen order is asked for after the last move, so no card may
    // be on its way out of exile, and no batch may be open.
    let chosen = *rest == Rest::BottomChosen;
    if chosen && (cast_free.is_some() || t.batched) {
        return Err("engine:reveal until rest chosen".into());
    }
    // CR 702.85a: a cascade's found card not cast goes to the bottom with
    // the rest, so both go there in one order.
    let bottom = *to == Dest::Zone(Destination::LibraryBottom);
    if cast_free.is_some() && !bottom && *to != Dest::Zone(Destination::Hand) {
        return Err("engine:reveal until cast destination".into());
    }
    if bottom && !matches!(rest, Rest::Bottom | Rest::BottomChosen) {
        return Err("engine:reveal until cast destination".into());
    }
    let seat = player(who, t)?;
    let put = put_line(to, &seat)?;
    // The checks every look makes; the library's owner is read below.
    guard(&PlayerRef::You, c, t)?;
    let (cap, shared) = cast_cap(cast_free.as_ref(), c, t)?;
    // CR 401.4: the random bottom leaves `s1`'s bits as they were, so a second
    // run of this routine in the same frame starts from an empty set here.
    t.lines.push("SET_OP s1, s1, #0".into());
    let f = filter_ref_regs_with(c, filter, t, shared.as_ref().map(|(v, r)| (*v, *r)))?;
    c.library = true;
    // CR 701.57a: a discover (a cast leg) exiles every card as it goes: the
    // top card is then always the next.
    let exile = cap.is_some();
    let keeps = cap.is_some() || chosen;
    let (i, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
    // CR 608.2h: a discover keeps its found card's mana value (0 for none)
    // for a later "the discovered card" read (`ObjSet::Found`), in the test's
    // register: a failed test leaves 0 there, and the found card's `GET`
    // replaces its 1. The register budget is eight.
    if keeps {
        t.lines.push(format!("LOAD r{yes}, #0"));
        t.bound_values.push((FOUND, yes));
    }
    t.lines.push(format!("LOAD r{i}, #{ONE_ROOT}"));
    t.lines.push(format!("MUL r{i}, r{i}, #{ONE_ROOT}"));
    if exile {
        t.lines.push(format!("ADD r{i}, r{i}, #1"));
    }
    let again = t.pc();
    if !exile {
        t.lines.push(format!("ADD r{i}, r{i}, #1"));
    }
    t.lines.push(format!("TAKE_TOP s0, {seat}, r{i}"));
    let head = t.pc();
    t.lines.push(String::new());
    if exile {
        // The move leaves the old object (CR 400.7): `r` follows it, and the
        // new one is kept in `s1`.
        t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
        t.lines.push(format!("MOVE r{o}, #{EXILE}, #0"));
        t.lines.push(format!("SET_ADD s1, r{o}, #0"));
    } else {
        t.lines.push(format!("REVEAL r{o}, #{}", reveal_mask()));
        t.lines.push(format!("SET_ADD s1, r{o}, #0"));
        t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
    }
    t.lines.push(format!("JUMP_IF_NOT r{yes}, #{again}"));
    // The found card goes with the rest when both go to the graveyard.
    let whole = *to == Dest::Zone(Destination::Graveyard) && *rest == Rest::Graveyard;
    if !whole && !bottom {
        t.lines.push(format!("SET_ADD s1, r{o}, #1"));
    }
    if keeps {
        t.lines
            .push(format!("GET r{yes}, r{o}, #{}", prop::MANA_VALUE));
    }
    match &cap {
        None if whole || bottom => {}
        None => t.lines.push(put.replace("{o}", &format!("r{o}"))),
        // The loop's counter is spent; only the wrong-compile branch reuses it.
        Some(v) => {
            // CR 701.57a: whoever discovers casts it; a cascade is always its controller's.
            let by = (*who != PlayerRef::You).then_some(&*seat);
            cast_leg(o, i, (v, by), *to == Dest::Zone(Destination::Hand), t)
        }
    }
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    // CR 701.57a: to the hand, and the rest on the bottom at random; any other such loop is no discover.
    let number = cap.filter(|_| !bottom && *rest == Rest::Bottom);
    move_rest(*rest, exile, &seat, c, t)?;
    match number {
        // CR 701.57b: they have discovered once all of it is done.
        Some(n) => crate::routine::acts::did_with(&seat, acts::DISCOVERED, &n, t),
        None => Ok(()),
    }
}

/// Writes whether the card in register `o` ends the loop into `yes`: it passes the filter, or the
/// running total of mana values has reached the number (CR 202.3).
pub(in crate::routine) fn stops(
    f: Option<&str>,
    sum: Option<(u8, u16)>,
    (yes, o): (u8, u8),
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match (f, sum) {
        (Some(f), _) => t.lines.push(format!("TEST r{yes}, {f}, r{o}")),
        (None, Some((r, n))) => {
            t.lines
                .push(format!("GET r{yes}, r{o}, #{}", prop::MANA_VALUE));
            t.lines.push(format!("ADD r{r}, r{r}, r{yes}"));
            t.lines.push(format!("LOAD r{yes}, #{n}"));
            t.lines.push(format!("LE r{yes}, r{yes}, r{r}"));
        }
        (None, None) => return Err("compile:exile until".into()),
    }
    Ok(())
}

/// The count of an exile that goes on until a number of cards is found ([`ExileStop::FoundMany`]).
struct Many {
    /// How many cards are still to be found, and the line that leaves before the first card for none.
    left: u8,
    none: usize,
}

impl Many {
    /// Reads `n` once, as the exile begins (CR 608.2h).
    fn begin(n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<Self, Refusal> {
        let n = amount(n, c, t)?;
        let (left, some) = (t.reg()?, t.reg()?);
        t.lines.push(format!("LOAD r{left}, #0"));
        t.lines.push(format!("ADD r{left}, r{left}, {n}"));
        t.lines.push(format!("LOAD r{some}, #1"));
        t.lines.push(format!("LE r{some}, r{some}, r{left}"));
        let none = t.pc();
        t.lines.push(format!("JUMP_IF_NOT r{some}, #0"));
        Ok(Self { left, none })
    }

    /// One more is found: the exile goes on at `again` unless it was the last. `yes` is free to write.
    fn next(it: Option<&Self>, yes: u8, again: impl core::fmt::Display, t: &mut Text<'_>) {
        // Wrong compile (scenario mutant, CR 107.3c): the first card found ends it.
        let Some(&Self { left, .. }) =
            it.filter(|_| !crate::toggle::on("exile-until-many-finds-one"))
        else {
            return;
        };
        t.lines.push(format!("SUB r{left}, r{left}, #1"));
        t.lines.push(format!("LE r{yes}, r{left}, #0"));
        t.lines.push(format!("JUMP_IF_NOT r{yes}, #{again}"));
    }

    /// The instruction after the exile is at `end`.
    fn end(it: Option<&Self>, end: impl core::fmt::Display, t: &mut Text<'_>) {
        if let Some(l) = it.and_then(|m| t.lines.get_mut(m.none)) {
            *l = l.replace("#0", &format!("#{end}"));
        }
    }
}

/// The mana value so far with the number to reach, and the cards still to be found ([`counts`]).
type Counts = (Option<(u8, u16)>, Option<Many>);

/// What an exile until `stop` counts besides the cards that pass a filter: the register of the mana value so far with
/// the number to reach, or the cards still to be found.
fn counts(stop: &ExileStop, c: &mut Compiled, t: &mut Text<'_>) -> Result<Counts, Refusal> {
    Ok(match stop {
        ExileStop::Found(_) | ExileStop::Asked => (None, None),
        ExileStop::FoundMany(_, n) => (None, Some(Many::begin(n, c, t)?)),
        ExileStop::ManaValue(n) => {
            let r = t.reg()?;
            t.lines.push(format!("LOAD r{r}, #0"));
            (Some((r, *n)), None)
        }
    })
}

/// Asks `seat` whether the card taken is exiled, while there is one and before anyone sees it (CR 608.2d),
/// and clears `yes` so that the next is asked about too. The line returned, blank so far, leaves the loop.
fn asks(yes: u8, seat: impl core::fmt::Display, t: &mut Text<'_>) -> usize {
    // Wrong compile (scenario mutant, CR 608.2d): nobody is asked, and the exile goes on.
    let ask = if crate::toggle::on("exile-while-you-may-unasked") {
        format!("LOAD r{yes}, #1")
    } else {
        format!("CHOOSE_MAY r{yes}, {seat}")
    };
    t.lines.push(ask);
    let stay = t.pc();
    t.lines.push(String::new());
    // Wrong compile (scenario mutant, CR 608.2c): one card, and no question after it.
    let last = u8::from(crate::toggle::on("exile-while-you-may-once"));
    t.lines.push(format!("LOAD r{yes}, #{last}"));
    stay
}

/// Compiles a `Library::ExileUntil` (CR 406.1, 608.2c): the top card of the library is taken,
/// tested and exiled until `stop` holds; what was exiled is left in set registers for the
/// instructions after it (`results`), as a pick leaves its picks.
pub(crate) fn exile_until(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::ExileUntil {
        player: who,
        stop,
        found,
        rest,
    } = x
    else {
        return Err("compile:exile until".into());
    };
    if c.in_mana_ability() {
        return Err("engine:look in a mana ability".into());
    }
    // CR 101.4: the body of a loop over players would read one player's cards before the next
    // player has exiled any.
    if t.batched || (!t.bound.is_empty() && (found.is_some() || rest.is_some())) {
        return Err("engine:exile until for each player".into());
    }
    let seat = player(who, t)?;
    c.library = true;
    let mark = t.next;
    let set = |t: &mut Text<'_>| -> Result<u8, Refusal> {
        let s = sacrifice::free_set(t, "exile until")?;
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        Ok(s)
    };
    let top = set(t)?;
    let hit = found.map(|id| set(t).map(|s| (id, s))).transpose()?;
    let others = rest
        .map(|(id, all)| set(t).map(|s| (id, s, all)))
        .transpose()?;
    let f = match stop {
        ExileStop::Found(f) | ExileStop::FoundMany(f, _) => {
            Some(filter_ref_regs_with(c, f, t, None)?)
        }
        ExileStop::ManaValue(_) | ExileStop::Asked => None,
    };
    let (i, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
    // `TAKE_TOP`'s one-card flag: each card has left the library before the next is taken.
    t.lines.push(format!("LOAD r{i}, #{ONE_ROOT}"));
    t.lines.push(format!("MUL r{i}, r{i}, #{ONE_ROOT}"));
    t.lines.push(format!("ADD r{i}, r{i}, #1"));
    let (sum, many) = counts(stop, c, t)?;
    let again = t.pc();
    t.lines.push(format!("TAKE_TOP s{top}, {seat}, r{i}"));
    let head = t.pc();
    t.lines.push(String::new());
    // The card is tested as it leaves the library; the move leaves the old object (CR 400.7)
    // and `o` follows it to the new one.
    let stay = if *stop == ExileStop::Asked {
        Some(asks(yes, seat, t))
    } else {
        stops(f.as_deref(), sum, (yes, o), t)?;
        None
    };
    t.lines.push(format!("MOVE r{o}, #{EXILE}, #0"));
    super::super::linked::one(o, t);
    if let Some((_, s, _)) = others {
        t.lines.push(format!("SET_ADD s{s}, r{o}, #0"));
    }
    t.lines.push(format!("JUMP_IF_NOT r{yes}, #{again}"));
    if let Some((_, s, false)) = others {
        t.lines.push(format!("SET_ADD s{s}, r{o}, #1"));
    }
    if let Some((_, s)) = hit {
        t.lines.push(format!("SET_ADD s{s}, r{o}, #0"));
    }
    Many::next(many.as_ref(), yes, again, t);
    let end = t.pc();
    Many::end(many.as_ref(), end, t);
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{top}, #{end}");
    }
    if let Some(l) = stay.and_then(|at| t.lines.get_mut(at)) {
        *l = format!("JUMP_IF_NOT r{yes}, #{end}");
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let others = others.map(|(id, s, _)| (id, s));
    for (id, s) in hit.into_iter().chain(others) {
        keep(id, s, t)?;
    }
    Ok(())
}

/// Leaves set register `s` to the instructions after it as the kept set `id`.
fn keep(id: u8, s: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    if results::has_set(usize::from(id), t) {
        return Err("engine:exile until in two branches".into());
    }
    results::capture_at(usize::from(id), s, true, t)?;
    results::leave(t, usize::from(id), Place::Set(s));
    Ok(())
}

/// Moves the revealed rest (`s1`) to its destination after the found card is placed.
fn move_rest(
    rest: Rest,
    exile: bool,
    seat: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match rest {
        // CR 701.57a: the rest go from exile to the bottom.
        Rest::Bottom => random_bottom(true, t),
        Rest::Graveyard => t.lines.push(format!("MOVE_SET s1, #{GRAVEYARD}, #0")),
        // CR 701.20a: revealed, then exiled, once the found card is put.
        Rest::Exile if !exile => {
            t.lines.push(format!("MOVE_SET s1, #{EXILE}, #0"));
            crate::routine::linked::moved(1, EXILE, t)?;
        }
        // CR 401.4: the player whose library it is orders them.
        Rest::BottomChosen => {
            super::look::order_rest(super::look::LIBRARY_BOTTOM, seat, true, c, t)?
        }
        // No lowering of a reveal-until makes a rest to hand.
        Rest::Hand => return Err("compile:reveal rest hand".into()),
        // Nor one of a rest its player may leave where it is.
        Rest::MayGraveyard | Rest::MayBottom | Rest::BottomThenExile => {
            return Err("compile:reveal rest may".into());
        }
        // CR 701.20a: the rest stay where they are (on top, or in exile).
        Rest::Top | Rest::Exile | Rest::Stay => {}
    }
    Ok(())
}

/// The cast cap's operand, and the register holding a computed number with its
/// value, for the filter to share.
pub(in crate::routine) type Cap<'a> = (Option<String>, Option<(&'a Value, u8)>);

/// The cast leg's mana value cap operand: a constant of 0 to 65535, or a
/// number computed once before the loop (CR 702.85a: one less than the
/// spell's own mana value, CR 608.2h). A computed number is copied into its
/// own register and clamped at 0 (CR 107.1b: a creature's toughness below 0
/// is 0, else no card passes and the library is exiled); the register is also
/// returned with the value, for the search's filter to name (CR 608.2h: one
/// number, read once).
pub(in crate::routine) fn cast_cap<'a>(
    v: Option<&'a Value>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Cap<'a>, Refusal> {
    match v {
        None => Ok((None, None)),
        Some(Value::Fixed(v)) if (0..=0xffff).contains(v) => Ok((Some(format!("#{v}")), None)),
        // A cascade's `Sub` is clamped by its own ops (CR 107.1b).
        Some(v @ Value::Expr(e)) if matches!(**e, gx_ir::arith::Expr::Sub(..)) => {
            amount(v, c, t).map(|a| (Some(a), None))
        }
        Some(v @ Value::Expr(_)) => {
            let a = amount(v, c, t)?;
            let r = t.reg()?;
            // Wrong compile (scenario mutant `DiscoverReadsTheNumberAsItTriggers`):
            // the number is the stale one it had as the ability triggered.
            let a = if crate::toggle::on("discover-reads-the-number-as-it-triggers") {
                "#1".to_owned()
            } else {
                a
            };
            t.lines.push(format!("ADD r{r}, {a}, #0"));
            // Wrong compile (`DiscoverNegativeTakesTheLibrary`): no clamp.
            if !crate::toggle::on("discover-negative-takes-the-library") {
                t.lines.push(format!("MAX r{r}, r{r}, #0"));
            }
            Ok((Some(format!("r{r}")), Some((v, r))))
        }
        Some(_) => Err("engine:reveal until cast limit".into()),
    }
}

/// CR 701.57a, 702.85a, 608.2g, 601.2c: the found card `r{o}`, in exile, cast
/// free when its mana value is at most `v` and its controller chooses to
/// (`CAST_FREE | CAST_MAY`, which skips the yes/no prompt when no face is
/// legally castable); not cast, `r{o}` stays live in exile (CR 400.7) and goes
/// to the hand (`hand`, discover) or stays in `s1` for the bottom (cascade). A
/// seat `by` other than the controller casts it ([`CAST_BY`]): the cap rides above
/// the seat in the scratch register `d` (`gx_core::exec::cast_flag::BY`).
fn cast_leg(o: u8, d: u8, (v, by): (&str, Option<&str>), hand: bool, t: &mut Text<'_>) {
    t.lines.push(format!("SET_ADD s0, r{o}, #0"));
    // Wrong compile (`CascadeCastChooseMay`, `cr_compile_kw2b`): asks
    // `CHOOSE_MAY` unconditionally before `CAST` instead of gating on
    // `CAST_MAY`, posing a dead-end choice when no face is legally castable.
    if crate::toggle::on("cascade-cast-choose-may") {
        t.lines.push(format!("CHOOSE_MAY r{d}, ctx.controller"));
        let skip = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("CAST s0, #{CAST_FREE}, {v}"));
        let after = t.pc();
        if let Some(l) = t.lines.get_mut(skip) {
            *l = format!("JUMP_IF_NOT r{d}, #{after}");
        }
        if hand {
            t.lines.push(format!("MOVE_SET s0, #{HAND}, #0"));
        }
        return;
    }
    // Wrong compile (scenario mutant, CR 701.57a): the ability's controller casts what another player discovered.
    let by = by.filter(|_| !crate::toggle::on("discover-cast-by-the-controller"));
    let (flags, v) = match by {
        None => (CAST_FREE | CAST_MAY, v.to_owned()),
        Some(seat) => {
            t.lines.push(format!("ADD r{d}, {v}, #1"));
            // Wrong compile (scenario mutant, CR 701.57a): a half of any mana value may be cast.
            let high = if crate::toggle::on("discover-by-another-has-no-cap") {
                0
            } else {
                256
            };
            t.lines.push(format!("MUL r{d}, r{d}, #{high}"));
            t.lines.push(format!("ADD r{d}, r{d}, {seat}"));
            (CAST_FREE | CAST_MAY | CAST_BY, format!("r{d}"))
        }
    };
    t.lines.push(format!("CAST s0, #{flags}, {v}"));
    if hand {
        t.lines.push(format!("MOVE r{o}, #{HAND}, #0"));
    }
}

/// The register a discover earlier in the routine keeps its found card's mana
/// value in (CR 701.57a, 608.2h): `ObjSet::Found(0)` read as a mana value.
pub(crate) fn found(t: &Text<'_>) -> Result<String, Refusal> {
    match t.bound_values.iter().rev().find(|b| b.0 == FOUND) {
        Some(&(_, r)) => Ok(format!("r{r}")),
        None => Err("compile:found card without discover".into()),
    }
}
