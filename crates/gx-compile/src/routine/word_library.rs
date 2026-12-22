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
//!
//! Only a word whose cards share one owner is read this way: the controller's
//! own cards, or the cards of one target player ("from target player's
//! graveyard"), so the owner is the one seat the loop names. A word of cards
//! that may have several owners moves as it did (each owner would arrange
//! their own, 401.4).
//! A body that already names `s0` or `s1` moves as it did too. A word of seven
//! or eight targets is gathered into a set register of its own ([`super::word`]):
//! [`gathered`] moves that set and copies it into `s0` for the same loop.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_ir::flow::Cond;

use super::{Compiled, Text, dest, put_from_hand, sacrifice};
use crate::filter::Refusal;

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
        return None;
    }
    let owner = common_owner(&word, t)?;
    Some(put(&word, zone, owner, c, t))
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
        return None;
    }
    let owner = common_owner(&[first], t)?;
    c.library = true;
    t.lines.push(format!("MOVE_SET s@W{k}@, #{zone}, #0"));
    if crate::toggle::on("target-word-library-no-order") {
        return Some(Ok(()));
    }
    t.lines.push(format!("SET_OP s0, s@W{k}@, #1"));
    Some(order(zone, owner, c, t))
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

/// The `MOVE_SET` zone operand of the top or bottom of a library.
fn zone_of(d: Destination) -> Option<u16> {
    match d {
        Destination::LibraryTop => Some(0),
        Destination::LibraryBottom => Some(256),
        _ => None,
    }
}

/// The owner's order choice over the cards of `s0` just moved (CR 401.4).
fn order(zone: u16, owner: PlayerRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let seat = super::player(&owner, t)?;
    let k = t.reg()?;
    put_from_hand::order_in_library(zone, 0, &seat, k, c, t)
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
