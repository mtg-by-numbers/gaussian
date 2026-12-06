//! `gx-compile::routine::dest`: the op text of a `Move` to a destination (CR
//! 400.3, 401.7).
//!
//! A `MOVE` operand names a zone kind in its low byte and a position in its
//! high byte (02's `zone` operand: 0 top, 1 bottom, 2 shuffled in; exec
//! resolves the kind to the owner's zone, CR 400.3). "`n`th from the top" is
//! position `0x80 | (n - 1)`, the number of cards above it, for `n` from 2 to
//! 128; the state's move puts a card past the bottom on the bottom (CR
//! 401.7). Any other `n` refuses `engine:library position <n>`.
//!
//! "Shuffle it into its owner's library" ([`shuffled`]) puts each object on
//! top of its owner's library and then shuffles each of those libraries once
//! with `SHUFFLE` (CR 701.24a, 701.24c), even when the set is empty (CR
//! 701.24d); a set of several owners refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Compiled;
use crate::filter::Refusal;
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjSet, PlayerRef, Zone};

/// The first "`n`th from the top" position code (gx-core
/// `exec::codes::position::FROM_TOP`); the low seven bits hold `n - 1`.
const FROM_TOP: u16 = 0x80;

/// Compiles `Move(s, d)`: an exile a later return reads is
/// [`super::until::exile`]'s; any other is `d`'s op on each object.
pub(super) fn line(
    s: &ObjSet,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    if t.this_way.returns() {
        return super::until::exile(s, d, c, t);
    }
    let op = move_op(d, c)?;
    super::each_obj(s, alone, true, t, c, |o| op.replace("{o}", o))
}

/// The routine text of a move to `d`, `{o}` standing for the moved object.
pub(super) fn move_op(d: Destination, c: &mut Compiled) -> Result<String, Refusal> {
    Ok(match d {
        Destination::Exile => "EXILE {o}".into(),
        Destination::Hand => "MOVE {o}, #1, #0".into(),
        Destination::Graveyard => "MOVE {o}, #3, #0".into(),
        Destination::LibraryTop => {
            c.library = true;
            "MOVE {o}, #0, #0".into()
        }
        Destination::LibraryBottom => {
            c.library = true;
            "MOVE {o}, #256, #0".into()
        }
        Destination::LibraryFromTop(n) => {
            c.library = true;
            format!("MOVE {{o}}, #{}, #0", from_top(n)?)
        }
        // A move into the shuffled library is [`shuffled`]'s: one move and a
        // shuffle of the library, never a lone op.
        Destination::LibraryShuffled => return Err("compile:shuffled library move".into()),
    })
}

/// The position code of "shuffled in" (gx-core `exec::codes::position`).
const SHUFFLED_IN: u16 = 2;

/// "Shuffle `s` into its owners' libraries" (CR 701.24a): each object on top
/// of its owner's library, then each of those libraries shuffled once. The
/// owner of one object is read before it moves, so the library is shuffled
/// even when the object is gone or went elsewhere (CR 701.24c). A set of the
/// cards in a hand, graveyard or library of named players, whose owners are
/// those players (CR 400.3), shuffles each of their libraries even when the
/// set is empty (CR 701.24d); any other set (permanents, several owners, a
/// union) refuses by name.
pub(super) fn shuffled(
    s: &ObjSet,
    alone: bool,
    t: &mut super::Text<'_>,
    c: &mut Compiled,
) -> Result<(), Refusal> {
    // A shuffle draws against the library as it is, so it cannot sit inside
    // a batch whose moves are not yet written (exec `NeedsFlush`).
    if alone {
        return Err("engine:shuffle inside a simultaneous batch".into());
    }
    c.library = true;
    let top = |o: &str| format!("MOVE {o}, #0, #0");
    match s {
        ObjSet::One(o) => {
            let owner = super::player(&PlayerRef::OwnerOf(*o), t)?;
            super::each_obj(s, alone, true, t, c, top)?;
            t.lines.push(format!("SHUFFLE {owner}"));
            Ok(())
        }
        ObjSet::Zone {
            zone: Zone::Hand | Zone::Graveyard | Zone::Library,
            players: Some(owners),
            ..
        } => {
            if crate::toggle::on("shuffled-set-shuffles-per-card") {
                let op = format!("MOVE {{o}}, #{}, #0", SHUFFLED_IN << 8);
                return super::each_obj(s, alone, true, t, c, |o| op.replace("{o}", o));
            }
            super::each_obj(s, alone, true, t, c, top)?;
            super::each_seat(owners, true, t, |p| format!("SHUFFLE {p}"))
        }
        _ => Err("engine:shuffle a set of several owners into libraries".into()),
    }
}

/// The `zone` operand of "`n`th from the top of its owner's library": the
/// library's zone code 0, and `n - 1` cards above it (CR 401.7).
fn from_top(n: u8) -> Result<u16, Refusal> {
    if !(2..=128).contains(&n) {
        return Err(format!("engine:library position {n}"));
    }
    if crate::toggle::on("library-from-top-is-top") {
        return Ok(0);
    }
    Ok((FROM_TOP | u16::from(n - 1)) << 8)
}

/// Whether a `Move` destination returns its object to the battlefield: none
/// does today. A read after such a return must follow the object, which the
/// copy cannot do (CR 608.2h), so `line` refuses it. The match is exhaustive,
/// no wildcard: a new `Destination` cannot compile without choosing.
pub(super) const fn returns_to_battlefield(d: Destination) -> bool {
    match d {
        Destination::Exile
        | Destination::Hand
        | Destination::Graveyard
        | Destination::LibraryTop
        | Destination::LibraryBottom
        | Destination::LibraryFromTop(_)
        | Destination::LibraryShuffled => false,
    }
}
