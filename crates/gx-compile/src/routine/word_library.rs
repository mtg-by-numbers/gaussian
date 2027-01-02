//! `gx-compile::routine::word_library`: a word of targeted cards put into one
//! position of their owner's library together (CR 401.4, 115.1).
//!
//! "Put any number of target creature cards from your graveyard on top of your
//! library" reads the word as the `ObjSet::Union` of its targets. The cards go
//! in at the same time, so their owner arranges them and does not reveal the
//! order; one `MOVE` of each, in target order, would leave it to the order the
//! targets were chosen in. An "up to N" word of up to six targets arrives as a
//! batch of one `Move` per target and is read back as their union.
//!
//! | Routine | Op text |
//! |---|---|
//! | the word | `SET_OP s0, s0, #0`; `SET_ADD s0, r<i>, #0` for each target `i` (a dead register adds nothing, CR 608.2b); `MOVE_SET s0, #zone, #0` |
//! | the order | [`put_from_hand::order_in_library`]'s loop over `s0`, the owner's pick of one card at a time (no choice for 0 or 1 cards) |
//! | several owners ([`each_owner`]) | the set moved by one `MOVE_SET s0` is held in `s2`; `FOR_EACH_SEAT` puts the seat's own cards that are in a library and are no tokens into `s1`, then the same loop picks from `s1` (401.4) |
//!
//! `LibraryTopYourOrder` has you pick the order of a word, whoever owns the cards.
//!
//! When the cards share one owner (the controller's own, or one target
//! player's) the loop names that seat. A word of cards that may have several
//! owners, and a whole set of objects put into one position (`Move` of all
//! creatures), has each owner arrange their own ([`together`]).
//! A body that already names `s0` or `s1` moves as it did too. A word of seven
//! or eight targets is gathered into a set register of its own ([`super::word`]):
//! [`gathered`] moves that set and copies it into `s0` for the same loop.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_ir::flow::Cond;

use super::{Compiled, Text, dest, filter_ref, mill_this_way, put_from_hand, sacrifice};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, Zone};
use gx_prog::filter::{prop, seats};

/// The targets of `s`, when it is a word of two or more of them.
fn word_of(s: &ObjSet) -> Option<Vec<u8>> {
    let ObjSet::Union(v) = s else {
        return None;
    };
    let mut out = Vec::with_capacity(v.len());
    for a in v {
        let ObjSet::One(ObjRef::Target(i)) = a else {
            return None;
        };
        if *i >= 8 || out.contains(i) {
            return None;
        }
        out.push(*i);
    }
    (out.len() > 1).then_some(out)
}

/// [`line`] for effect `e`, when it is a `Move`, or the batch of one `Move`
/// per target that the front end makes of an "up to N" word (CR 608.2f).
pub(super) fn effect(
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    match e {
        Effect::Move(s, d) => line(s, *d, c, t),
        Effect::If {
            cond,
            then,
            otherwise,
        } if otherwise.is_empty() && is_batch(cond) => {
            let (s, d) = batch_of_moves(then)?;
            line(&s, d, c, t)
        }
        _ => None,
    }
}

/// Whether `c` is the sentinel condition of a simultaneous batch.
fn is_batch(c: &Cond) -> bool {
    matches!(c, Cond::OnEvent(c) if matches!(&**c, Cond::All(v) if v.is_empty()))
}

/// The one set and destination of `arms`, when each moves a set of its own to
/// the same place.
fn batch_of_moves(arms: &[Effect]) -> Option<(ObjSet, Destination)> {
    let mut sets = Vec::with_capacity(arms.len());
    let mut to = None;
    for a in arms {
        let Effect::Move(s, d) = a else {
            return None;
        };
        if to.replace(*d).is_some_and(|was| was != *d) {
            return None;
        }
        sets.push(s.clone());
    }
    Some((ObjSet::Union(sets), to?))
}

/// `Move(s, d)` of a word of your own cards to the top or bottom of their
/// library: the move and the owner's order choice. `None` when it is not
/// that, and the move is compiled as any other.
pub(super) fn line(
    s: &ObjSet,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let zone = zone_of(d)?;
    let word = word_of(s)?;
    if t.batched || t.this_way.read() || sacrifice::names_set(t, 0) || sacrifice::names_set(t, 1) {
        return unordered(d);
    }
    let Some(owner) = arranger(d, &word, t) else {
        return together(s, d, c, t);
    };
    Some(put(&word, zone, owner, c, t))
}

/// A word that cannot be arranged here: compiled as any other move, but never where the text gives
/// you the order or a place under other cards.
fn unordered(d: Destination) -> Option<Result<(), Refusal>> {
    // Scoped wrong compile (CR 401.4): the objects move one by one, unarranged.
    if crate::toggle::on("library-owners-unasked") {
        return None;
    }
    matches!(
        d,
        Destination::LibraryTopYourOrder | Destination::LibraryFromTop(_)
    )
    .then(|| Err("compile:order of a library move".into()))
}

/// `Move(s, d)` of a set of objects, any owners, to the top or bottom of their
/// libraries: one `MOVE_SET`, then each owner's order choice. `None` when `s`
/// is one object, but a top card you looked at, or the registers are taken, and the move is compiled as any
/// other.
pub(super) fn together(
    s: &ObjSet,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let zone = zone_of(d)?;
    // A run word is refused as one set first, and then gathered ([`gathered`]).
    if let (ObjSet::RunWord, _) | (ObjSet::One(_), false) = (s, t.batched) {
        return None;
    }
    // One card is in no order; you may have looked at it.
    if let ObjSet::Top(_) = s {
        return super::m1p::look::looked_to_bottom(s, d, c, t).transpose();
    }
    // Permanents, or a word of targets; a whole hand or graveyard is
    // [`put_from_hand::order_moved`]'s.
    let several = match s {
        ObjSet::Union(v) => v
            .iter()
            .all(|a| matches!(a, ObjSet::One(ObjRef::Target(_)))),
        ObjSet::Zone { zone, .. } => *zone == Zone::Battlefield,
        _ => false,
    };
    if !several
        || t.batched
        || t.this_way.read()
        || (0..3).any(|i| sacrifice::names_set(t, i))
        || crate::toggle::on("library-owners-unasked")
    {
        return unordered(d);
    }
    let from = t.lines.len();
    let done = move_and_order(s, d, zone, c, t);
    for l in t.lines.iter_mut().skip(from) {
        *l = in_dead_sets(l);
    }
    Some(done)
}

/// The set registers of [`together`]'s ops are dead when they end, so they are
/// written `s@L0` to `s@L2`, which no later instruction's look for a taken
/// register reads; this names them in the finished routine.
pub(super) fn place(lines: &mut [String]) {
    for l in lines {
        if l.contains("s@L") {
            *l = l.replace("s@L", "s");
        }
    }
}

fn move_and_order(
    s: &ObjSet,
    d: Destination,
    zone: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    c.library = true;
    t.lines.push("SET_OP s0, s0, #0".into());
    let mark = t.next;
    mill_this_way::collect_into(s, 0, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    t.lines.push(format!("MOVE_SET s0, #{zone}, #0"));
    if d == Destination::LibraryTopYourOrder {
        return order(zone, PlayerRef::You, c, t);
    }
    each_owner(zone, c, t)
}

/// Each seat arranges its own cards among those `s0` holds (CR 401.4). A token
/// ceases to exist (CR 111.7) and a card a replacement sent elsewhere is in no
/// library: neither is arranged.
fn each_owner(zone: u16, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let arranged = Filter::AllOf(vec![
        Filter::Zone(Zone::Library),
        Filter::Not(Box::new(Filter::Token)),
    ]);
    let arranged = filter_ref(c, &arranged, t)?;
    let any = filter_ref(c, &Filter::Any, t)?;
    let (seat, card, k, n) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    t.lines.push("SET_OP s2, s0, #1".into());
    let seats_head = t.pc();
    t.lines.push(String::new());
    t.lines.push("SET_OP s1, s1, #0".into());
    let own_head = t.pc();
    t.lines.push(String::new());
    let next_card = own_head + 7;
    t.lines.push(format!("TEST r{n}, {arranged}, r{card}"));
    t.lines.push(format!("JUMP_IF_NOT r{n}, #{next_card}"));
    t.lines.push(format!("GET r{n}, r{card}, #{}", prop::OWNER));
    t.lines.push(format!("EQ r{n}, r{n}, r{seat}"));
    t.lines.push(format!("JUMP_IF_NOT r{n}, #{next_card}"));
    t.lines.push(format!("SET_ADD s1, r{card}, #0"));
    t.lines.push(format!("NEXT #{own_head}"));
    let counted = t.pc();
    t.lines[own_head] = format!("FOR_EACH_IN r{card}, s2, #{counted}");
    t.lines.push(format!("COUNT_SET r{n}, s1, #0"));
    t.lines.push(format!("LE r{n}, r{n}, #1"));
    let skip = t.pc();
    t.lines.push(String::new());
    let whose = format!("r{seat}");
    let zone = beneath_what_stays(zone, (1, &arranged), &whose, t)?;
    put_from_hand::one_by_one((zone, 0, None), (&any, &whose), (k, n), t);
    let next_seat = t.pc();
    t.lines.push(format!("NEXT #{seats_head}"));
    t.lines[skip] = format!("JUMP_IF r{n}, #{next_seat}");
    let end = t.pc();
    t.lines[seats_head] = format!("FOR_EACH_SEAT r{seat}, #{}, #{end}", seats::ALL);
    Ok(())
}

/// [`line`] for a word [`super::word`] gathered into set register `s@W<k>@`,
/// whose first target is `first`: `None` when the move is compiled as before.
pub(super) fn gathered(
    d: Destination,
    first: u8,
    k: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let zone = zone_of(d)?;
    if t.this_way.read() || sacrifice::names_set(t, 0) || sacrifice::names_set(t, 1) {
        return unordered(d);
    }
    let Some(owner) = arranger(d, &[first], t) else {
        return several_owners((d, zone), k, c, t);
    };
    c.library = true;
    t.lines.push(format!("MOVE_SET s@W{k}@, #{zone}, #0"));
    if crate::toggle::on("target-word-library-no-order") {
        return Some(Ok(()));
    }
    t.lines.push(format!("SET_OP s0, s@W{k}@, #1"));
    Some(order(zone, owner, c, t))
}

/// [`gathered`] for cards that may have several owners: each arranges their own (CR 401.4).
fn several_owners(
    (d, zone): (Destination, u16),
    k: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    if t.batched || sacrifice::names_set(t, 2) {
        return unordered(d);
    }
    // Scoped wrong compile (CR 401.4): the objects move one by one, unarranged.
    if crate::toggle::on("library-owners-unasked") {
        return None;
    }
    c.library = true;
    t.lines.push(format!("MOVE_SET s@W{k}@, #{zone}, #0"));
    let from = t.lines.len();
    t.lines.push(format!("SET_OP s0, s@W{k}@, #1"));
    let done = each_owner(zone, c, t);
    for l in t.lines.iter_mut().skip(from) {
        *l = in_dead_sets(l);
    }
    Some(done)
}

/// Line `l` with the set registers 0 to 2 written as `s@L0` to `s@L2` ([`place`]).
fn in_dead_sets(l: &str) -> String {
    (0..3).fold(l.to_owned(), |l, i| {
        l.replace(&format!(" s{i}"), &format!(" s@L{i}"))
    })
}

/// The one player who owns every target of `word` (CR 108.3): "you", or the
/// player chosen as target `k` when every filter requires that owner.
fn common_owner(word: &[u8], t: &Text<'_>) -> Option<PlayerRef> {
    let of = |i: u8| {
        if dest::owner_is_you(i, t) {
            return Some(PlayerRef::You);
        }
        let f = &t.targets.get(usize::from(i))?.filter;
        dest::filter_owner_target(f).map(PlayerRef::Target)
    };
    let first = of(*word.first()?)?;
    word.iter().all(|&i| of(i) == Some(first)).then_some(first)
}

/// The `MOVE_SET` zone operand of a place in a library.
fn zone_of(d: Destination) -> Option<u16> {
    match d {
        Destination::LibraryTop | Destination::LibraryTopYourOrder => Some(0),
        Destination::LibraryBottom => Some(256),
        // Objects put third from the top together are arranged there too (CR 401.4, 401.7).
        Destination::LibraryFromTop(n) => dest::from_top(n).ok(),
        _ => None,
    }
}

/// Who picks the order of `word` at `d`: its one owner, or you where the text gives you the order
/// (CR 401.4, 101.1).
fn arranger(d: Destination, word: &[u8], t: &Text<'_>) -> Option<PlayerRef> {
    if d == Destination::LibraryTopYourOrder {
        return Some(PlayerRef::You);
    }
    common_owner(word, t)
}

/// The order choice of player `owner` over the cards of `s0` just moved (CR 401.4).
fn order(zone: u16, owner: PlayerRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.this_way.shuffled_next(&owner) {
        return Ok(());
    }
    let seat = super::player(&owner, t)?;
    let k = t.reg()?;
    let zone = if (zone >> 8) as u8 > FROM_TOP {
        let library = filter_ref(c, &Filter::Zone(Zone::Library), t)?;
        beneath_what_stays(zone, (0, &library), &seat, t)?
    } else {
        zone
    };
    put_from_hand::order_in_library(zone, 0, &seat, k, c, t)
}

/// The position code "as many cards above it as its low bits say" (`position::FROM_TOP`).
const FROM_TOP: u8 = 0x80;

/// The place where the cards of set `s`, put into `seat`'s library at `zone`, are arranged: `zone`, or for a place
/// counted from the top a register with the smaller of that number and the cards that were there before, those of
/// filter `library` less the set (CR 401.4, 401.7). Without it a card moved among the others would pass them.
fn beneath_what_stays(
    zone: u16,
    (s, library): (u8, &str),
    seat: &str,
    t: &mut Text<'_>,
) -> Result<u16, Refusal> {
    // Wrong compile (CR 401.4): the place is counted over the cards that are arranged too.
    let short = crate::toggle::on("library-place-counts-the-arranged");
    if (zone >> 8) as u8 <= FROM_TOP || short {
        return Ok(zone);
    }
    let above = t.reg()?;
    let mark = t.next;
    let (card, own) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{above}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("GET r{own}, r{card}, #{}", prop::OWNER));
    t.lines.push(format!("EQ r{own}, r{own}, {seat}"));
    t.lines.push(format!("ADD r{above}, r{above}, r{own}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_OBJ r{card}, {library}, #{end}");
    t.lines.push(format!("COUNT_SET r{own}, s{s}, #0"));
    t.lines.push(format!("SUB r{above}, r{above}, r{own}"));
    t.lines
        .push(format!("MIN r{above}, r{above}, #{}", zone >> 8 & 0x7F));
    t.next = mark;
    Ok((dest::BENEATH | u16::from(above)) << 8 | zone & 0xFF)
}

fn put(
    word: &[u8],
    zone: u16,
    owner: PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    c.library = true;
    t.lines.push("SET_OP s0, s0, #0".into());
    for i in word {
        t.lines.push(format!("SET_ADD s0, r{i}, #0"));
    }
    t.lines.push(format!("MOVE_SET s0, #{zone}, #0"));
    // Test-only wrong compile (CR 401.4): the cards stay in target order.
    if crate::toggle::on("target-word-library-no-order") {
        return Ok(());
    }
    order(zone, owner, c, t)
}
