//! `gx-core::control::cast::chooser`: a spell or an activated ability one of whose targets an
//! opponent chooses (CR 601.2c, 602.2b; `gx_prog::side::PickRules`).
//!
//! With several opponents in the game the controller names the one who chooses, as the target is
//! reached: a `CHOOSE` code of that seat, offered only for an opponent who has a target to
//! choose. The seat named is kept in the stack object's `REF_SEAT` fact, under the undo mark of
//! the cast. A target "they control" is judged for that player until the spell or ability has
//! left the stack, and for a copy and for changed targets too, so there the fact stays; after
//! any other target it is cleared, and the next one asks for a name again. New targets are
//! chosen by the player who changes them (CR 115.7, 707.10c), never by the opponent.
//!
//! Everything else is the controller's: the list and the answer are judged for them ("you
//! control", hexproof), as in [`super::super::trigger::chooser`], which holds the same rule for
//! triggered abilities.
//!
//! Cost: a program with no such card tests one word of flags at a target decision.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Spell;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::activate::SLOT_WORDS;
use super::super::trigger::chooser::rule;
use super::super::{Ctx, GameStore, StepError};
use super::SLOT_BASE;
use crate::legal::{Sink, arg_of, class, class_of};

/// A target an opponent chooses.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    /// The spell or ability on the stack.
    o: ObjRef,
    /// The target must be that opponent's: "they control".
    theirs: bool,
}

/// Whether some card of the program has such a target.
#[inline]
pub(crate) fn any(prog: &dyn Program) -> bool {
    use gx_prog::side;
    prog.side_flags() & side::flag(side::PICK_RULES) != 0
}

/// Target `i` of `effect`, the spell or ability `o`, where an opponent chooses it. One chosen at
/// random is nobody's ([`super::super::trigger::chooser::draw`]).
pub(crate) fn place(prog: &dyn Program, effect: &Spell<'_>, o: ObjRef, i: usize) -> Option<Place> {
    rule(prog, (effect.routine, i)).filter(|&k| k != gx_prog::side::chooser::AT_RANDOM)?;
    let theirs = effect.targets.get(i)?.filter.reads_named_opponent();
    Some(Place { o, theirs })
}

/// The opponent named for the spell or activated ability in slot `si`, on the stack.
pub(crate) fn named<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<u8> {
    let r = g.regions();
    if r.slots.get(si)?.zone != gx_state::zone::stack(r.n) {
        return None;
    }
    u8::try_from(crate::trigger::player::ref_seat(g, si)?).ok()
}

/// The opponents of `ctl` in the game.
fn opponents<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ctl: u8,
) -> u8 {
    cx.live_mask() & !(1u8 << (ctl & 7))
}

/// The opponent who chooses the target at `at`, `None` while the controller `ctl` is to name
/// one, and the controller when nobody else is left.
fn who<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Place,
    ctl: u8,
) -> Option<u8> {
    let others = opponents(cx, ctl);
    match others.count_ones() {
        0 => Some(ctl),
        1 => Some(others.trailing_zeros() as u8),
        _ => named(cx.g, usize::from(at.o.slot)).filter(|&s| others >> (s & 7) & 1 != 0),
    }
}

/// The seat asked at `at`: the opponent who chooses, else the controller `ctl`, who names one.
/// An opponent nobody had to name is kept as one named is, where the target is to be theirs.
pub(crate) fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Place,
    ctl: u8,
) -> Result<u8, StepError> {
    let Some(s) = who(cx, at, ctl) else {
        // CR 800.4g: the one named has left. Their name goes too, or "they control" would still be theirs.
        if named(cx.g, usize::from(at.o.slot)).is_some() {
            keep(cx, at.o, None)?;
        }
        return Ok(ctl);
    };
    if at.theirs && s != ctl && named(cx.g, usize::from(at.o.slot)) != Some(s) {
        keep(cx, at.o, Some(s))?;
    }
    Ok(s)
}

/// The seats (a mask) the controller `ctl` may name at `at`, `None` when they have none to name.
/// `list` lists the targets of every opponent; where the target is to be the chooser's own, only
/// the controllers of those can choose one (CR 601.2c).
pub(crate) fn name_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Place,
    ctl: u8,
    list: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &mut Sink) -> Result<(), StepError>,
) -> Result<Option<u8>, StepError> {
    if who(cx, at, ctl).is_some() {
        return Ok(None);
    }
    let others = opponents(cx, ctl);
    // Engine point `names-an-opponent-with-no-target` (wrong, CR 601.2c).
    if !at.theirs || gx_state::mutant::on("names-an-opponent-with-no-target") {
        return Ok(Some(others));
    }
    with_targets(cx, list).map(|m| Some(m & others))
}

/// The seats that control a target `list` lists.
#[inline(never)]
fn with_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    list: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &mut Sink) -> Result<(), StepError>,
) -> Result<u8, StepError> {
    let mut codes = [0u32; SLOT_WORDS * 32];
    let mut sink = Sink::all(&mut codes);
    list(cx, &mut sink)?;
    let n = sink.count() as usize;
    let slots = cx.g.regions().slots;
    Ok(codes
        .iter()
        .take(n)
        .filter(|&&c| class_of(c) == class::CHOOSE)
        .filter_map(|&c| slots.get(arg_of(c).checked_sub(SLOT_BASE)? as usize))
        .fold(0, |m, s| m | 1 << (s.controller() & 7)))
}

/// Answers which of `seats` chooses the target at `at`.
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Place,
    seats: u8,
    action: u32,
) -> Result<(), StepError> {
    let s = arg_of(action);
    if class_of(action) != class::CHOOSE || s >= 8 || seats >> s & 1 == 0 {
        return Err(StepError::OutOfRange);
    }
    keep(cx, at.o, Some(s as u8))
}

/// The target at `at` is chosen: a name it alone needed is forgotten.
pub(crate) fn chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Place,
) -> Result<(), StepError> {
    // Engine point `opponent-named-once` (wrong, CR 601.2c): one opponent chooses every target.
    if at.theirs
        || named(cx.g, usize::from(at.o.slot)).is_none()
        || gx_state::mutant::on("opponent-named-once")
    {
        return Ok(());
    }
    keep(cx, at.o, None)
}

/// Writes the opponent named for `o`, or that none is.
fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: Option<u8>,
) -> Result<(), StepError> {
    let (kind, value) = match seat {
        Some(s) => (K::Designate, u32::from(s) + 1),
        None => (K::Undesignate, 0),
    };
    let b = cx.batch()?;
    let ev = Event::new(kind, b)
        .with_a(o.to_u32())
        .with_seat(SEAT_NONE)
        .with_c(u32::from(designation::REF_SEAT) | value << 8);
    cx.emit_with(&ev, &[]).map(|_| ())
}
