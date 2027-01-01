//! `gx-core::control::cast::gift`: the gift an opponent is promised at CR
//! 601.2b, the gift-only targets it opens at 601.2c, and the facts it writes
//! for the gift's readers (CR 702.174a, 702.174b, 702.174j, 702.174k,
//! 702.174m; D-ARCH1).
//!
//! The promise is a per-object fact, not a frame byte: `Designate` of
//! `facts::id::GIFT` and `facts::id::REF_SEAT` on the stack object, under the
//! cast's undo mark, so a rolled-back cast takes both back with it and the
//! carry moves them to the battlefield (D-ARCH1). A target marked
//! `Target::gift_only` exists only when that bit is set.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Spell;
use gx_state::event::{EmitStore, Event, EventKind as K, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::costmods::taxed::whole::announced::optional;
use super::modes::Picked;
use super::{FLAGS, N_TGT, ask, flag};
use crate::legal::{Sink, class, code};

/// Outcome of answering a stage-1 gift decision.
pub(super) enum Answer {
    /// Stage 1 is not currently asking for a gift.
    NotGift,
    /// The caster promised no gift (chose 0).
    Declined,
    /// The caster promised the gift to a seat.
    Promised,
}

/// Whether stage 1 still has to ask the spell's gift (CR 601.2b): it has one
/// and the frame has not recorded the answer yet.
pub(super) fn asks<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16, flags: u8) -> bool {
    flags & flag::GIFT_ASKED == 0 && super::spell_of(g, prog, slot).is_some_and(|s| s.gift)
}

/// Whether the fact the gift was promised holds for stack object `o` (the
/// live word; a copy keeps it, CR 707.10, D-ARCH1).
pub(super) fn promised<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> bool {
    gx_state::facts::get(crate::facts::of(g, None, o.to_u32()), gx_state::facts::GIFT) != 0
}

/// Engine point (CR 702.174m): wrong, a declined gift keeps its gift-only
/// targets. Debug builds only.
#[cold]
fn keeps_target() -> bool {
    gx_state::mutant::on("declined-gift-keeps-target")
}

/// The first target that is gift-only, or the spell's target count: where a
/// declined gift's target list ends (`Propose` writes the whole list first).
pub(super) fn target_count(spell: &Spell<'_>, promised: bool) -> usize {
    let n = spell.targets.len().min(8);
    if promised || keeps_target() {
        return n;
    }
    spell.targets.iter().position(|t| t.gift_only).unwrap_or(n)
}

/// A target list where every gift-only target comes after every other one
/// (the resolution's `targets_of` reads a gift-only target by its index); a
/// spell that breaks this is a program error (CR 601.2c).
pub(super) fn check_order(spell: &Spell<'_>) -> Result<(), StepError> {
    let mut gift_only = false;
    for t in spell.targets.iter().take(8) {
        if t.gift_only {
            gift_only = true;
        } else if gift_only {
            return Err(StepError::OutOfRange);
        }
    }
    Ok(())
}

/// Drops the gift-only targets of `p` when the gift was not promised
/// (CR 702.174m). One bool test for a spell without gift, so the hot target
/// stage pays nothing on nearly every cast.
#[inline]
pub(super) fn restrict<G: EmitStore + ?Sized>(
    g: &mut G,
    spell: &Spell<'_>,
    o: ObjRef,
    p: Picked,
) -> Picked {
    if !spell.gift {
        return p;
    }
    restrict_gift(g, spell, o, p)
}

#[inline(never)]
fn restrict_gift<G: EmitStore + ?Sized>(
    g: &mut G,
    spell: &Spell<'_>,
    o: ObjRef,
    p: Picked,
) -> Picked {
    if promised(g, o) || keeps_target() {
        return p;
    }
    let mut mask = 0u8;
    for (i, t) in spell.targets.iter().take(8).enumerate() {
        if t.gift_only {
            mask |= 1 << i;
        }
    }
    p.without(mask)
}

/// Advances stage `ANNOUNCE` to the gift decision (CR 601.2b): after the
/// kickers, before modes and X. `Some(ask)` when it posed one.
#[inline(never)]
pub(super) fn advance<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<Option<Flow>, StepError> {
    if !spell.gift || cx.read(f.at as usize + FLAGS, 1) as u8 & flag::GIFT_ASKED != 0 {
        return Ok(None);
    }
    Ok(Some(ask(seat)))
}

/// Whether the spell cannot go on without a promise, and can with one (CR 702.174m, 601.2c, 734.1):
/// a target only for the declined gift has no legal candidate, or none that can be paid for, or only
/// a target of the promise makes the spell cheap enough. One test for a spell without such a target.
/// When neither way goes on both are offered, as before a decision whose every answer is refused
/// (`costmods::taxed::whole::announced`).
fn must_promise<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (o, spell): (ObjRef, &Spell<'_>),
) -> Result<bool, StepError> {
    if !spell.targets.iter().any(|t| t.unkicked_only || t.gift_only)
        || gx_state::mutant::on("declined-gift-dead-end-unchecked")
    {
        return Ok(false);
    }
    let declined = super::announce::kick_dead_end(cx, spell, o, seat, false)?
        || optional::gift(cx, f, (o, spell), false)?
        || only_promised_pays(cx, f, seat, (o, spell))?;
    Ok(declined && !stranded(cx, f, seat, (o, spell))?)
}

/// Whether the cost can be paid with what the targets of the promise take off, and not without them
/// (CR 601.2b, 601.2f, 601.2h).
fn only_promised_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (o, spell): (ObjRef, &Spell<'_>),
) -> Result<bool, StepError> {
    if !cx.env.has_cost_mods || gx_state::mutant::on("promised-target-reduction-not-announced") {
        return Ok(false);
    }
    let mut pays = |promised| {
        let price = super::kick::Pay::build(cx, f, seat, spell, (o, promised))?;
        price.map_or(Ok(true), |p| p.pays_total(cx, seat, [0; 8]))
    };
    Ok(!pays(false)? && pays(true)?)
}

/// Whether a promise leads to a target stage with nothing to choose or to pay for.
fn stranded<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (o, spell): (ObjRef, &Spell<'_>),
) -> Result<bool, StepError> {
    Ok(super::announce::gift_dead_end(cx, spell, o, seat)?
        || optional::gift(cx, f, (o, spell), true)?)
}

/// Lists the gift options (CR 601.2b, 702.174m, 601.2c, 734.1): `CHOOSE 0`
/// (no promise) unless [`must_promise`], then — unless a required gift-only target has no legal
/// candidate — each opponent of the caster still in the game as
/// `CHOOSE seat + 1`, in turn order from the caster. Returns `true` when stage
/// 1 is asking the gift.
#[inline(never)]
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    spell: &Spell<'_>,
    o: ObjRef,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    if !spell.gift || cx.read(f.at as usize + FLAGS, 1) as u8 & flag::GIFT_ASKED != 0 {
        return Ok(false);
    }
    if !must_promise(cx, f, seat, (o, spell))? && !sink.push(code(class::CHOOSE, 0)) {
        return Ok(true);
    }
    // 702.174m, 601.2c, 734.1, F24: no promise leads to a gift-only target
    // with no legal candidate.
    if stranded(cx, f, seat, (o, spell))? {
        return Ok(true);
    }
    let n = cx.seats().min(8);
    let live = cx.live_mask();
    for k in 1..n {
        let s = (usize::from(seat) + k) % n;
        if live & (1 << s) != 0 && !sink.push(code(class::CHOOSE, s as u32 + 1)) {
            return Ok(true);
        }
    }
    Ok(true)
}

/// Validates and records the caster's answer to a pending gift decision
/// (CR 601.2b): `0` promises nothing; `seat + 1` writes `Designate` of
/// `GIFT` and `REF_SEAT` on the stack object, in one batch under the cast's
/// mark (D-ARCH1). The frame's `GIFT_ASKED` flag is set either way.
#[inline(never)]
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    spell: &Spell<'_>,
    o: ObjRef,
    v: u32,
) -> Result<Answer, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if !spell.gift || fl & flag::GIFT_ASKED != 0 {
        return Ok(Answer::NotGift);
    }
    if v == 0 {
        if must_promise(cx, f, seat, (o, spell))? {
            return Err(StepError::OutOfRange);
        }
        cx.set(at + FLAGS, 1, u64::from(fl | flag::GIFT_ASKED))?;
        cx.set(at + N_TGT, 1, target_count(spell, false) as u64)?;
        return Ok(Answer::Declined);
    }
    let Ok(s) = u8::try_from(v - 1) else {
        return Err(StepError::OutOfRange);
    };
    let n = cx.seats().min(8);
    if usize::from(s) >= n
        || s == seat
        || (cx.live_mask() >> s) & 1 == 0
        || stranded(cx, f, seat, (o, spell))?
    {
        return Err(StepError::OutOfRange);
    }
    // Engine point (CR 702.174a): the gift goes to the first opponent in turn
    // order, not to the opponent the caster chose.
    let s = if gx_state::mutant::on("gift-to-first-opponent") {
        (0..n as u8)
            .find(|&x| x != seat && (cx.live_mask() >> x) & 1 != 0)
            .unwrap_or(s)
    } else {
        s
    };
    cx.set(at + FLAGS, 1, u64::from(fl | flag::GIFT_ASKED))?;
    let bt = cx.batch()?;
    let gift = Event::new(K::Designate, bt)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(designation::GIFT));
    cx.emit_with(&gift, &[])?;
    let ref_seat = Event::new(K::Designate, bt)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(designation::REF_SEAT) | (u32::from(s) + 1) << 8);
    cx.emit_with(&ref_seat, &[])?;
    cx.set(at + N_TGT, 1, target_count(spell, true) as u64)?;
    Ok(Answer::Promised)
}
