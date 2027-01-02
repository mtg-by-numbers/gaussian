//! `gx-core::control::cast::announce`: the mode, X and share decisions
//! (CR 601.2b, 601.2d).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::{FlexPip, GENERIC};

use super::candidates::feasible::x;
use super::costmods::by_x::{self, ByX, XTop};
use super::costmods::taxed::whole::announced;
use super::*;
use crate::control::question::packed::{Of, Price};
use crate::control::question::{ask, choice};
use gx_state::event::emit::{MODE_TAG, TAG_BITS};

/// How many of `spell`'s targets a spell cast with `kicks` has (CR 702.33g,
/// 601.2c): all of them when it was kicked, else those before the first
/// kicked-only one. A spell with no kicked-only target pays one test.
#[inline]
pub(super) fn has_kick_targets(s: &Spell<'_>) -> bool {
    s.targets.last().is_some_and(|t| {
        t.kicked_only
            || t.unkicked_only
            || (t.gift_only && s.targets.iter().any(|t| t.unkicked_only))
    })
}

/// Whether the optional extra that spell `o` offers was chosen: a kick (CR 702.33d), or the promise
/// of its gift (CR 702.174a). No card offers both with targets of its own (`gx-compile` refuses it).
#[inline]
pub(super) fn extra<G: EmitStore + ?Sized>(g: &mut G, spell: &Spell<'_>, o: ObjRef) -> bool {
    gx_prog::casting::kick::total(kicks_of(g, o)) != 0
        || (spell.gift
            && gift::promised(g, o)
            && !gx_state::mutant::on("promised-gift-keeps-declined-target"))
}

#[inline]
pub(super) fn has_unkicked_only(spell: &Spell<'_>) -> bool {
    has_kick_targets(spell) && spell.targets.iter().take(8).any(|t| t.unkicked_only)
}

#[inline]
pub(super) fn targets_for(spell: &Spell<'_>, kicks: u16) -> usize {
    let n = spell.targets.len().min(8);
    if !has_kick_targets(spell) {
        return n;
    }
    let k = gx_prog::casting::kick::total(kicks) != 0;
    let drop = |t: &gx_prog::spell::Target| (k && t.unkicked_only) || (!k && t.kicked_only);
    if !spell.targets.last().is_some_and(drop) {
        return n;
    }
    spell.targets.iter().position(drop).unwrap_or(n)
}

/// The targets of `spell`, cast as stack object `o`, that it announces (CR 702.33g, 702.174m):
/// every one when it was kicked or its gift promised, else those before the first that is only for
/// that. Two tests for a spell with no such target.
pub(super) fn active_targets<'a, G: EmitStore + ?Sized>(
    g: &mut G,
    spell: &Spell<'a>,
    o: ObjRef,
) -> &'a [gx_prog::spell::Target] {
    if !has_kick_targets(spell) && !spell.gift {
        return spell.targets;
    }
    active_kicked(g, spell, o)
}

#[inline(never)]
fn active_kicked<'a, G: EmitStore + ?Sized>(
    g: &mut G,
    spell: &Spell<'a>,
    o: ObjRef,
) -> &'a [gx_prog::spell::Target] {
    let mut n = targets_for(spell, kicks_of(g, o));
    // Engine point (CR 601.2c, 702.174m, wrong): a declined gift's target is still to come.
    if spell.gift && !gx_state::mutant::on("declined-gift-target-still-to-come") {
        n = n.min(gift::target_count(spell, gift::promised(g, o)));
    }
    if gx_state::mutant::on("unkicked-lookahead-reads-kicked-target") {
        return spell.targets;
    }
    spell.targets.get(..n).unwrap_or(spell.targets)
}

/// A target list in which every gift-only target (CR 702.174m) and every
/// kicked-only one (702.33g) comes after every other target: both are read by
/// index, so a spell that breaks this is a program error (CR 601.2c).
pub(super) fn check_order(spell: &Spell<'_>) -> Result<(), StepError> {
    let flagged = |t: &gx_prog::spell::Target| t.gift_only || t.kicked_only || t.unkicked_only;
    if !spell.gift && !spell.targets.iter().any(flagged) {
        return Ok(());
    }
    gift::check_order(spell)?;
    let (mut unkicked, mut kicked, mut gift) = (false, false, false);
    for t in spell.targets.iter().take(8) {
        if (t.kicked_only && t.unkicked_only)
            || (kicked && !t.kicked_only)
            || (unkicked && !t.unkicked_only && !t.kicked_only && !t.gift_only)
        {
            return Err(StepError::OutOfRange);
        }
        kicked |= t.kicked_only;
        unkicked |= t.unkicked_only;
        gift |= t.gift_only;
    }
    // The targets of a declined gift end with a promised one, which `gift::target_count` cuts off.
    if (gift && kicked)
        || (spell.gift && unkicked && !spell.targets.last().is_some_and(|t| t.gift_only))
    {
        return Err(StepError::OutOfRange);
    }
    Ok(())
}

/// Stack object `o`'s kick flags (CR 702.33d, 707.10: a copy carries them).
pub(super) fn kicks_of<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> u16 {
    g.regions()
        .slots
        .get(usize::from(o.slot))
        .map_or(0, crate::act::lki::slot_kicks)
}

/// Drops the kicked-only targets of `p` when stack object `o` was not kicked, and those for a spell
/// without its optional extra when it was, or its gift was promised (CR 702.33g, 702.174m). One test for a spell without one.
#[inline]
pub(crate) fn restrict_kicked<G: EmitStore + ?Sized>(
    g: &mut G,
    spell: &Spell<'_>,
    o: ObjRef,
    p: modes::Picked,
) -> modes::Picked {
    if !has_kick_targets(spell) {
        return p;
    }
    restrict_unkicked(g, spell, o, p)
}

#[inline(never)]
fn restrict_unkicked<G: EmitStore + ?Sized>(
    g: &mut G,
    spell: &Spell<'_>,
    o: ObjRef,
    p: modes::Picked,
) -> modes::Picked {
    p.without(unkicked_mask(g, spell, o))
}

/// The target indices gated off by [`extra`] on stack object `o` (CR 702.33g, 702.174m):
/// those registers hold no target, so resolution marks them dead (608.2b).
pub fn unkicked_mask<G: EmitStore + ?Sized>(g: &mut G, spell: &Spell<'_>, o: ObjRef) -> u8 {
    if !has_kick_targets(spell) {
        return 0;
    }
    let kicked = extra(g, spell, o);
    if !kicked && gx_state::mutant::on("unkicked-announces-kicked-target") {
        return 0;
    }
    let mut mask = 0u8;
    for (i, t) in spell.targets.iter().take(8).enumerate() {
        mask |= u8::from((kicked && t.unkicked_only) || (!kicked && t.kicked_only)) << i;
    }
    mask
}

#[inline]
pub(super) fn lookahead<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    spell: &Spell<'_>,
    o: ObjRef,
    i: usize,
) -> bool {
    if !has_kick_targets(spell) {
        return origin::inactive_alt_mask(g, prog, o) == 0;
    }
    let k = gx_prog::casting::kick::total(kicks_of(g, o));
    let in_slice = ((1u16 << targets_for(spell, k)) - 1) as u8;
    let m = (origin::inactive_alt_mask(g, prog, o) | unkicked_mask(g, spell, o)) & in_slice;
    u16::from(m) >> (i + 1).min(8) == 0
}

/// Whether choosing `kicked` would lead to a required target with no candidate (F24). Not `kicked`:
/// also a gift declined (CR 702.174m).
pub(super) fn kick_dead_end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    o: ObjRef,
    seat: u8,
    kicked: bool,
) -> Result<bool, StepError> {
    // Engine point (wrong, CR 601.2c, 700.2a): the cost is offered whatever targets and modes there are.
    if kicked && gx_state::mutant::on("kick-dead-end-unchecked") {
        return Ok(false);
    }
    if spell.modes != 0 && super::modes::several::kick_dead_end(cx, spell, (o, seat), kicked)? {
        return Ok(true);
    }
    if !has_kick_targets(spell)
        || kicked && !spell.targets.last().is_some_and(|t| t.kicked_only)
        || (!kicked && !has_unkicked_only(spell))
    {
        return Ok(false);
    }
    let up_to = cx.env.derive.prog.up_to_targets(spell.routine);
    for (i, t) in spell.targets.iter().take(8).enumerate() {
        let on = (kicked && t.kicked_only) || (!kicked && t.unkicked_only);
        if on
            && !candidates::upto::optional(up_to, i)
            && dead_end(cx, spell.targets, i, o.slot, seat)?
        {
            return Ok(true);
        }
    }
    if spell.targets.len() > 1 && candidates::upto::has_required_distinct(up_to) {
        use candidates::feasible::joint;
        let sk = joint::inactive_mask(spell.targets, kicked, 0);
        let rg = 0..spell.targets.len().min(8);
        return Ok(!joint::distinct_words(
            cx,
            spell.targets,
            rg,
            up_to,
            sk,
            o.slot,
            (seat, 0),
        )?);
    }
    Ok(false)
}

/// Whether promising a gift would lead to a target stage with nothing to
/// choose (CR 702.174m, 601.2c, 734.1; F24): some required (`!up_to`)
/// gift-only target of `spell` has no legal candidate. A spell with no
/// gift-only target pays one test. A gift-only target whose filter reads X
/// or the promised opponent (`EVENT_PLAYER`, written by the promise itself) is left offered here.
pub(super) fn gift_dead_end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    o: ObjRef,
    seat: u8,
) -> Result<bool, StepError> {
    if !spell.targets.last().is_some_and(|t| t.gift_only) {
        return Ok(false);
    }
    if gx_state::mutant::on("gift-dead-end-unchecked") {
        return Ok(false);
    }
    gift_dead_end_slow(cx, spell, o.slot, seat)
}

#[inline(never)]
fn gift_dead_end_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    use gx_prog::filter::needs;
    let up_to = cx.env.derive.prog.up_to_targets(spell.routine);
    let mut skip = 0u8;
    for (i, t) in spell.targets.iter().take(8).enumerate() {
        if !t.gift_only || candidates::upto::optional(up_to, i) {
            continue;
        }
        if t.filter.needs & (needs::X | needs::EVENT_PLAYER) != 0 {
            skip |= 1 << i;
            continue;
        }
        if dead_end(cx, spell.targets, i, slot, seat)? {
            return Ok(true);
        }
    }
    if spell.targets.len() > 1 && candidates::upto::has_required_distinct(up_to) {
        let sk = candidates::feasible::joint::inactive_mask(spell.targets, true, skip);
        if !candidates::feasible::joint::distinct_words(
            cx,
            spell.targets,
            0..spell.targets.len().min(8),
            up_to,
            sk,
            slot,
            (seat, 0),
        )? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[inline(never)]
fn dead_end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[gx_prog::spell::Target],
    k: usize,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    let Some(t) = specs.get(k) else {
        return Ok(false);
    };
    // CR 601.2c: a spec that reads an earlier target ("another target ...") has
    // a candidate only for some choice of the targets it reads, which
    // `first_candidate` does not search; the cast's own listing asks the same.
    if gx_state::mutant::on("kick-dead-end-reads-no-targets") {
        return Ok(candidates::first_candidate(cx, t, slot, (seat, 0))?.is_none());
    }
    Ok(!candidates::feasible::joint::has_candidate(
        cx,
        specs,
        k,
        (slot, (seat, 0)),
    )?)
}

/// Stage 1 and stage 3's lists: a mode index, a value of X (0 to
/// [`x_max`]), or a share, as `CHOOSE` codes in ascending order. Out of line:
/// a priority listing inlines `cast::enumerate`, and this is a rare stage.
#[inline(never)]
pub(super) fn announce_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let Some((mut spell, o)) = frame_spell(cx, prog, f) else {
        return Ok(());
    };
    super::origin::own_x(cx.g, prog, o.slot, &mut spell);
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let (lo, hi) = if f.pc == stage::DIVIDE {
        let i = cx.read(at + CURSOR, 1) as usize;
        let total = divide::total(cx, (&spell, false), (o, seat), Some(at))?;
        let (lo, hi) = share_bounds(cx.g, prog, o, &spell, (i, total));
        (u32::from(lo), u32::from(hi))
    } else {
        // CR 601.2b, 118.9: the alternative cost is asked before kickers.
        if origin::alt_list(cx, f, o, sink) || required_cost::list(cx, f, (o, seat), &spell, sink)?
        {
            return Ok(());
        }
        if kick::list(cx, f, seat, &spell, o, sink)? {
            return Ok(());
        }
        if gift::list(cx, f, seat, &spell, o, sink)? {
            return Ok(());
        }
        let alt = cx.read(at + FLAGS, 1) as u8 & flag::ALT != 0;
        let lx = super::x_leg::announces_for(cx.g, prog, o.slot, alt);
        match announcing(&spell, cx.read(at + PART, 1) as u8, lx) {
            Some(Announce::Mode) => {
                // 700.2, 700.2d: a spell that chooses several modes.
                if let Some(pick) = modes::several::of(cx, prog, &spell, (o, seat))? {
                    return modes::several::list(cx, f, (&spell, o, seat), pick, sink);
                }
                return list_mode(cx, f, (&spell, o, seat), sink);
            }
            Some(Announce::X) => return list_x(cx, f, (&spell, o, seat, alt), sink),
            None => return flex::list(cx, f, seat, o, &spell, sink),
        }
    };
    for v in lo..=hi.min(lo + crate::legal::LIST as u32) {
        if !sink.push(code(class::CHOOSE, v)) {
            return Ok(());
        }
    }
    Ok(())
}

/// The X of `spell`, cast for an alternative cost if `alt`: only an X that can be paid and leaves
/// every target spec and X-reading cost leg a legal candidate; the rest would be reversed (CR
/// 601.2b, 601.2c, 734).
fn list_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, o, seat, alt): (&Spell<'_>, ObjRef, u8, bool),
    sink: &mut Sink,
) -> Result<(), StepError> {
    let top = x_top(cx, f, seat, (spell, o), None)?;
    if top.short != 0 && by_x::list(cx, (spell, o.slot, seat, alt), top, sink)? {
        return Ok(());
    }
    let mut hi = super::count::held_to_room(cx, spell, top.most);
    // CR 601.2c, 601.2f, 601.2h: nor more targets than the costs they add can be paid for.
    if cx.env.derive.prog.target_counts(spell.routine) >> 8 != 0 {
        hi = announced::most_x(cx, f, (o, spell), hi)?;
    }
    if !x::needs(cx, spell, o.slot, alt) || gx_state::mutant::on("announce-x-unfiltered") {
        let hi = announced::most_x(cx, f, (o, spell), hi)?;
        sink.push_range(code(class::CHOOSE, 0), u32::from(hi) + 1);
        return Ok(());
    }
    x::list(cx, spell, (o.slot, seat, 0), (hi, alt), sink)
}

/// Whether `v` is an X that [`list_x`] offers.
fn x_offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, o, seat, alt): (&Spell<'_>, ObjRef, u8, bool),
    v: u32,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let top = x_top(cx, f, seat, (spell, o), Some(v as u16))?;
    // CR 601.2b, 601.2c: not an X that leaves a target spec or leg empty.
    let has_leg =
        x::leg(cx.g, prog, o.slot).is_some() || (alt && x::alt_leg(cx.g, prog, o.slot).is_some());
    let allowed =
        (spell.x == 0 && !has_leg) || x::allows(cx, spell, (o.slot, seat, 0), v as u16, alt)?;
    if v > u32::from(top.most) || !allowed {
        return Ok(false);
    }
    // CR 601.2h: nor one that cannot be paid beside one that can.
    Ok(top.has(v as u16) || by_x::next(cx, (spell, o.slot, seat, alt), top, 0)?.is_none())
}

/// The modes of a spell that chooses one: only a mode whose targets can be chosen, and paid for,
/// is listed (CR 601.2b, 601.2c, 601.2h).
fn list_mode<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (spell, o, seat): (&Spell<'_>, ObjRef, u8),
    sink: &mut Sink,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let all = 0..u32::from(spell.modes).min(MAX_MODES);
    let mut paid = None;
    if announced::asks(cx, f, (o, spell)) {
        let mut can = 0;
        for v in all.clone() {
            can |= u32::from(modes::offered(cx, f, (prog, spell, o, seat), (0, v, 1))?) << v;
        }
        paid = Some(announced::modes(cx, f, (o, spell), (0, can), false)?);
    }
    for v in all {
        let can = match paid {
            Some(can) => can >> v & 1 != 0,
            None => modes::offered(cx, f, (prog, spell, o, seat), (0, v, 1))?,
        };
        if can && !sink.push(code(class::CHOOSE, v)) {
            break;
        }
    }
    Ok(())
}

/// Answers stage 1 or stage 3 (CR 601.2b, 601.2d): the mode word, X or a
/// share is written by `StackWord` under the cast's undo mark.
pub(super) fn announce_answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (mut spell, o) = frame_spell(cx, prog, f).ok_or(StepError::OutOfRange)?;
    super::origin::own_x(cx.g, prog, o.slot, &mut spell);
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    // CR 601.2b, 118.9: the alternative-cost answer is the frame's, not the
    // kicker's, when it is the question the stage posed first.
    if f.pc == stage::ANNOUNCE
        && (origin::alt_answer(cx, f, o, action)?
            || required_cost::answer(cx, f, (o, seat), &spell, action)?)
    {
        return Ok(());
    }
    let v = arg_of(action);
    if class_of(action) != class::CHOOSE {
        // 601.2b: `DONE` ends the choice of several modes.
        return match modes::several::of(cx, prog, &spell, (o, seat))? {
            Some(pick) => modes::several::done(cx, f, &spell, pick, action),
            None => Err(StepError::OutOfRange),
        };
    }
    let words = divide::words(cx.g, prog, &spell, o);
    let (pool, index, count, b) = if f.pc == stage::DIVIDE {
        let i = cx.read(at + CURSOR, 1) as usize;
        let total = divide::total(cx, (&spell, false), (o, seat), Some(at))?;
        let (lo, hi) = share_bounds(cx.g, prog, o, &spell, (i, total));
        if v < u32::from(lo) || v > u32::from(hi) {
            return Err(StepError::OutOfRange);
        }
        // Two shares a word: keep the other half (target i ^ 1).
        let (w, high) = stack_word::share_at(i);
        let other = u32::from(share_of(cx.g, o, i ^ 1));
        let word = if high {
            other | v << 16
        } else {
            v | other << 16
        };
        let next = match divide::next(cx.g, (prog, cx.env.has_casting), &spell, o, i + 1) {
            Some(next) => next,
            None => divide::end(cx.g, prog, &spell, o),
        };
        cx.set(at + CURSOR, 1, next as u64)?;
        (stack_word::CHOICES, w as u8, words, word)
    } else {
        let alt = cx.read(at + FLAGS, 1) as u8 & flag::ALT != 0;
        match kick::answer(cx, f, seat, &spell, o, v)? {
            kick::Answer::Declined => return Ok(()),
            kick::Answer::Paid(bits) => {
                // 702.33g: a kicked spell's kicked-only targets now exist.
                cx.set(at + N_TGT, 1, targets_for(&spell, bits) as u64)?;
                (stack_word::FLAGS, 0, 1, u32::from(bits))
            }
            kick::Answer::Entwined(word) => (stack_word::CHOICES, 0, words, word),
            kick::Answer::NotKick => match gift::answer(cx, f, seat, &spell, o, v)? {
                gift::Answer::NotGift => match announcing(
                    &spell,
                    cx.read(at + PART, 1) as u8,
                    super::x_leg::announces_for(cx.g, prog, o.slot, alt),
                ) {
                    Some(Announce::Mode) if modes::chooser::answer(cx, f, (prog, &spell), v)? => {
                        return Ok(());
                    }
                    Some(Announce::Mode)
                        if let Some(pick) = modes::several::of(cx, prog, &spell, (o, seat))? =>
                    {
                        let word = modes::several::choose(cx, f, (&spell, o, seat), pick, v)?;
                        (stack_word::CHOICES, 0, words, word)
                    }
                    Some(Announce::Mode)
                        if v < u32::from(spell.modes).min(MAX_MODES)
                            && modes::offered(cx, f, (prog, &spell, o, seat), (0, v, 1))? =>
                    {
                        cx.set(at + MODES, 4, 1u64 << v)?;
                        // CR 700.17: the chooser faces a dilemma.
                        let chooser = modes::chooser::seat_of(cx, f, (prog, &spell), seat);
                        crate::trigger::dilemma::record(cx, chooser)?;
                        cx.set(at + PART, 1, 2)?;
                        // 601.2c: the target stage starts at the mode's first target.
                        cx.set(at + CURSOR, 1, modes::start(prog, &spell, v) as u64)?;
                        (stack_word::CHOICES, 0, words, 1 << v)
                    }
                    Some(Announce::X) => {
                        if !x_offered(cx, f, (&spell, o, seat, alt), v)? {
                            return Err(StepError::OutOfRange);
                        }
                        let v = x_points(v);
                        cx.set(at + X_AT, 2, u64::from(v))?;
                        cx.set(at + PART, 1, 3)?;
                        (stack_word::X, 0, 1, v)
                    }
                    None => return flex::answer(cx, f, seat, o, action),
                    Some(Announce::Mode) => return Err(StepError::OutOfRange),
                },
                _ => return Ok(()),
            },
        }
    };
    let bt = cx.batch()?;
    let ev = Event::new(K::StackWord, bt)
        .with_a(o.to_u32())
        .with_b(b)
        .with_c(stack_word::c(pool, index, count));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Share `i` of stack object `o`'s divided amount, 0 when unwritten.
pub fn share_of<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, i: usize) -> u16 {
    let r = g.regions();
    let run = r
        .slots
        .get(o.slot as usize)
        .and_then(|s| stack_word::run(s.choice_at));
    let (w, hi) = stack_word::share_at(i);
    let word = run
        .filter(|&(_, n)| w < n)
        .and_then(|(first, _)| r.choices.get(first + w).copied())
        .unwrap_or(0);
    if hi { (word >> 16) as u16 } else { word as u16 }
}

/// The mode word of stack object `o` (CR 601.2b): bit m set for each
/// chosen mode m, 0 when it has no choice run (the run's word 0, 05). A
/// triggered ability's chosen mode is its [`MODE_TAG`] word, beside its
/// event-group word and any source-LKI snapshot (CR 603.3c, 700.2a,
/// D-ARCH1), so a mode chosen for an ability reads the same here. A fact of the cast
/// ([`stack_word::AS_CAST`]) reads as one of two modes, without its mark.
pub fn mode_of<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> u32 {
    let r = g.regions();
    let si = usize::from(o.slot);
    if r.slots.get(si).is_some_and(|s| s.stack_source != 0) {
        return gx_state::event::emit::ability_tag_word(r.slots, r.choices, si, MODE_TAG)
            .map_or(0, |w| w & TAG_BITS);
    }
    r.slots
        .get(si)
        .and_then(|s| stack_word::run(s.choice_at))
        .and_then(|(first, _)| r.choices.get(first).copied())
        .map_or(0, |w| w & !stack_word::AS_CAST)
}

/// The choice-pool words of `spell`'s run: the mode word, then two shares
/// a word; none when it neither has modes nor divides.
pub(in crate::control) fn choice_words(spell: &Spell<'_>) -> u8 {
    let n = if spell.divide > 0 {
        spell.targets.len().min(8)
    } else {
        0
    };
    if spell.modes > 0 || spell.divide > 0 {
        stack_word::run_words(n) as u8
    } else {
        0
    }
}

/// The bounds of target `i`'s share (CR 601.2d, 700.2c): at least 1, and at
/// most what is left after one for each chosen target still to come, so the
/// total comes out exact (05 "no dead end"); the last chosen target takes the
/// rest.
pub(in crate::control) fn share_bounds<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    o: ObjRef,
    spell: &Spell<'_>,
    (i, total): (usize, u16),
) -> (u16, u16) {
    // CR 601.2d: the picks of a run word take the shares a spell divides over one.
    let (given, rem) = divide::run_split(g, prog, spell, o, i).unwrap_or_else(|| {
        let n = spell.targets.len().min(8);
        let rg = modes::divided(g, prog, spell, o, prog.has_casting());
        let given = (0..i).filter(|&k| rg.has(k)).map(|k| share_of(g, o, k));
        (
            given.sum(),
            (i + 1..n).filter(|&k| rg.has(k)).count() as u16,
        )
    });
    let left = total.saturating_sub(given);
    let exact = spell.divide & gx_prog::spell::DIVIDE_AT_MOST == 0
        || gx_state::mutant::on("divide-at-most-forces-all");
    if rem == 0 && exact {
        (left, left)
    } else {
        (1, left.saturating_sub(rem))
    }
}

/// The commander tax the cast in frame `f` of stack object `o` pays (CR
/// 903.8): its owner's count for that commander when the cast began in the
/// command zone, else 0. A copy carries no marker (CR 903.3), so its tax is 0.
pub(super) fn command_tax<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> u8 {
    if cx.read(f.at as usize + FROM, 1) as u8 == crate::exec::zone_code::COMMAND {
        super::super::commander::tax(cx.g, o.slot)
    } else {
        0
    }
}

/// The largest X to offer: [`x_max`], or the least X that a rule against casting and the
/// targets leave (CR 601.3a) when that is more. The listing found that X payable by what
/// `x_max` cannot see yet: a reduction read from the target still to be chosen, or mana
/// that only a walk for one payment finds. `just`: the one X the caller asks about.
pub(super) fn x_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (spell, o): (&Spell<'_>, ObjRef),
    just: Option<u16>,
) -> Result<XTop, StepError> {
    let most = x_max(cx, f, seat, (spell, o), just)?;
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    let no_x = super::origin::pays_no_x(cx, f, o.slot, fl);
    if spell.x == 0 || no_x || !super::ban::bounds(cx, o.slot)? {
        return Ok(most);
    }
    let least = x::first(cx, spell, (o.slot, seat, 0), (false, false))?;
    Ok(most.with(least.map_or(0, u16::from)))
}

/// The X that a cast could be announced with, and what is asked about them.
#[derive(Clone, Copy)]
struct XAsked {
    /// The most that there can be at all.
    cap: u32,
    /// From this X on the total only rises ([`ByX`]).
    steady: u16,
    /// The only X asked about.
    one: Option<u16>,
    /// Whether a higher X than the count found could be paid, and whether one that it found could not.
    more: bool,
    less: bool,
    /// Whether X is paid in objects too.
    objects: bool,
}

/// `top`, what the count of the mana says, as the payment search has it: with each X up to the cap that can be
/// paid, and without each that cannot (CR 107.3a, 601.2b, 601.2g, 601.2h). The count gives a source to one cost only
/// where another way uses it better, and has mana from what the cost takes besides. `symbols`: those of the cost
/// that can be paid in more than one way. `total`: what the cast costs at an X with so much more in its cost.
/// Where the search has no answer the older judge's stands, asked at the total where that is all of the cost, and
/// then the count's. As it is when no X is left. `admit`: what may pay for `spell` at an X (CR 106.6, 202.3e), the
/// same from `steady` on.
#[cold]
#[inline(never)]
fn x_judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (who, spell, admit): ((FrameRef, u8), &Spell<'_>, impl Fn(u16) -> u128),
    (mut top, of): (XTop, XAsked),
    symbols: &[FlexPip],
    total: impl Fn(u16, &Pips) -> Option<crate::cost::WidePips>,
) -> XTop {
    let (f, seat) = who;
    let ask = |cx: &mut Ctx<'_, '_, J, L, G, C>, x| {
        // CR 107.4e, 107.4f, 601.2b: its symbols are announced after X, and may be paid any way.
        choice::some_way(symbols, &mut |more, life| {
            let price = Price {
                total: crate::cost::PipCost::as_pips(&total(x, more)?)?,
                life,
            };
            let value = u8::try_from(x).unwrap_or(u8::MAX);
            let said = by_x::with_x(cx, spell, value, |cx| {
                Ok(cx.supposing(f, x, |cx| choice::pays(cx, seat, Of::Window(f), price)))
            });
            said.ok().flatten()
        })
    };
    let price = |x| {
        let all = symbols.is_empty() && !of.objects;
        let t = all.then(|| total(x, &[0; 8])).flatten();
        t.and_then(|t| crate::cost::PipCost::as_pips(&t))
    };
    if of.more {
        top = x_more(cx, (who, &admit), (top, of), ask, price);
    }
    // Engine point (wrong): what the cost takes besides mana is counted as mana too.
    if !of.less || gx_state::mutant::one_of(&["x-paid-by-what-the-cost-takes"]) {
        return top;
    }
    x_less(cx, (who, &admit), (top, of.steady), ask, price)
}

/// `top` with each X above it that can be paid too. `ask`, `price` as [`x_judged`] has them.
fn x_more<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (who, admit): ((FrameRef, u8), &impl Fn(u16) -> u128),
    (mut top, of): (XTop, XAsked),
    ask: impl Fn(&mut Ctx<'_, '_, J, L, G, C>, u16) -> Option<bool>,
    price: impl Fn(u16) -> Option<Pips>,
) -> XTop {
    use gx_state::mutant;
    // The search would find what the second of these leaves unread.
    let blind =
        mutant::on("announced-x-not-searched") || mutant::one_of(&["target-tax-x-above-unread"]);
    let first = if top.short == 0 { top.most + 1 } else { 0 };
    let first = of.one.unwrap_or(first);
    let mut by = admit(first);
    let mut judge = ask::Announced::new(who, by, of.one.is_some());
    let cap = of.one.map_or(of.cap, |x| of.cap.min(x.into()));
    for x in (first..=u16::MAX).take_while(|&x| u32::from(x) <= cap) {
        if top.has(x) {
            continue;
        }
        if admit(x) != by {
            by = admit(x);
            judge = ask::Announced::new(who, by, of.one.is_some());
        }
        let said = if blind { None } else { ask(cx, x) };
        if said.unwrap_or_else(|| price(x).is_some_and(|t| judge.pays(cx, t))) {
            top = top.and(x);
        } else if x >= of.steady && x > top.most {
            break;
        }
    }
    top
}

/// `top` without each X that cannot be paid; from `steady` on the total only rises. `ask`, `price` as
/// [`x_judged`] has them.
fn x_less<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (who, admit): ((FrameRef, u8), &impl Fn(u16) -> u128),
    (top, steady): (XTop, u16),
    ask: impl Fn(&mut Ctx<'_, '_, J, L, G, C>, u16) -> Option<bool>,
    price: impl Fn(u16) -> Option<Pips>,
) -> XTop {
    let last = admit(steady);
    let judge = price(0).and_then(|t| ask::refuses(cx, who, (t, last)));
    let no = |cx: &mut Ctx<'_, '_, J, L, G, C>, x: u16| {
        if let Some(ok) = ask(cx, x) {
            return !ok;
        }
        let Some(t) = price(x) else {
            return false;
        };
        if admit(x) == last {
            return judge.as_ref().is_some_and(|no| no(t));
        }
        ask::refuses(cx, who, (t, admit(x))).is_some_and(|no| no(t))
    };
    let (mut lo, mut hi) = (steady, top.most.saturating_add(1));
    // Most often the highest stands.
    if lo < hi && !no(cx, top.most) {
        lo = hi;
    }
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        (lo, hi) = if no(cx, mid) {
            (lo, mid)
        } else {
            (mid + 1, hi)
        };
    }
    let mut out = top;
    out.most = top.most.min(lo.saturating_sub(1));
    for x in (0..steady.min(64)).filter(|&x| top.has(x) && no(cx, x)) {
        out.short |= 1 << x;
    }
    if lo != 0 && (0..=out.most).any(|x| out.has(x)) {
        out
    } else {
        top
    }
}

/// The largest X to offer where no `{X}` of a mana cost is paid; `None` where one is.
#[inline]
fn x_unpaid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    spell: &Spell<'_>,
    o: ObjRef,
) -> Option<XTop> {
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    // CR 107.3a, 119.4: an X paid in life goes up to the life the caster can lose. Beside mana it is
    // what both leave ([`x_judged`]).
    if spell.x == 0 && super::x_leg::announces(cx.g, cx.env.derive.prog, o.slot) {
        let prog = cx.env.derive.prog;
        let free = fl & flag::FREE != 0 && super::x_leg::mana(cx.g, prog, o.slot) == 0;
        let alone = free || !super::x_leg::takes(cx.g, prog, o.slot);
        return alone.then(|| super::x_leg::most(cx, o, seat).into());
    }
    // Cast without paying its mana cost: X is 0 (CR 107.3b, 118.9; F24).
    if fl & flag::FREE != 0 || super::origin::exile_permit::paid_two(cx.g, o.slot) {
        return Some(0.into());
    }
    // CR 107.3b, 118.9: another cost paid rather than the mana cost: the X of the mana cost is 0, in an
    // additional cost too, unless the alternative cost taken is one of the card's own that reads it.
    let prog = cx.env.derive.prog;
    if super::origin::pays_no_x(cx, f, o.slot, fl) {
        let own = fl & flag::ALT != 0 && x::alt_leg(cx.g, prog, o.slot).is_some();
        // Engine point (CR 107.3b): wrong, that X is announced all the same.
        if !own && !gx_state::mutant::on("given-cost-announces-x") {
            return Some(0.into());
        }
        let most = if super::x_leg::announces(cx.g, prog, o.slot) {
            super::x_leg::most(cx, o, seat)
        } else {
            u16::MAX
        };
        return Some(most.min(u8::MAX.into()).into());
    }
    None
}

/// The largest X that `seat` can pay in the cast of frame `f` ([`x_walked`]), with the creature it may tap
/// for a cast with harmonize (CR 702.180a). `just` as in [`x_top`].
pub(super) fn x_max<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: (&Spell<'_>, ObjRef),
    just: Option<u16>,
) -> Result<XTop, StepError> {
    let bare = x_walked(cx, f, seat, of, just)?;
    super::origin::harmonize::x_top(cx, f, bare, |cx| x_walked(cx, f, seat, of, just))
}

/// The most mana that `mods` can take off a total: reductions let X pass the mana the seat can make, for the
/// generic one and each coloured one (CR 118.7c) can remove a unit each. The search is the judge.
fn most_off((_, red, only): &by_x::Mods) -> u32 {
    let coloured = red.iter().take(5).chain(only.iter().take(5));
    let all = coloured.chain(red.get(GENERIC));
    all.fold(0, |a, &r| a.saturating_add(r.into()))
}

/// The highest X to walk with `units` of mana and the highest there can be at all, `per` generic mana for each beside
/// `generic` more. Where X is also paid in life or objects, it is no more than those.
fn x_bounds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
    (per, generic): (u32, u16),
    units: u32,
) -> (u16, u32) {
    // `0..=u16::MAX - 2` has `u16::MAX - 1` entries, fitting `Decision.count`.
    let mut cap = u32::from(u16::MAX - 2);
    if super::x_leg::announces(cx.g, cx.env.derive.prog, o.slot) {
        cap = cap.min(super::x_leg::most(cx, o, seat).into());
    }
    let Some(fits) = u32::from(u16::MAX - generic).checked_div(per) else {
        return (cap as u16, cap);
    };
    let cap = cap.min(fits);
    (units.min(cap) as u16, cap)
}

/// What the cast in frame `f` pays before its X, the tax and any change (CR 601.2f): nothing where it is cast without
/// paying its mana cost, and what flash asks for; `None` where there is no such cost.
fn x_base<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Option<Pips> {
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    let mut own = if fl & flag::FREE != 0 {
        [0; 8]
    } else {
        super::origin::base(cx, f, o, spell)?
    };
    super::flash_for::add(cx.g, cx.env.derive.prog, o.slot, fl, &mut own);
    Some(own)
}

/// The largest X `seat` can pay on top of `spell`'s total and the commander
/// tax (CR 107.3a, 601.2f, 903.8; 05 "X max"): payability is monotone in the
/// generic count, so a binary search over the units the pool and its mana
/// abilities could make. The total is the one stage `TOTAL` locks, with the
/// battlefield's cost increases and reductions at X = 0 (CR 118.7); a
/// seventeenth modifier is the same counted stall. `just` as in [`x_top`].
fn x_walked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (spell, o): (&Spell<'_>, ObjRef),
    just: Option<u16>,
) -> Result<XTop, StepError> {
    if let Some(top) = x_unpaid(cx, (f, seat), spell, o) {
        return Ok(top);
    }
    let tax = command_tax(cx, f, o);
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let mut cells = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    let mut met = super::super::activate::Met::new();
    super::super::activate::try_potential_met(cx, seat, &mut cells, &mut met, None)?;
    let admit = super::super::admit::admit(cx, f)?;
    let gen_only = super::convoke::frame_units(cx, f, seat, admit, &mut cells)?;
    // CR 601.2c, 601.2f: what a target takes off differs with X.
    let by_x = by_x::by_x(cx, (f, o), spell, false)?;
    let mods = match &by_x {
        Some(b) => b.top(),
        None => super::costmods::before_targets(cx, (f, o), spell, false)?,
    };
    // As stage `TOTAL` locks it (601.2f): X and the commander tax join the
    // base as generic before increases and reductions apply.
    let Some(own) = x_base(cx, f, o, spell) else {
        return Ok(0.into());
    };
    let generic = u16::from(own.get(GENERIC).copied().unwrap_or(0)) + u16::from(tax);
    let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    let kick_sum = kick::sum(cx.g, cx.env.derive.prog, o.slot, addl);
    let chosen = required_cost::pips(cx.g, cx.env.derive.prog, o.slot, addl);
    // 702.120a: the modes are announced before X, so their surcharge is known.
    let more = modes::surcharge(cx.g, cx.env.derive.prog, spell, o).unwrap_or([0; 8]);
    let flex_pay = flex::XPay::of(cx, f, seat, o)?;
    let units = cells.units().saturating_add(u32::from(gen_only));
    let more_adds = [kick_sum, more, chosen];
    // CR 107.3a: each `{X}` in the cost is paid, so X counts once per symbol. The same X is also paid in
    // life or objects, when the cost says so.
    let more_x = super::x_leg::mana(cx.g, cx.env.derive.prog, o.slot);
    let per = u32::from(spell.x) + u32::from(more_x);
    let objects = super::x_leg::takes(cx.g, cx.env.derive.prog, o.slot);
    let with = |x: u16| {
        let g = u16::try_from(u32::from(generic) + u32::from(x) * per).ok()?;
        Some(crate::cost::WidePips::with_generic(own, g))
    };
    let total = |b: crate::cost::WidePips, (inc, red, only): &by_x::Mods| {
        let addl = [spell.additional, kick_sum, more, chosen];
        crate::cost::total_wide(&b, &addl, inc, (only, red))
    };
    // CR 106.6, 202.3e: X counts in the mana value that restricted mana reads.
    let admits = |x: u16| by_x.as_ref().map_or(admit, |b| b.admit(x, admit));
    let pays = |x: u16, m: &by_x::Mods| {
        let Some(b) = with(x) else {
            return false;
        };
        let admit = admits(x);
        if let Some(fp) = flex_pay.as_ref() {
            return fp.pays(
                &b,
                (&cells, gen_only, admit),
                (&spell.additional, &more_adds),
                (&m.0, &m.1, &m.2),
            );
        }
        let t = total(b, m).map(|t| mana::any::helped(&t, gen_only, admit));
        t.is_some_and(|t| mana::pays(&cells, &t, admit))
    };
    let units = units.saturating_add(most_off(&mods));
    let (hi, cap) = x_bounds(cx, (o, seat), (per, generic), units);
    let mut top = by_x::most(by_x.as_ref(), hi, &mods, pays);
    let steady = by_x.as_ref().map_or(0, ByX::steady);
    let at = |x| by_x.as_ref().map_or(mods, |m| m.at_wide(x));
    // Where each X costs more than the last, the search need not find the others to check one.
    let one = just.filter(|_| steady == 0 && top.short == 0);
    let worth = ask::worth(&met);
    let alone = spell.targets.is_empty();
    let of = XAsked {
        cap,
        steady,
        one,
        more: objects
            || worth && one.is_none_or(|x| x > top.most) && announced::told(cx, f, (o, spell)),
        // CR 601.2h, 118.3: the walk counts what the required cost takes as mana too. A target still to
        // be chosen could make the price lower.
        less: objects
            || alone && (worth || required_cost::takes(cx.g, cx.env.derive.prog, o.slot, addl)),
        objects,
    };
    if of.more || of.less {
        let symbols = flex_pay.as_ref().map_or(&[][..], |p| p.flex);
        let at_x = |x, more: &Pips| total(flex::plus(with(x)?, more)?, &at(x));
        top = x_judged(cx, ((f, seat), spell, admits), (top, of), symbols, at_x);
    }
    // CR 601.2c, 601.2f: nor does the caster choose an X after which no target can be paid for.
    announced::priced(cx, f, (o, spell), by_x.as_ref(), top)
}

/// What stage 1 still announces (CR 601.2b: kickers, then modes, then X), from
/// the frame's `part` byte: 0 kickers, 1 kickers done, 2 mode chosen, 3 done.
///
/// `lx`: its additional cost pays an X no mana symbol shows ([`super::x_leg`]).
pub(super) fn announcing(spell: &Spell<'_>, part: u8, lx: bool) -> Option<Announce> {
    if spell.modes > 0 && part < 2 {
        Some(Announce::Mode)
    } else if (spell.x != 0 || lx) && part < 3 {
        Some(Announce::X)
    } else {
        None
    }
}

/// A stage 1 choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Announce {
    /// One of the spell's modes (CR 700.2a).
    Mode,
    /// The value of X (CR 107.3a).
    X,
}

/// The frame's spell and stack object.
fn frame_spell<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &'p dyn gx_view::derive::Program,
    f: FrameRef,
) -> Option<(Spell<'p>, ObjRef)> {
    let o = obj(cx, f);
    super::spell_for(cx, prog, f, o.slot).map(|s| (s, o))
}

/// The announced X as the engine reads it. Engine points: wrong, an X of zero
/// is read as one (CR 118.4, 107.3), or any X as zero (CR 107.3b).
#[inline(always)]
fn x_points(v: u32) -> u32 {
    let v = v.max(u32::from(gx_state::mutant::on("zero-x-read-as-one")));
    v * u32::from(!gx_state::mutant::on("x-announcement-read-as-zero"))
}
