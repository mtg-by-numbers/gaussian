//! `gx-compile::routine::m1p_look`: looking at the top of a library and
//! arranging it (CR 701.20a, 701.20e, 401.4, 701.23a), as routine ops over
//! the look's helpers (`routine::library::look`).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `LookArrange { n, pick, take, reveal, to, tapped, rest }` | `TAKE_TOP s1, ctx.controller, #n \| ctx.x`; a `LOOK_AT` of each, one batch; `LOAD rK, #k \| 0x8000` (`k` the up-to count, 255 for any number); `SEARCH rK, #pick, ctx.controller` (the look's choice among `s1`, into `s0`); `SET_OP s1, s0, #3`; a `REVEAL` of each pick, one batch, when `reveal`; the picks to `to`; then the rest | 701.20e, 701.20a, 400.6 |
//! | `RevealArrange { player, .. }` | the same, from `player`'s library (`TAKE_TOP s1, <player>, ..`), with a `REVEAL rK, #255` of every card taken from the top in place of the `LOOK_AT` (no second reveal of the picks); `player` chooses and the picks enter under their control | 701.20a, 110.2a |
//! | `LookOther { library, .. }` | the look with `TAKE_TOP s1, <library>, ..`: `ctx.controller` still looks, chooses and orders | 701.20e, 608.2d, 401.4 |
//! | `to` or rest a graveyard, exile, the top, a hand | `MOVE_SET` of the set to zone 3, 5, 0 or 1, each card to its owner's | 400.3 |
//! | `n` a number the game gives (a mana value, a power) | `TAKE_TOP s1, ctx.controller, rN`, `rN` computed once before it (CR 608.2h); a pick that compares against X in a triggered ability's body reads `ADD rM, ctx.x, #0` (CR 107.3m) | 107.1b, 701.20a |
//! | take `Exactly(k)` | `LOAD rK, #k \| k << 8 \| 0x8000`: the choice's minimum is `k`, cut to the cards that pass | 701.20a |
//! | take `Exactly(255)`, more than a look holds: every card that passes | `SET_OP s0, s0, #0`, then over `s1`: `TEST rY, #pick, rO`, `JUMP_IF_NOT rY` past `SET_ADD s0, rO, #0`, `NEXT`; no choice is asked | 608.2d, 701.20a |
//! | `to` the battlefield, and a rest that moves | after the put, over the picks: `TEST rY, #library, rO`; `JUMP_IF_NOT rY` past `SET_ADD s1, rO, #0`; `NEXT`: a card that could not enter goes with the rest | 303.4g, 608.2c |
//! | rest `Bottom` | `MOVE_SET s1, #1024, #0` (the library at position 4, random) | 401.4 |
//! | rest `Graveyard` | `MOVE_SET s1, #3, #0`, its set kept for a later `Count(Moved(k))` of the look (the rest, never the cards taken) | 701.20a, 608.2c, 614.6 |
//! | rest `BottomThenExile` | `SEARCH` with the look-choice bit (exactly one), `SET_OP s1, s0, #3`, `MOVE_SET s0` to the bottom, `MOVE_SET s1` to exile, its set kept for a later permission | 608.2c, 608.2d |
//! | rest `Top`, `n` is 1 | none: the one card not taken is still on top | 401.4 |
//! | rest `Top` of more cards, or `BottomChosen` | the order loop over `s1`: `COUNT_SET`, `SEARCH` with the look-choice bit (one card, unseen by the others), `SET_OP s1, s0, #3`, `MOVE_SET s0` to the top or bottom, until one is left, then `MOVE_SET s1` | 401.4 |
//! | `PutFoundOnTop(0)` after a search of one card | `MOVE_SET s0, #0, #0` (the library, position 0: top) | 701.23a, 401.4 |
//! | `PutFoundOnTop(0)` after a search of several cards | `SET_OP s1, s0, #1`, then the order loop over `s1` asked of the searcher (`Text::last_search`) | 701.23a, 401.4 |
//! | `Effect::LookAtTop { whose, n }` / `Effect::LookAtHand(whose)` | `TAKE_TOP` + `LOOK_AT` / hand `LOOK_AT`, capturing and recording the set via `drawn_lines::hand_this_way` when a later effect reads it | 701.20e, 608.2c |
//!
//! Refused by name: a look at another library or not by you, a mana ability, a second
//! library set in the body (`guard`, as a look-take); a count that is not a
//! constant or X (`engine:look amount`), a constant past `TAKE_MAX` the same;
//! a constant of none or fewer looks at nothing (no ops); a `PutFoundOnTop` with
//! no search before it (`compile:put found without search`), or after a search
//! of several cards while batched or while `s1` is already named
//! (`engine:look arrange top order`).

use super::super::{Compiled, Text, filter_ref, player};
use crate::filter::Refusal;
use crate::routine::library::look::{
    LOOK, TAKE_MAX, each_in, guard, random_bottom, reveal_mask, taken_openly,
};
use crate::routine::library::{put_found, searched};
use crate::routine::{flow, put_from_hand};
use gx_ir::effect::Destination;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Zone};
use gx_ir::library::{Dest, Library, Rest, Take};
use gx_ir::value::Value;

/// `MOVE_SET`'s zone operand: the owner's graveyard.
const GRAVEYARD: u16 = 3;
/// `MOVE_SET`'s zone operand: the owner's hand.
const HAND: u16 = 1;
/// `MOVE_SET`'s zone operand: exile, face up.
const EXILE: u16 = 5;
/// `MOVE_SET`'s zone operand: exile, face down and known to no player until one looks (CR 406.3).
const EXILE_FACE_DOWN: u16 = EXILE | crate::routine::library::EXILE_FACE_DOWN;
/// `MOVE_SET`'s zone operand: the owner's library, position 0 (top).
pub(in crate::routine) const LIBRARY_TOP: u16 = 0;
/// `MOVE_SET`'s zone operand: the owner's library, position 1 (bottom).
pub(in crate::routine) const LIBRARY_BOTTOM: u16 = 256;
/// `SEARCH`'s count for any number of cards.
const ANY: u16 = 255;
/// The largest minimum `SEARCH`'s counts word holds under the look bit.
const LEAST_MAX: u16 = 0x7f;

/// A variant's player, count, pick, take, whether a taken card is revealed,
/// destination, tapped flag, rest and whether it is a reveal of every card.
type Parts<'a> = (
    &'a PlayerRef,
    &'a Value,
    &'a Filter,
    &'a Take,
    bool,
    Dest,
    bool,
    &'a Rest,
    bool,
);

fn parts(x: &Library) -> Result<Parts<'_>, Refusal> {
    Ok(match x {
        Library::RevealArrangeCounters {
            player,
            n,
            pick,
            take,
            tapped,
            rest,
            ..
        } => (
            player,
            n,
            pick,
            take,
            false,
            Dest::Battlefield,
            *tapped,
            rest,
            true,
        ),
        Library::LookArrange {
            player,
            n,
            pick,
            take,
            reveal,
            to,
            tapped,
            rest,
        } => (player, n, pick, take, *reveal, *to, *tapped, rest, false),
        Library::RevealArrange {
            player,
            n,
            pick,
            take,
            to,
            tapped,
            rest,
        } => (player, n, pick, take, false, *to, *tapped, rest, true),
        Library::LookOther {
            library,
            n,
            pick,
            take,
            to,
            rest,
        } => (
            library,
            n,
            pick,
            take,
            false,
            Dest::Zone(*to),
            false,
            rest,
            false,
        ),
        _ => return Err("compile:look arrange".into()),
    })
}

/// Compiles a `Library::LookArrange` or `Library::RevealArrange` (CR 701.20,
/// 401.4).
pub(crate) fn arrange(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (who, n, pick, take, reveal, to, tapped, rest, all) = parts(x)?;
    // A reveal is from any seat's library, a look from yours (`guard`); the
    // other checks are the same.
    let other = matches!(x, Library::LookOther { .. });
    guard(if all || other { &PlayerRef::You } else { who }, c, t)?;
    let count = match n {
        Value::Fixed(k) if *k > TAKE_MAX => return Err("engine:look amount".into()),
        // CR 107.1b: no cards, or a negative number of them, is nothing to look at.
        Value::Fixed(k) if *k <= 0 => return Ok(()),
        Value::Fixed(k) => format!("#{k}"),
        Value::X => {
            c.x = true;
            "ctx.x".into()
        }
        // CR 107.1b: a number the game gives (a mana value, a power); `TAKE_TOP`
        // takes what is there up to it, and none for a number below one.
        _ if crate::toggle::on("look-count-is-one") => "#1".into(),
        v => crate::routine::value::amount(v, c, t)?,
    };
    let (whose, seat) = seats(who, other, t)?;
    c.library = true;
    let r = t.reg()?;
    t.lines.push(format!("TAKE_TOP s1, {whose}, {count}"));
    // CR 701.20a: a reveal shows every card to every player; a look shows
    // them to the looker.
    if all {
        each_in(1, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    } else {
        let sees = viewer(who, &whose);
        each_in(1, r, &format!("LOOK_AT {{o}}, {sees}"), t);
    }
    let (most, least) = match take {
        Take::UpTo(k) => (u16::from(*k), 0),
        Take::Any => (ANY, 0),
        // CR 701.20a: a mandatory take of every card that passes, up to `k`
        // (the choice's minimum is cut to the cards it offers).
        Take::Exactly(k) => (u16::from(*k), u16::from(*k).min(LEAST_MAX)),
    };
    if most > 0 {
        let f = filter_ref(c, pick, t)?;
        if every(take) {
            take_every(&f, r, t)?;
        } else {
            let k = t.reg()?;
            let enter = crate::routine::library::look_enter(to);
            crate::routine::operand::emit_search_look_counts(
                k,
                u32::from(most) | u32::from(least) << 8 | u32::from(LOOK) | enter,
                c,
                t,
            );
            t.lines.push(format!("SEARCH r{k}, {f}, {seat}"));
        }
        t.lines.push("SET_OP s1, s0, #3".into());
        if reveal {
            each_in(0, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
        }
        if matches!(to, Dest::Zone(Destination::Hand)) {
            crate::routine::results::capture(0, true, t)?;
        }
        put_picks(x, (to, tapped, &seat, r), c, t)?;
        kept_take(to, rest, t)?;
    }
    let open = all || most == 0 || taken_openly(reveal, to);
    leave_rest(rest, (*n == Value::Fixed(1), all, open), &seat, c, t)
}

/// Leaves the cards taken, in `s0`, for a later instruction that reads them (CR 608.2c). What a
/// look hid is all a later instruction reads of it: the front end refuses a read of the cards not
/// taken.
fn kept_take(to: Dest, rest: &Rest, t: &mut Text<'_>) -> Result<(), Refusal> {
    use crate::routine::results::{Place, TAKEN, leave};
    match to {
        Dest::Zone(Destination::Hand) => leave(t, t.this_way.at + TAKEN, Place::Set(0)),
        Dest::Zone(Destination::ExileFaceDown) => {
            // The order of the cards not taken is picked in `s0` (CR 401.4).
            let asked = matches!(rest, Rest::Top | Rest::BottomChosen);
            let mut kept = 0;
            if asked && t.this_way.read() {
                kept = crate::routine::sacrifice::free_set(t, "look")?;
                t.lines.push(format!("SET_OP s{kept}, s0, #1"));
            }
            leave(t, t.this_way.at, Place::Set(kept));
        }
        // What was put onto the battlefield is recorded as it arrives there ([`put_picks`]).
        _ => {}
    }
    Ok(())
}

/// The picks in `s0` to `to`; a card that could not enter the battlefield joins the cards not
/// taken when these go somewhere ([`not_entered`]).
fn put_picks(
    x: &Library,
    (to, tapped, seat, r): (Dest, bool, &str, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (_, n, _, take, reveal, _, _, rest, all) = parts(x)?;
    let shown = reveal || all;
    let from = if let Library::RevealArrangeCounters { counter, count, .. } = x {
        put_with_counters(tapped, (*counter, count), seat, r, c, t)?
    } else if let Some(zone) = zone_of(to) {
        // A card every player saw is known where it goes (CR 400.2, 701.20a).
        // Of several on top of a library only who puts them there knows which lies where (401.4).
        let alone = zone == LIBRARY_TOP && matches!(take, Take::UpTo(1) | Take::Exactly(1));
        let cause = u16::from(shown && (zone == HAND || alone)) * gx_prog::op::SHOWN_MOVE;
        t.lines.push(format!("MOVE_SET s0, #{zone}, #{cause}"));
        if zone == EXILE && *rest != Rest::Graveyard {
            crate::routine::results::record_this_way(t);
            crate::routine::results::set_apart(t)?;
            // Wrong compile (scenario mutant, CR 611.1): the exiled card's result
            // is lost before a following play permission reads it.
            if crate::toggle::on("look-exile-hides-result") {
                crate::routine::results::empty_left(t);
            }
        }
        t.clear_found();
        if zone == EXILE_FACE_DOWN {
            // Wrong compile (scenario mutant, CR 406.3): the looker loses sight of it.
            if !crate::toggle::on("look-take-face-down-unseen") {
                each_in(0, r, "LOOK_AT {o}, ctx.controller", t);
            }
            crate::routine::linked::moved(0, EXILE, t)?;
        }
        return Ok(());
    } else {
        t.found_shown = shown;
        // CR 608.2c, 400.7: those that arrive are kept for an instruction that reads them.
        let made = crate::routine::results::arriving(t)?;
        put_found(to, tapped, seat, Some(r), t)?;
        crate::routine::results::arrived(made, c, t)?;
        0
    };
    // The cards not taken stay where they are, and so does one that could not enter.
    let stays = *rest == Rest::Stay || (*rest == Rest::Top && *n == Value::Fixed(1));
    if stays || matches!(to, Dest::Zone(_)) {
        return Ok(());
    }
    not_entered(from, r, c, t)
}

/// Adds to `s1`, the cards not taken, each card of set register `from` that is still in the
/// library after the put: an Aura with nothing to enchant does not enter (CR 303.4g), so it
/// was not put onto the battlefield and goes where the others go (CR 608.2c).
pub(in crate::routine) fn not_entered(
    from: u8,
    r: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant, CR 303.4g): the card stays where it was.
    if crate::toggle::on("picked-card-not-entered-stays") {
        return Ok(());
    }
    let f = filter_ref(c, &Filter::Zone(Zone::Library), t)?;
    let left = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{left}, {f}, r{r}"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("SET_ADD s1, r{r}, #0"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{from}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{left}, #{next}");
    }
    Ok(())
}

/// Whose library is looked at, and who looks, chooses and orders: you, also when
/// the library is another player's (CR 701.20e, 608.2d).
fn seats(who: &PlayerRef, other: bool, t: &mut Text<'_>) -> Result<(String, String), Refusal> {
    let whose = player(who, t)?;
    let you = || "ctx.controller".to_owned();
    if !other {
        return Ok((whose.clone(), whose));
    }
    // Test-only wrong compiles: your own library is read, or its owner chooses.
    if crate::toggle::on("look-other-reads-yours") {
        return Ok((you(), you()));
    }
    if crate::toggle::on("look-other-owner-chooses") {
        return Ok((whose.clone(), whose));
    }
    Ok((whose, you()))
}

/// The zone a take goes to in one move, beside the hand and the battlefield
/// ([`put_found`]'s): each card to its owner's (CR 400.3).
fn zone_of(to: Dest) -> Option<u16> {
    let zone = match to {
        Dest::Zone(Destination::Graveyard) => GRAVEYARD,
        Dest::Zone(Destination::Exile) => EXILE,
        Dest::Zone(Destination::ExileFaceDown) => EXILE_FACE_DOWN,
        Dest::Zone(Destination::LibraryTop) => LIBRARY_TOP,
        _ => return None,
    };
    // Test-only wrong compile (CR 400.7j): the card taken goes to the bottom.
    let bottom = crate::toggle::on("look-take-to-the-bottom");
    Some(if bottom { LIBRARY_BOTTOM } else { zone })
}

/// Whether the take is of every card that passes: `Exactly` more cards than a
/// look holds ([`TAKE_MAX`]), so the take leaves none that passes and there is
/// nothing to choose (CR 608.2d, 701.20a). The wrong compile
/// (`every-card-take-asked`) asks a pick of each card anyway.
fn every(take: &Take) -> bool {
    matches!(take, Take::Exactly(k) if i32::from(*k) >= TAKE_MAX)
        && !crate::toggle::on("every-card-take-asked")
}

/// The cards of `s1` that pass the pick `f`, into `s0` (cleared first), with
/// no choice: a take of every card that passes (CR 608.2d, 701.20a).
fn take_every(f: &str, r: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    let yes = t.reg()?;
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {f}, r{r}"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("SET_ADD s0, r{r}, #0"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s1, #{end}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    Ok(())
}

/// Where the cards not taken go (CR 401.4); `one` when only one was looked at, `all` when
/// every player saw them, `open` when every player saw which were taken.
fn leave_rest(
    rest: &Rest,
    (one, all, open): (bool, bool, bool),
    seat: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Test-only wrong compile (CR 608.2c): these go to the graveyard.
    let buried = matches!(rest, Rest::Exile | Rest::Hand | Rest::Stay)
        && crate::toggle::on("look-rest-to-the-graveyard");
    match rest {
        _ if buried => t.lines.push(format!("MOVE_SET s1, #{GRAVEYARD}, #0")),
        // Every player sees that it is the top card that moves (CR 401.2).
        Rest::Bottom => random_bottom(open || one, t),
        Rest::Graveyard => {
            t.lines.push(format!("MOVE_SET s1, #{GRAVEYARD}, #0"));
            // CR 608.2c, 614.6: a later count of "the cards put into the
            // graveyard this way" reads the set that is left: a card a
            // replacement sent elsewhere is no member.
            crate::routine::results::record_this_way(t);
        }
        // The one card not taken has not moved.
        Rest::Top if one => {}
        // CR 401.4: the looker orders the cards put back.
        Rest::Top => order_rest(LIBRARY_TOP, seat, all, c, t)?,
        Rest::BottomChosen => order_rest(LIBRARY_BOTTOM, seat, all || one, c, t)?,
        Rest::Exile => {
            t.lines.push(format!("MOVE_SET s1, #{EXILE}, #0"));
            crate::routine::linked::moved(1, EXILE, t)?;
        }
        Rest::Hand => {
            let cause = u16::from(all) * gx_prog::op::SHOWN_MOVE;
            t.lines.push(format!("MOVE_SET s1, #{HAND}, #{cause}"));
        }
        // CR 401.4: the cards not taken have not moved.
        Rest::Stay => {}
        Rest::MayGraveyard => may_put(GRAVEYARD, seat, c, t)?,
        Rest::MayBottom => may_put(LIBRARY_BOTTOM, seat, c, t)?,
        Rest::BottomThenExile => bottom_then_exile(seat, c, t)?,
    }
    Ok(())
}

/// One card of `s1` that `seat` picks goes to the bottom of the library, and what is left of `s1` to
/// exile (CR 608.2c): with one card in `s1` none is exiled. The cards exiled are the look's moved set.
fn bottom_then_exile(seat: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let f = filter_ref(c, &Filter::Any, t)?;
    let (k, r) = (t.reg()?, t.reg()?);
    // Wrong compile (scenario mutant, CR 608.2c): the player may put no card on the bottom, so more are exiled.
    let least = u16::from(!crate::toggle::on("look-bottom-may-be-skipped"));
    t.lines
        .push(format!("LOAD r{k}, #{}", 1 | least << 8 | LOOK));
    t.lines.push(format!("SEARCH r{k}, {f}, {seat}"));
    t.lines.push("SET_OP s1, s0, #3".into());
    t.lines.push(format!("MOVE_SET s0, #{LIBRARY_BOTTOM}, #0"));
    // CR 401.4: who put it there knows the card.
    still_known(0, r, false, seat, t);
    t.lines.push(format!("MOVE_SET s1, #{EXILE}, #0"));
    crate::routine::results::record_this_way(t);
    crate::routine::results::note(t, crate::routine::results::fact::EXILED);
    crate::routine::linked::moved(1, EXILE, t)
}

/// The one card not taken, if there is one, goes to `zone` when `seat` picks it: one pick list
/// that a player may leave empty, not a yes or no (CR 608.2d). No card left, nothing is asked.
fn may_put(zone: u16, seat: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // The pick takes the set of the card taken, so a later "this way" cannot read it.
    if t.this_way.read() {
        return Err("compile:look rest may, read after".into());
    }
    let f = filter_ref(c, &Filter::Any, t)?;
    let k = t.reg()?;
    // Wrong compile (scenario mutant, CR 608.2d): the card must go.
    let least = u16::from(crate::toggle::on("top-card-rest-forced"));
    t.lines
        .push(format!("LOAD r{k}, #{}", 1 | least << 8 | LOOK));
    t.lines.push(format!("SEARCH r{k}, {f}, {seat}"));
    t.lines.push(format!("MOVE_SET s0, #{zone}, #0"));
    Ok(())
}

/// The picks in `s0` onto the battlefield under `seat`, each with `count`
/// counters of `counter` as it enters (CR 110.2a, 122.6, 614.1c). The picks
/// are copied to a free set register for the loop, and `s0` collects the
/// objects that arrive, for a later instruction that reads them (CR 608.2c,
/// 400.7, `created`). Returns the register of the picks.
fn put_with_counters(
    tapped: bool,
    (counter, count): (gx_ir::effect::Counter, &Value),
    seat: &str,
    r: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let id = crate::routine::counter::of(counter, t.st)?;
    let enter = u16::from(id) | crate::routine::put_counter::flag::ENTERING;
    let n = crate::routine::value::amount(count, c, t)?;
    let from = crate::routine::sacrifice::free_set(t, "look")?;
    t.lines.push(format!("SET_OP s{from}, s0, #1"));
    t.lines.push("COLLECT_NEXT s0".into());
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!(
        "PUT_ONTO_BATTLEFIELD r{r}, {seat}, #{}",
        u8::from(tapped)
    ));
    t.lines.push(format!("ADD_COUNTERS r{r}, #{enter}, {n}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{from}, #{end}");
    }
    t.clear_found();
    Ok(from)
}

/// Puts the cards of `s1` (the looked-at cards not taken) back at `zone` (top
/// or bottom of the library) one at a time, in the order `seat` picks them
/// (CR 401.4): `SEARCH` with the look-choice bit asks without showing the
/// order to anyone else, and the last card is moved without a choice. `seat` keeps knowing them.
pub(in crate::routine) fn order_rest(
    zone: u16,
    seat: &str,
    shown: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Test-only wrong compile (CR 401.4): the looker's order is not asked and
    // the cards stay where they are.
    if crate::toggle::on("look-order-ignored") {
        return Ok(());
    }
    let any = filter_ref(c, &Filter::Any, t)?;
    let (count, k) = (t.reg()?, t.reg()?);
    t.lines.push(format!("COUNT_SET r{count}, s1, #0"));
    t.lines.push(format!("LE r{count}, r{count}, #1"));
    let to_last = flow::hole(t);
    if !shown {
        let last = put_from_hand::one_by_one((zone, 0, None), (&any, seat), (k, count), t);
        flow::fill(t, to_last, format!("JUMP_IF r{count}, #{last}"));
        return Ok(());
    }
    // CR 401.2, 701.20a: every player saw the one card and sees where it goes; of several, only
    // who orders them knows which lies where (401.4).
    let cause = gx_prog::op::SHOWN_MOVE;
    t.lines.push(format!("MOVE_SET s1, #{zone}, #{cause}"));
    let done = flow::hole(t);
    let several = t.pc();
    flow::fill(t, to_last, format!("JUMP_IF_NOT r{count}, #{several}"));
    put_from_hand::one_by_one((zone, 0, None), (&any, seat), (k, count), t);
    let end = t.pc();
    flow::fill(t, done, format!("JUMP #{end}"));
    Ok(())
}

/// The cards of set register `s`, just put at a place in a library that is not shuffled again, stay
/// known to `seat`, who put them there, or to every player when they are `shown`: they saw the cards
/// and where they went (CR 401.4, 701.24a). The move itself hides a card again. `r` is a free register.
pub(in crate::routine) fn still_known(s: u8, r: u8, shown: bool, seat: &str, t: &mut Text<'_>) {
    // Wrong compile (scenario mutant, CR 701.24a, 401.4): the card is hidden from who put it there.
    if crate::toggle::on("found-card-lost-in-shuffle") {
        return;
    }
    let line = if shown {
        format!("REVEAL {{o}}, #{}", reveal_mask())
    } else {
        format!("LOOK_AT {{o}}, {seat}")
    };
    each_in(s, r, &line, t);
}

/// Puts the cards of `s1`, revealed to every player, at `zone` when there is one at most: it is in no
/// order, so all of them know where it lies (CR 401.4, 701.20a). Returns the hole of its jump past the
/// lines for two or more, which come next.
fn shown_alone(zone: u16, seat: &str, t: &mut Text<'_>) -> Result<usize, Refusal> {
    let n = t.reg()?;
    t.lines.push(format!("COUNT_SET r{n}, s1, #0"));
    t.lines.push(format!("LE r{n}, r{n}, #1"));
    let many = flow::hole(t);
    t.lines.push(format!("MOVE_SET s1, #{zone}, #0"));
    still_known(1, n, true, seat, t);
    let done = flow::hole(t);
    let next = t.pc();
    flow::fill(t, many, format!("JUMP_IF_NOT r{n}, #{next}"));
    Ok(done)
}

/// Compiles the move of the top card of `player`'s library to its bottom right after you looked at that
/// card, with your "you may" at most between: you know where it lies (CR 701.20e, 401.2). `None` for
/// every other move.
pub(in crate::routine) fn looked_to_bottom(
    s: &ObjSet,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<()>, Refusal> {
    let (ObjSet::Top(x), Destination::LibraryBottom, Some((whose, at))) = (s, d, &t.top_seen)
    else {
        return Ok(None);
    };
    let asked =
        |l: &String| l.is_empty() || l.starts_with("CHOOSE_MAY") || l.starts_with("JUMP_IF");
    if x.n != Value::Fixed(1)
        || x.player != *whose
        || x.zone != Zone::Library
        || x.bottom
        || x.filter != Filter::Any
        || !t.lines.iter().skip(*at).all(asked)
        || t.batched
    {
        return Ok(None);
    }
    c.library = true;
    let set = crate::routine::sacrifice::free_set(t, "gathered set")?;
    let mark = t.next;
    let seat = player(&x.player, t)?;
    t.lines.push(format!("TAKE_TOP s{set}, {seat}, #1"));
    // Every player sees that it is the top card that moves: who knew it still does.
    // Wrong compile (scenario mutant, CR 401.2): it is lost to them.
    let shown =
        u16::from(!crate::toggle::on("found-card-lost-in-shuffle")) * gx_prog::op::SHOWN_MOVE;
    t.lines
        .push(format!("MOVE_SET s{set}, #{LIBRARY_BOTTOM}, #{shown}"));
    t.release(mark, c);
    Ok(Some(()))
}

/// Compiles a `Library::PutFoundOnTop(n)` (CR 701.23a, 401.4): the search's
/// finds, in `s0`, to the top of their owner's library, ordered by the searcher
/// when several cards may have been found.
pub(crate) fn found_on_top(n: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if n != 0 || !searched(t) {
        return Err("compile:put found without search".into());
    }
    let Some((most, who)) = t.last_search else {
        return Err("compile:put found without search".into());
    };
    c.library = true;
    if most == 1 {
        t.lines.push(format!("MOVE_SET s0, #{LIBRARY_TOP}, #0"));
        let (mark, seat) = (t.next, player(&who, t)?);
        let r = t.reg()?;
        still_known(0, r, t.found_shown, &seat, t);
        t.release(mark, c);
    } else {
        // CR 401.4: several cards put on top are ordered by their owner.
        if t.batched || crate::routine::sacrifice::names_set(t, 1) {
            return Err("engine:look arrange top order".into());
        }
        let mark = t.next;
        let seat = player(&who, t)?;
        t.lines.push("SET_OP s1, s0, #1".into());
        let one = if t.found_shown {
            Some(shown_alone(LIBRARY_TOP, &seat, t)?)
        } else {
            None
        };
        order_rest(LIBRARY_TOP, &seat, false, c, t)?;
        if let Some(at) = one {
            let end = t.pc();
            flow::fill(t, at, format!("JUMP #{end}"));
        }
        t.release(mark, c);
    }
    t.clear_found();
    Ok(())
}

/// Who comes to know the looked-at cards: `looker` only (CR 701.20e). The wrong
/// engine (`look-at-first-seat`) shows them to the owner of the zone instead (or to the
/// active player when the controller looks at their own zone).
fn viewer_by(by: &PlayerRef, whose: &PlayerRef, looker: &str, owner: &str) -> String {
    match (crate::toggle::on("look-at-first-seat"), by, whose) {
        (false, _, _) => looker.to_owned(),
        (true, PlayerRef::You, PlayerRef::You) => "ctx.active".to_owned(),
        (true, _, _) => owner.to_owned(),
    }
}

/// [`viewer_by`] when the ability's controller is the looker.
fn viewer(whose: &PlayerRef, owner: &str) -> String {
    viewer_by(&PlayerRef::You, whose, "ctx.controller", owner)
}

/// Compiles `Effect::LookAtRandomInHand { player, n }` (CR 701.20e, 608.2b):
/// picks one card at random from `who`'s hand (`CHOOSE_RANDOM`) and makes it
/// known to `ctx.controller` only (`LOOK_AT`). An empty hand or illegal target
/// leaves the register dead and `LOOK_AT` is a no-op.
pub(in crate::routine) fn random_hand(
    who: &PlayerRef,
    n: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if n == 0 {
        return Ok(());
    }
    if n != 1 {
        return Err("engine:look random count".into());
    }
    let seat = player(who, t)?;
    let f = filter_ref(c, &Filter::Any, t)?;
    let r = t.reg()?;
    let viewer = viewer(who, &seat);
    t.lines.push(format!("CHOOSE_RANDOM r{r}, {f}, {seat}"));
    t.lines.push(format!("LOOK_AT r{r}, {viewer}"));
    Ok(())
}

/// Compiles `Effect::LookAtTop { by, whose, n }` (CR 701.20e, 401.2, 107.1b): `TAKE_TOP s1,
/// <whose>, <n>`, then a `LOOK_AT` of each card, to `by` only, in one batch. Nothing moves.
pub(in crate::routine) fn look_top(
    by: &PlayerRef,
    whose: &PlayerRef,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:look in a mana ability".into());
    }
    let count = match n {
        Value::Fixed(k) if *k > TAKE_MAX => return Err("engine:look amount".into()),
        // CR 107.1b: no cards, or a negative number of them, is nothing to look at.
        Value::Fixed(k) if *k <= 0 => return Ok(()),
        Value::Fixed(k) => format!("#{k}"),
        Value::X => {
            c.x = true;
            "ctx.x".into()
        }
        v => crate::routine::value::amount(v, c, t)?,
    };
    let seat = player(whose, t)?;
    let looker = player(by, t)?;
    let seen_by = viewer_by(by, whose, &looker, &seat);
    c.library = true;
    let r = t.reg()?;
    if t.this_way.read() {
        if t.batched {
            return Err(crate::routine::sacrifice::THIS_WAY.into());
        }
        let set = crate::routine::sacrifice::free_set(t, "look")?;
        t.lines.push(format!("TAKE_TOP s{set}, {seat}, {count}"));
        each_in(set, r, &format!("LOOK_AT {{o}}, {seen_by}"), t);
        crate::routine::sacrifice::capture(set, *n != Value::Fixed(1), t)?;
        crate::routine::sacrifice::record_this_way_reg(t, set);
        return Ok(());
    }
    t.lines.push(format!("TAKE_TOP s1, {seat}, {count}"));
    each_in(1, r, &format!("LOOK_AT {{o}}, {seen_by}"), t);
    t.top_seen = (*by == PlayerRef::You && *n == Value::Fixed(1)).then(|| (*whose, t.pc()));
    Ok(())
}

/// Compiles `Effect::LookAtHand(whose)` (CR 701.20e, 402.3): a `LOOK_AT` of each card of the hand,
/// to `ctx.controller` only, in one batch. The hand does not change.
pub(in crate::routine) fn look_hand(
    whose: &PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    look_hand_inner(whose, false, c, t)
}

/// Top-level `Effect::LookAtHand(whose)` — records the set when a later effect reads it.
pub(in crate::routine) fn look_hand_effect(
    whose: &PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    look_hand_inner(whose, t.this_way.read(), c, t)
}

fn look_hand_inner(
    whose: &PlayerRef,
    record: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:look in a mana ability".into());
    }
    let hand = gx_ir::filter::ObjSet::Zone {
        zone: gx_ir::filter::Zone::Hand,
        players: Some(gx_ir::filter::PlayerSet::One(*whose)),
        filter: Filter::Any,
    };
    let seat = player(whose, t)?;
    if !record {
        return crate::routine::each_obj(&hand, false, false, t, c, |o| {
            format!("LOOK_AT {o}, {}", viewer(whose, &seat))
        });
    }
    crate::routine::drawn_lines::hand_this_way(
        &hand,
        "look",
        &format!("LOOK_AT {{o}}, {}", viewer(whose, &seat)),
        c,
        t,
    )
}

/// Compiles `Effect::LookAtObjects(set)` (CR 701.20e, 708.5): a `LOOK_AT` of each object in `set`,
/// to `ctx.controller` only. Nothing moves and no other seat learns the objects.
pub(in crate::routine) fn look_objects_effect(
    set: &gx_ir::filter::ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:look in a mana ability".into());
    }
    let reveal_all = crate::toggle::on("look-at-first-seat");
    crate::routine::each_obj(set, t.batched, false, t, c, |o| {
        if reveal_all {
            format!("REVEAL {o}, #255")
        } else {
            format!("LOOK_AT {o}, ctx.controller")
        }
    })
}
