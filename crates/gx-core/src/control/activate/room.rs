//! `gx-core::control::activate::room`: the room the undo buffer keeps for the rest of
//! a payment (CR 601.2g, 605.3a, 734.1; 01 "Failure modes", 05 "Dead ends"; #6666).
//!
//! A mana ability with neither `{T}` nor a limit can be activated again and again in one
//! payment, and each time writes records under the cast's undo mark. No rule ends that, so
//! the buffer would. While less than [`REST`] bytes are free, a payment lists every other
//! source and leaves these out: the payer can still pay, or take the cast back.
//!
//! The buffer holds [`MAX_MARKS`] undo marks, and a mana ability with parts of a cost besides mana
//! takes one until it has resolved. Announced one inside another (CR 602.2b, 605.3a) they could use up
//! all of them. So the last is for the one that is being paid for: one announced where only that is left
//! waits for its mana without a mark ([`late`]) and takes it then ([`mark`]).

use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use super::{FLAGS, MARK, flag};
use gx_prog::spell::{Ability, leg};
use gx_prog::spell_legs;
use gx_state::event::emit::open_mark_logged;
use gx_state::journal::{FullLog, Journal, MAX_MARKS, MarkOps};
use gx_state::mutant::limit::{self, Limit};
use gx_state::rng::ChanceSource;

/// Record bytes kept free for the rest of a payment. Measured: the largest whole cast or
/// activation, from its undo mark to its commit, wrote under 5,632 bytes on the seeded
/// offer boards (`gx-bench`'s `offers --boards`, plain, `--taps`, `--herd` and `--hands`,
/// seeds 1 to 1,000, the ways the search finds). This is that largest payment about three times.
/// A rest that needs more still stops as a counted `Capacity::Undo` stall.
pub(super) const REST: usize = 16 * 1024;

/// Whether a window that makes its list now has less than [`REST`] left: one comparison
/// for each list. An answer asks nothing: its own first records may cross the line after
/// the list was made, and what was listed is answered.
#[inline(always)]
pub(super) fn short<G: GameStore>(g: &mut G) -> bool {
    g.regions().mb.free() < REST
}

/// Whether a window short of room leaves `ab` out, counted each time (`mutant::limit`):
/// nothing but mana bounds its uses. It has no `{T}`, and no leg but mana, a change of the
/// mana, a test that a use leaves as it was, or a note.
#[cold]
#[inline(never)]
pub(super) fn withholds(ab: &Ability<'_>) -> bool {
    let lasts = |k: u8| {
        [
            leg::FLEX_PIP,
            leg::X_MANA,
            leg::MANA_CHANGE,
            leg::LESS_BY_OWN_COST,
            leg::REQUIRES_CONTROL,
            leg::REQUIRES_SAME_NAME,
            leg::ADD_COUNTERS_SELF,
            spell_legs::MANA_COST_OF_SOURCE,
            spell_legs::REQUIRES_POWER_SUM,
            spell_legs::REQUIRES_POWERS,
            spell_legs::REQUIRES_YARD,
            spell_legs::RECORD_PAID,
        ]
        .contains(&k)
    };
    let only_mana = !ab.tap && ab.costs.iter().all(|l| lasts(l.kind));
    // Engine point (CR 601.2g): the listing keeps it, whatever room is left.
    let out = ab.mana && only_mana && !gx_state::mutant::on("window-lists-a-repeat-past-the-room");
    if out {
        limit::hit(Limit::UndoRoom);
    }
    out
}

/// Undo marks that the frames under way may hold together: one of the buffer's is left for the caller, a
/// search that opens its own on a list it was given and answers it by number, or a trial of a play not
/// begun yet (`control::real`). Without it such an answer would stop, or meet a shorter list.
const FRAMES_HOLD: usize = MAX_MARKS - 1;

/// Whether the frames under way hold `n` undo marks or more: a spell, an ability on the stack and a
/// declaration of attackers or blockers one each, and a mana ability with parts of a cost besides mana.
/// Marks of a caller are not counted, so a state has one answer, whoever asks.
fn frames_hold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
) -> bool {
    // No frame holds a mark that is not open.
    if cx.g.regions().mb.open_marks() < n {
        return false;
    }
    let (mut held, mut at) = (0, cx.top());
    while let Some(f) = at {
        held += usize::from(match f.kind {
            FrameKind::Cast | FrameKind::DeclareAttackers | FrameKind::DeclareBlockers => true,
            FrameKind::Activate => super::marked(cx, f),
            _ => false,
        });
        at = cx.frame(f.below);
    }
    held >= n
}

/// Whether a test that puts cards where they would go, under an undo mark of its own, has none
/// (`question::fall`): its answer is then not known.
pub(super) fn no_trial<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    frames_hold(cx, FRAMES_HOLD)
}

/// Whether a mana ability with parts of a cost that is announced now takes its undo mark only as those
/// are paid ([`mark`]): it would hold the last one while its own mana is made, and an ability that is
/// activated for that mana would have none (CR 602.2b, 605.3a). Nothing is written before that, so there
/// is nothing to take back; mana made for it stays, if it is given up (CR 734.1 lets the payer keep it).
pub(super) fn late<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    frames_hold(cx, FRAMES_HOLD - 1)
}

/// Takes the undo mark of the mana ability `ab` in frame `f` that was announced without one ([`late`]),
/// as the first part of its cost is paid.
#[inline]
pub(super) fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<(), StepError> {
    // The savepoint of a trial takes a step of a plan back.
    let has = flag::MARKED | flag::PLANNED;
    if !ab.mana || ab.costs.is_empty() || cx.read(usize::from(f.at) + FLAGS, 1) as u8 & has != 0 {
        return Ok(());
    }
    take(cx, f, ab)
}

/// [`mark`] of a frame that has none.
#[cold]
#[inline(never)]
fn take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    let flags = cx.read(at + FLAGS, 1) | u64::from(flag::MARKED);
    let h = open_mark_logged::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    let set = cx.set(at + MARK, 4, u64::from(h.0));
    if let Err(e) = set.and_then(|()| cx.set(at + FLAGS, 1, flags)) {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    let seat = cx.read(at + super::SEAT, 1) as u8;
    let b = cx.batch()?;
    super::stages::exhaust_tally(cx, (b, seat), ab)
}

/// Whether a payment leaves out `ab` for want of undo marks: none is free for it. The caller counts it
/// ([`left_out`]) where it would list `ab` otherwise.
#[inline]
pub(super) fn no_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
) -> bool {
    ab.mana && !ab.costs.is_empty() && frames_hold(cx, FRAMES_HOLD)
}

/// Counts one answer that a list leaves out for want of undo marks ([`no_mark`]; `mutant::limit`).
pub(in crate::control) fn left_out() {
    limit::hit(Limit::UndoRoom);
}

/// [`no_mark`] of an ability that is listed otherwise: it is counted.
pub(super) fn drops<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
) -> bool {
    let out = no_mark(cx, ab);
    if out {
        left_out();
    }
    out
}
