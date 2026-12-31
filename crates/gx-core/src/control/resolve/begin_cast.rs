//! 608.2g: the `Cast` frame a resolving `CAST` op pushes, and the face that
//! cast takes (CR 709.3, 716.3, 712.8b).
//!
//! `CAST` names the face and mode itself when its card has one castable
//! option. With two or more it stops with [`cast_flag::ASK_FACE`] and the
//! mask of them; [`begin_cast`] keeps those whose targets can be chosen (CR
//! 601.2c), suspends the frame with that mask in `aux` (as
//! [`cast_flag::FACE_ASKED`]) and, when two or more are left, asks the
//! controller which with a `kind::OPTION` choice delivered into register 7.
//! The op's re-run then casts the picked one. `HIDDEN` asks the same way with
//! [`cast_flag::PLAY`], which keeps a land face too while a land can be played.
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
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, cast, land};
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
    // CR 118.9a, 702.103a: a cast during a resolution is not offered bestowed (or 702.140a: mutating)
    // (hold brief RS-702-103-followups).
    if layout::own_cost(lay) {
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
    let stack = zone::stack(cx.layout_seats());
    let new_targets = flags == cast_flag::NEW_TARGETS
        && cx
            .g
            .regions()
            .slots
            .get(usize::from(card.slot))
            .is_some_and(|s| s.zone == stack);
    if !new_targets && face == cast_flag::CHECK_MAY {
        return check_may(cx, (f, (regs, pc, kept)), (ctl, card, flags), mode);
    }
    if !new_targets && flags & cast_flag::TRANSFORMED == 0 && face == cast_flag::ASK_FACE {
        return ask_face(cx, (f, (regs, pc, kept)), (ctl, card, flags), mode);
    }
    let exiles = u64::from(cast_flag::EXILES) * u64::from(flags & cast_flag::INTO_EXILE != 0);
    suspend(cx, f, &regs, pc, [kept[0], kept[1] | exiles])?;
    if flags & cast_flag::SUSPEND != 0 {
        cast::suspend::begin_resolving(cx, ctl, (card, free), (face, mode))?;
    } else if new_targets {
        // CR 707.10c, 112.2: for a copy (`mode` 1, `exec::faces`) its
        // controller chooses, who need not be the player whose ability
        // resolves; a changed target (CR 115.7a) is the resolving player's.
        let by = if mode == 1 {
            // Its `face` says how far the seat of the original's controller is from the copy's.
            cast::places::reseat(cx, card, usize::from(face))?;
            cx.g.regions()
                .slots
                .get(usize::from(card.slot))
                .map_or(ctl, |s| s.controller())
        } else {
            ctl
        };
        if mode == cast_flag::MUST_CHANGE {
            cast::begin_must_change(cx, by, card)?;
        } else {
            cast::begin_new_targets(cx, by, card)?;
        }
    } else if flags & cast_flag::TRANSFORMED != 0 {
        cast::begin_resolving_transformed(cx, ctl, card, free)?;
    } else if flags & cast_flag::MADNESS != 0 {
        cast::begin_resolving_madness(cx, ctl, card, face, mode)?;
    } else {
        let any_type = !free
            && flags & cast_flag::ANY_TYPE != 0
            && !gx_state::mutant::on("cast-any-type-dropped");
        cast::begin_resolving_as(cx, ctl, card, (free, any_type), face, mode)?;
    }
    Ok(Flow::Continue)
}

/// Filters `mask` over `card`'s options via [`cast::face_payable`] (CR 601.2,
/// 608.2g), with [`cast_flag::PLAY`] a land face via [`land::play_left`] (CR
/// 305.2, 712.9); `skip_payable` preserves `ask-face-skips-target-test`'s mutant path.
pub(crate) fn filter_options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (ctl, card, flags): (u8, ObjRef, u16),
    mask: u8,
    skip_payable: bool,
) -> Result<u8, StepError> {
    if flags & cast_flag::TRANSFORMED != 0 {
        let ok =
            mask & 1 != 0 && cast::face_payable(cx, ctl, card, flags, (1, cast_as::TRANSFORMED))?;
        return Ok(u8::from(ok));
    }
    let (prog, n, free) = (cx.env.derive.prog, cx.seats(), flags & cast_flag::FREE != 0);
    let Some(s) = cx.g.regions().slots.get(usize::from(card.slot)).copied() else {
        return Ok(0);
    };
    let mut left = 0u8;
    for (i, opt) in options_of(prog, &s, n).into_iter().enumerate() {
        let Some((face, mode)) = opt.filter(|_| mask & (1 << i) != 0) else {
            continue;
        };
        let ok = if skip_payable {
            prog.spell(s.card, face).is_some() && (free || !prog.face(s.card, face).no_cost)
        } else if flags & cast_flag::PLAY != 0 && prog.face(s.card, face).types & land::LAND != 0 {
            land::play_left(cx, ctl)?
        } else {
            cast::face_payable(cx, ctl, card, flags, (face, mode))?
        };
        if ok {
            left |= 1 << i;
        }
    }
    Ok(left)
}

/// Whether `card` has at least one face castable under `flags` and mana-value
/// cap `cap` (`0xFFFF` none) that `seat` can legally and affordably cast now
/// (CR 601.2, 608.2g). Used by `exec::choice::set_resolve` so `CAST` with
/// `ONE | MAY` never offers a card whose cast cannot begin. With `row` the cost of that permission is paid
/// rather than the mana cost (CR 118.9).
pub(crate) fn any_playable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    flags: u16,
    (cap, row): (u32, Option<u16>),
) -> Result<bool, StepError> {
    let mask = if flags & cast_flag::TRANSFORMED != 0 {
        1
    } else {
        let (prog, n) = (cx.env.derive.prog, cx.seats());
        let Some(s) = cx.g.regions().slots.get(usize::from(card.slot)).copied() else {
            return Ok(false);
        };
        let mut m = 0u8;
        for (i, opt) in options_of(prog, &s, n).into_iter().enumerate() {
            let Some((face, _)) = opt else { continue };
            // CR 305.2, 305.3: a card to play may be a land, whose land play `filter_options` asks for.
            let land =
                flags & cast_flag::PLAY != 0 && prog.face(s.card, face).types & land::LAND != 0;
            if prog.spell(s.card, face).is_none() && !land {
                continue;
            }
            // CR 601.3e, 715.3a: the type asked for is that of the face being cast.
            if !crate::exec::face_fits(flags, prog.face(s.card, face).types) {
                continue;
            }
            if cap == 0xFFFF || crate::exec::face_value(prog, s.card, face) <= cap {
                m |= 1 << i;
            }
        }
        m
    };
    cx.env.cost_for = row.map(|r| (card.slot, crate::control::cast::RecAt::of_permit(r)));
    let left = filter_options(cx, (seat, card, flags), mask, false);
    cx.env.cost_for = None;
    Ok(left? != 0)
}

/// Suspends `f` after zeroing `PICK_REG` and writing `aux` (CR 608.2g).
fn suspend_pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, (mut regs, pc, [iter, _])): (FrameRef, Kept),
    aux: u32,
) -> Result<(), StepError> {
    if let Some(r) = regs.r.get_mut(usize::from(PICK_REG)) {
        *r = 0;
    }
    suspend(cx, f, &regs, pc, [iter, u64::from(aux)])?;
    Ok(())
}

/// The `MAY` gate (CR 608.2g, 601.2, 702.35a): poses `YES`/`NO` only when at
/// least one option in `mask` is legally and affordably playable.
fn check_may<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    kept: (FrameRef, Kept),
    (ctl, card, flags): (u8, ObjRef, u16),
    mask: u8,
) -> Result<Flow, StepError> {
    let f = kept.0;
    let left = filter_options(cx, (ctl, card, flags), mask, false)?;
    suspend_pick(cx, kept, cast_flag::MAY_DONE | u32::from(left))?;
    if left != 0 {
        let spec = choose::Spec {
            kind: kind::FLOW,
            seat: ctl,
            min: 1,
            max: 1,
            apnap: false,
            dest: f.at,
            reg: PICK_REG,
        };
        choose::push(cx, &spec)?;
    }
    Ok(Flow::Continue)
}

/// The face question (CR 709.3, 716.3, 712.8b, 601.2c): keeps playable options
/// of `mask`, suspends with them in `aux` and, with two or more, asks `ctl`.
fn ask_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    kept: (FrameRef, Kept),
    (ctl, card, flags): (u8, ObjRef, u16),
    mask: u8,
) -> Result<Flow, StepError> {
    let f = kept.0;
    let skip = gx_state::mutant::on("ask-face-skips-target-test");
    let left = filter_options(cx, (ctl, card, flags), mask, skip)?;
    suspend_pick(cx, kept, cast_flag::FACE_ASKED | u32::from(left))?;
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
