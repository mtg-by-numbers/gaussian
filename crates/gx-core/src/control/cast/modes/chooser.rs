//! `gx-core::control::cast::modes::chooser`: a modal spell whose modes are
//! chosen by a player other than its controller (CR 700.2e, 601.2b).
//!
//! The other player chooses when the controller normally would, in the mode
//! stage; the controller still announces everything else (targets, X, the
//! cost). With several other live players the controller decides first which
//! one chooses: that seat pick is a `CHOOSE` code of the seat, asked of the
//! controller, and its answer waits in the frame's cursor (free in the mode
//! stage once the kickers are announced) as seat + 1 until the stage ends.
//!
//! Cost: a spell with `Program::mode_chooser` the controller reads one
//! virtual call at a mode decision and nothing elsewhere.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use gx_prog::spell::{Spell, mode_chooser};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::{Announce, CURSOR, PART, SEAT, announcing};
use crate::legal::{Sink, class, code};

/// Who acts at the mode stage of the frame's spell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Who {
    /// This seat chooses the modes.
    Chooser(u8),
    /// The controller picks which of these seats (a mask) chooses.
    Pick(u8),
}

/// Whether the spell's modes are chosen by a player other than its controller.
#[inline]
pub(crate) fn another(prog: &dyn Program, spell: &Spell<'_>) -> bool {
    prog.mode_chooser(spell.routine) == mode_chooser::ANOTHER
        // Engine point `mode-chooser-is-controller` (wrong, CR 700.2e).
        && !gx_state::mutant::on("mode-chooser-is-controller")
}

/// How many modes the controller of the spell `o` on the stack chose for it, one chosen twice
/// counted twice (CR 700.2, 700.2d): none of those another player chose (CR 700.2e).
pub(crate) fn chosen_by_controller<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    o: gx_state::store::ObjRef,
) -> Option<u32> {
    let s = *g.regions().slots.get(usize::from(o.slot))?;
    let spell = super::super::super::resolve::effect_of(prog, &s)?;
    // Engine point (wrong, CR 700.2e): the modes that another player chose are counted too.
    if another(prog, &spell) && !gx_state::mutant::on("modes-of-another-chooser-counted") {
        return Some(0);
    }
    let n = super::super::mode_of(g, o).count_ones();
    // Engine point (wrong, CR 700.2d): one mode, however many were chosen.
    let one = gx_state::mutant::on("modes-chosen-is-one");
    Some(if one { n.min(1) } else { n })
}

/// Who acts now (CR 700.2e): the controller `seat` when the spell has no
/// other chooser or no other player is left; the one other player; or, with
/// several, the seat the controller picked, else the pick is pending.
pub(crate) fn who<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Who {
    let others = cx.live_mask() & !(1u8 << (seat & 7));
    match others.count_ones() {
        0 => Who::Chooser(seat),
        1 => Who::Chooser(others.trailing_zeros() as u8),
        _ => {
            let picked = cx.read(f.at as usize + CURSOR, 1) as u8;
            if picked != 0 && others & 1u8 << ((picked - 1) & 7) != 0 {
                Who::Chooser(picked - 1)
            } else {
                Who::Pick(others)
            }
        }
    }
}

/// The seat asked at the mode stage: the chooser, else the controller.
pub(crate) fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, part): (&Spell<'_>, u8),
    seat: u8,
) -> u8 {
    let prog = cx.env.derive.prog;
    if !matches!(announcing(spell, part, false), Some(Announce::Mode)) || !another(prog, spell) {
        return seat;
    }
    match who(cx, f, seat) {
        Who::Chooser(s) => s,
        Who::Pick(_) => seat,
    }
}

/// The seat that chooses the modes of the frame's spell (CR 700.2e): the
/// chooser when another player does, else `seat`, the controller. Read before
/// the mode stage's end rewrites the cursor that holds the controller's pick.
pub(crate) fn seat_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (prog, spell): (&dyn Program, &Spell<'_>),
    seat: u8,
) -> u8 {
    // Wrong engine (point `dilemma-for-controller`, CR 700.17).
    if !another(prog, spell) || gx_state::mutant::on("dilemma-for-controller") {
        return seat;
    }
    match who(cx, f, seat) {
        Who::Chooser(s) => s,
        Who::Pick(_) => seat,
    }
}

/// Lists the seat pick when it is pending (CR 700.2e): a `CHOOSE` of each
/// other live seat. True when it listed.
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, seat): (&Spell<'_>, u8),
    sink: &mut Sink,
) -> bool {
    if !another(cx.env.derive.prog, spell) {
        return false;
    }
    let Who::Pick(mask) = who(cx, f, seat) else {
        return false;
    };
    for s in (0..8u32).filter(|s| mask >> s & 1 != 0) {
        if !sink.push(code(class::CHOOSE, s)) {
            break;
        }
    }
    true
}

/// Answers the seat pick `v` (CR 700.2e): true when the pick was pending
/// (a seat not among the others is out of range).
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (prog, spell): (&dyn Program, &Spell<'_>),
    v: u32,
) -> Result<bool, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    if !another(prog, spell) {
        return Ok(false);
    }
    let Who::Pick(mask) = who(cx, f, seat) else {
        return Ok(false);
    };
    if v >= 8 || mask >> v & 1 == 0 {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + CURSOR, 1, u64::from(v) + 1)?;
    // The kickers were announced before the modes: do not ask them again.
    cx.set(at + PART, 1, 1).map(|()| true)
}
