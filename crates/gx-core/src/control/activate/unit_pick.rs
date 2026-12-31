//! `gx-core::control::activate::unit_pick`: which colours the question of one unit of a
//! mana ability lists while a cost is being paid (CR 601.2g, 605.3a, 106.1b; #6840).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana window".
//!
//! "Two mana in any combination of colours" is a choice for each unit. The window lists the
//! ability when some choice pays; each colour is then asked of the payment judge
//! ([`crate::judge`]): with the unit in the pool and the units still to come in any colour, can
//! the payment be finished? A colour is left out only on a clear no. All are listed where every
//! answer is no: the payment is stuck, and the window behind offers to abandon it.

use gx_prog::op::Opcode;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::potential::{each, yield_chosen};
use super::*;
use crate::control::FrameKind;
use crate::control::question::packed::window::{Does, Window};
use crate::control::question::{self, Asked, Change, Skip};
use crate::judge::{Answer, Yield};

/// The question for one unit, and the mana word each of its options adds, in option order.
struct Unit {
    asked: Result<Asked, Skip>,
    words: [u32; unit::TYPES],
    n: usize,
}

/// With the mana words `add` in the pool besides.
fn with(add: &[u32]) -> Change<'_> {
    Change {
        add,
        ..Change::default()
    }
}

/// The options, as a mask, of the question the mana ability in frame `f` stopped for that
/// leave its payment payable; `None` when all are to be listed, as inside a step that the search makes:
/// its plan names the colour, or the units stand for any until a later step settles them.
#[cold]
#[inline(never)]
pub(crate) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<u32>, StepError> {
    if cx.env.planned || gx_state::mutant::on("unit-pick-lists-every-colour") {
        return Ok(None);
    }
    if let Some(open) = packed(cx, f) {
        return Ok(open);
    }
    let Some(u) = read(cx, f) else {
        return Ok(None);
    };
    let Ok(mut q) = u.asked else {
        return Ok(None);
    };
    // Only a no counts here.
    q.outlast();
    let (mut open, mut all) = (0u32, 0u32);
    for (i, &w) in u.words.iter().enumerate().take(u.n) {
        let a = q.says(&with(&[w]));
        // Engine point (wrong): what the judge does not know is a no.
        let no = a == Answer::No
            || (a != Answer::Yes && gx_state::mutant::on("unit-pick-in-doubt-hides"));
        all |= 1 << i;
        open |= u32::from(!no) << i;
    }
    Ok(Some(open).filter(|&m| m != 0 && m != all))
}

/// [`open`] as the packed search says it; `None` where it does not know of some option.
fn packed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Option<u32>> {
    paid(cx, f)?;
    let (to_come, words, n) = words(cx, f)?;
    let mut w = Window::read(cx, f).ok()?;
    let mut open = 0u32;
    for (i, &word) in words.iter().enumerate().take(n) {
        open |= u32::from(w.after(cx, Does::Unit(word, Some(to_come?)))?) << i;
    }
    Some(Some(open).filter(|&m| m != 0 && m != (1 << n) - 1))
}

/// What the judge says of one option, for a count over many boards (`offers --windows
/// --judged`): its answer, what the question left out ([`question::left`]) and the payments it
/// was asked about.
pub type Said = Result<(Answer, u8, u16), Skip>;

/// Gives `say` what the judge says of the payment whose mana window the top frame stands in, or
/// of each option of the question it poses, when that is one of a mana ability's units while a
/// cost is being paid; one [`Skip`] where it is not asked. Reads only.
#[cold]
pub fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    say: &mut dyn FnMut(Said),
) {
    let Some(top) = cx.top() else {
        return;
    };
    if matches!(top.kind, FrameKind::Cast | FrameKind::Activate) {
        let asked = question::window(cx, top, Yield::default());
        return say(asked.map(|q| {
            let (a, leaves) = q.counted(&Change::default());
            (a, q.left, leaves)
        }));
    }
    let Some(f) = (top.kind == FrameKind::Choose)
        .then(|| cx.frame(top.below))
        .flatten()
    else {
        return;
    };
    let Some(u) = (f.kind == FrameKind::Activate)
        .then(|| read(cx, f))
        .flatten()
    else {
        return;
    };
    match &u.asked {
        Err(e) => say(Err(*e)),
        Ok(q) => u.words.iter().take(u.n).for_each(|&w| {
            let (a, leaves) = q.counted(&with(&[w]));
            say(Ok((a, q.left, leaves)));
        }),
    }
}

/// The question the mana ability in frame `f` stopped for, when it is one for a unit's type and
/// a cost is being paid.
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Unit> {
    let parent = paid(cx, f)?;
    let (to_come, words, n) = words(cx, f)?;
    let to_come = to_come?;
    let asked = question::window(cx, parent, to_come);
    Some(Unit { asked, words, n })
}

/// The payment that the mana ability in frame `f` is for, when it stands in its mana window.
fn paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<FrameRef> {
    let parent = cx.frame(f.below)?;
    // Outside a payment every colour is as good (CR 605.3a). A "tapped for mana" row's
    // own question (`stage::FOR_MANA`) is not read here.
    let window = match parent.kind {
        FrameKind::Cast => crate::control::cast::stage::MANA,
        FrameKind::Activate => stage::MANA,
        _ => return None,
    };
    (parent.pc == window).then_some(parent)
}

/// Of the question for a unit's type that the mana ability in frame `f` stopped for: the units still
/// to come where each can have any type, the mana word each of its options adds, in option order, and
/// how many there are. Of units of different colours, named lowest first, the colours from the lowest
/// left on, those included that leave no room for the rest.
pub(in crate::control) fn words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(Option<Yield>, [u32; unit::TYPES], usize)> {
    if f.pc != stage::COMMIT {
        return None;
    }
    let at = usize::from(f.at);
    let flags = cx.read(at + FLAGS, 1) as u8;
    let ab = frame_ability(cx, f).filter(|_| flags & flag::NO_STACK != 0)?;
    let snow = flags & flag::SOURCE_SNOW != 0;
    let counted = each::counted(&ab, snow);
    let more = cx.read(at + X_AT, 2) as u8;
    let more = counted.is_some().then(|| more.saturating_sub(1));
    let e = counted.map(|c| c.unit).or_else(|| each::shape(&ab, snow));
    // `CURSOR` is past the question asked: the choices after it are the units to come, the
    // mana ops up to the next are what each option adds, in option order.
    let next = usize::from(cx.read(at + CURSOR, 1) as u8);
    let rest = ab.effect.ops.get(next..).unwrap_or(&[]);
    let to_come = e.as_ref().map(|e| Yield {
        key: e.key,
        mask: e.mask,
        n: more.unwrap_or_else(|| rest.iter().filter(|o| o.is(Opcode::ChooseValue)).count() as u8),
        ..Yield::default()
    });
    let src = (u16::from(unit::NO_TYPE), snow);
    let ops = rest.iter().take_while(|o| !o.is(Opcode::ChooseValue));
    let mut of = ops.filter_map(|&o| yield_chosen(o, ab.effect.consts, src));
    let (mut words, mut n) = ([0; unit::TYPES], 0);
    if e.is_none() {
        each::different(&ab, snow)?;
        let first = of.next()?;
        let low = usize::from(unit::ty(unit::key_of(first)));
        for (to, k) in words.iter_mut().zip(low..unit::NO_TYPE.into()) {
            (*to, n) = (first + (((k - low) as u32) << 8), n + 1);
        }
        return Some((None, words, n));
    }
    for (to, w) in words.iter_mut().zip(of) {
        (*to, n) = (w, n + 1);
    }
    Some((to_come, words, n))
}
