//! `gx-core::control::cast::announce`: the mode, X and share decisions
//! (CR 601.2b, 601.2d).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use super::*;

/// Stage 1 and stage 3's lists: a mode index, a value of X (0 to
/// [`x_max`]), or a share, as `CHOOSE` codes in ascending order.
pub(super) fn announce_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let prog = cx.env.derive.prog;
    let Some((spell, o)) = frame_spell(cx, prog, f) else {
        return;
    };
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let (lo, hi) = if f.pc == stage::DIVIDE {
        let i = cx.read(at + CURSOR, 1) as usize;
        let (lo, hi) = share_bounds(cx.g, o, &spell, i);
        (u32::from(lo), u32::from(hi))
    } else {
        match announcing(&spell, cx.read(at + PART, 1) as u8) {
            Some(Announce::Mode) => (0, u32::from(spell.modes).min(MAX_MODES) - 1),
            Some(Announce::X) => (0, u32::from(x_max(cx, seat, &spell))),
            None => return,
        }
    };
    for v in lo..=hi.min(lo + crate::legal::LIST as u32) {
        if !sink.push(code(class::CHOOSE, v)) {
            return;
        }
    }
}

/// Answers stage 1 or stage 3 (CR 601.2b, 601.2d): the mode word, X or a
/// share is written by `StackWord` under the cast's undo mark.
pub(super) fn announce_answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (spell, o) = frame_spell(cx, prog, f).ok_or(StepError::OutOfRange)?;
    let at = f.at as usize;
    let v = arg_of(action);
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let words = choice_words(&spell);
    let (pool, index, count, b) = if f.pc == stage::DIVIDE {
        let i = cx.read(at + CURSOR, 1) as usize;
        let (lo, hi) = share_bounds(cx.g, o, &spell, i);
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
        cx.set(at + CURSOR, 1, (i + 1) as u64)?;
        (stack_word::CHOICES, w as u8, words, word)
    } else {
        match announcing(&spell, cx.read(at + PART, 1) as u8) {
            Some(Announce::Mode) if v < u32::from(spell.modes).min(MAX_MODES) => {
                cx.set(at + MODES, 4, 1u64 << v)?;
                cx.set(at + PART, 1, 1)?;
                (stack_word::CHOICES, 0, words, 1 << v)
            }
            Some(Announce::X) => {
                let seat = cx.read(at + SEAT, 1) as u8;
                if v > u32::from(x_max(cx, seat, &spell)) {
                    return Err(StepError::OutOfRange);
                }
                cx.set(at + X_AT, 2, u64::from(v))?;
                cx.set(at + PART, 1, 2)?;
                (stack_word::X, 0, 1, v)
            }
            _ => return Err(StepError::OutOfRange),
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
