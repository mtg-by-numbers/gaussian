//! 608.2g: the `Cast` frame a resolving `CAST` op pushes, and the face that
//! cast takes (CR 709.3, 716.3, 712.8b).
//!
//! `CAST` names the face and mode itself when its card has one castable
//! option. With two or more it stops with [`cast_flag::ASK_FACE`] and the
//! mask of them; [`begin_cast`] keeps those whose targets can be chosen (CR
//! 601.2c), suspends the frame with that mask in `aux` (as
//! [`cast_flag::FACE_ASKED`]) and, when two or more are left, asks the
//! controller which with a `kind::OPTION` choice delivered into register 7.
//! The op's re-run then casts the picked one.
//!
//! Cost: cold; a normal card's cast never reaches the question.

use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::part::{Program, layout};

use super::suspend;
use crate::control::choose::{self, kind};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, cast};
use crate::exec::{Regs, cast_flag};

/// What the `Resolve` frame keeps across the suspension: its registers, the
/// op's index and the frame's `iter` and `aux` words.
pub(super) type Kept = (Regs, u16, [u64; 2]);

/// The register a face question delivers its pick into (the `MAY` one's).
const PICK_REG: u8 = 7;

/// The faces and modes a `CAST` during a resolution may cast the card in
/// slot `s` as: the table a cast from a hand uses (`cast::face_options`,
/// CR 709.3, 716.3, 712.8b) with "in a graveyard" from the card's zone; a
/// fused cast only from a hand (CR 702.102a). A card with one plain option
/// keeps the face it shows.
pub(crate) fn options_of(prog: &dyn Program, s: &Slot, n: usize) -> [Option<(u8, u8)>; 3] {
    let lay = prog.layout(s.card);
    let flags = if lay == layout::SPLIT {
        prog.split_flags(s.card)
    } else {
        0
    };
    // CR 118.9a, 702.103a: a cast during a resolution is not offered bestowed
    // (hold brief RS-702-103-followups).
    if lay == layout::BESTOW {
        return [Some((s.face, cast_as::NORMAL)), None, None];
    }
    let at = zone::kind(s.zone, n);
    match cast::face_options(lay, flags, at == ZoneKind::Graveyard) {
        [Some((0, cast_as::NORMAL)), None, None] => [Some((s.face, cast_as::NORMAL)), None, None],
        mut o => {
            for x in &mut o {
                if x.is_some_and(|(_, m)| m == cast_as::FUSED) && at != ZoneKind::Hand {
                    *x = None;
                }
            }
            o
        }
    }
}

/// 608.2g: pushes the `Cast` frame for a cast during resolution, of the face
/// and mode `(face, mode)` the op chose (CR 709.3, 716.3, 712.8b), or asks
/// which face first when the op says [`cast_flag::ASK_FACE`]. A request that
/// repeats the last past `CAST_REPEAT_LIMIT` in this transition is refused
/// with [`ExecError::CastRepeat`](crate::exec::ExecError::CastRepeat).
#[cold]
#[inline(never)]
pub(super) fn begin_cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, (regs, pc, kept)): (FrameRef, Kept),
    (ctl, card, flags): (u8, ObjRef, u16),
    (face, mode): (u8, u8),
) -> Result<Flow, StepError> {
    // 05 "Cast during resolution": an op asks once for a card. The same
    // request again and again, with no decision between, is an op that makes
    // no progress: an error, never a hang (`Ctx::cast_repeats`).
    let raw = card.to_u32();
    if cx.cast_repeats(pc, raw) {
        let e = crate::exec::ExecError::CastRepeat { pc, card: raw };
        return Err(crate::control::exec_error(e, pc));
    }
    let free = flags & cast_flag::FREE != 0;
    if flags & cast_flag::NEW_TARGETS == 0
        && flags & cast_flag::TRANSFORMED == 0
        && face == cast_flag::ASK_FACE
    {
        return ask_face(cx, (f, (regs, pc, kept)), (ctl, card, free), mode);
    }
    suspend(cx, f, &regs, pc, kept)?;
    if flags & cast_flag::SUSPEND != 0 {
        cast::suspend::begin_resolving(cx, ctl, (card, free), (face, mode))?;
    } else if flags & cast_flag::NEW_TARGETS != 0 {
        cast::begin_new_targets(cx, ctl, card)?;
    } else if flags & cast_flag::TRANSFORMED != 0 {
        cast::begin_resolving_transformed(cx, ctl, card, free)?;
    } else if flags & cast_flag::MADNESS != 0 {
        cast::begin_resolving_madness(cx, ctl, card, face, mode)?;
    } else {
        cast::begin_resolving_as(cx, ctl, card, free, face, mode)?;
    }
    Ok(Flow::Continue)
}

/// The face question (CR 709.3, 716.3, 712.8b, 601.2c): keeps the options of
/// `mask` that can be cast with their targets chosen, suspends the frame with
/// them in `aux` and, with two or more, asks `ctl` which; the op's re-run
/// casts the pick, the one left, or with none goes on to its next candidate.
fn ask_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, (mut regs, pc, [iter, _])): (FrameRef, Kept),
    (ctl, card, free): (u8, ObjRef, bool),
    mask: u8,
) -> Result<Flow, StepError> {
    let prog = cx.env.derive.prog;
    let n = cx.seats();
    let slot = cx.g.regions().slots.get(usize::from(card.slot)).copied();
    let mut left = 0u8;
    if let Some(s) = slot {
        for (i, opt) in options_of(prog, &s, n).into_iter().enumerate() {
            let Some((face, _)) = opt.filter(|_| mask & (1 << i) != 0) else {
                continue;
            };
            // CR 118.6a, 601.2c: as `begin_resolving_as` would refuse it.
            let Some(spell) = prog.spell(s.card, face) else {
                continue;
            };
            if (free || !prog.face(s.card, face).no_cost)
                && (gx_state::mutant::on("ask-face-skips-target-test")
                    || cast::candidates::targets_feasible(cx, &spell, card.slot, ctl)?)
            {
                left |= 1 << i;
            }
        }
    }
    if let Some(r) = regs.r.get_mut(usize::from(PICK_REG)) {
        *r = 0;
    }
    let aux = cast_flag::FACE_ASKED | u32::from(left);
    suspend(cx, f, &regs, pc, [iter, u64::from(aux)])?;
    if left.count_ones() >= 2 {
        let spec = choose::Spec {
            kind: kind::OPTION,
            seat: ctl,
            min: 1,
            max: 1,
            apnap: false,
            dest: f.at,
            reg: PICK_REG,
        };
        let at = choose::push(cx, &spec)?;
        choose::option::set_count(cx, at, left.count_ones() as u8)?;
    }
    Ok(Flow::Continue)
}
