//! `gx-core::control::cast::convoke::losing`: the permanents a convoke or improvise pick list leaves
//! out because nothing pays once they are tapped for it (CR 601.2g, 702.51a, 702.126a; #6939).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use gx_prog::spell::{GENERIC, Pips};

use super::super::super::question::{hand, helped::Helped};
use super::super::super::{
    Ctx, FrameRef, GameStore, StepError,
    activate::{Helps, SLOT_WORDS},
};
use super::split::{Splits, less};
use super::{each_help, each_untapped, grant, needed_mask, pull_tap_repl};

/// Permanents asked about at most.
const EACH: usize = 32;

/// Permanents of a pick list, and the pips each may pay.
struct Row {
    slots: [u16; EACH],
    able: [u8; EACH],
    n: usize,
}

impl Row {
    const NONE: Self = Self {
        slots: [0; EACH],
        able: [0; EACH],
        n: 0,
    };

    fn slots(&self) -> &[u16] {
        self.slots.get(..self.n).unwrap_or(&[])
    }

    fn able(&self) -> &[u8] {
        self.able.get(..self.n).unwrap_or(&[])
    }

    fn push(&mut self, slot: u16, able: u8) -> Option<()> {
        *self.slots.get_mut(self.n)? = slot;
        *self.able.get_mut(self.n)? = able;
        self.n += 1;
        Some(())
    }
}

/// What tapping them leaves of `plan`, for each way they can share out its pips; none where those are
/// too many to look at.
fn rests<'a>(plan: &'a Pips, able: &'a [u8]) -> impl Iterator<Item = Pips> + 'a {
    let ways = Splits::new(plan, able);
    let whole = ways.whole();
    ways.take_while(move |_| whole).map(|d| less(plan, &d))
}

/// The permanents of `seat` that could be tapped to help to pay `plan` for the spell in frame `f`:
/// those `is` says are picked, and the others. `None` where that is not to be asked.
fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (plan, is): (&Pips, &dyn Fn(u16) -> bool),
) -> Result<Option<(Row, Row)>, StepError> {
    // Engine point (wrong): the player finds out after the tap. One that an effect replaces may
    // leave the permanent untapped (CR 614.6).
    if gx_state::mutant::on("convoke-pick-unjudged") || pull_tap_repl(cx)? {
        return Ok(None);
    }
    let Some(tp) = grant::frame_info(cx, f, true)? else {
        return Ok(None);
    };
    // CR 701.67b: nor where not all of them could pay together, which the judge does not hold.
    if !tp.has(cx.env.derive.prog, false) || tp.capped(cx.read_plan(usize::from(f.at)).generic) {
        return Ok(None);
    }
    let (mut row, mut open) = (Row::NONE, Row::NONE);
    let mut room = Some(());
    each_help(cx, tp, seat, |s, pips, _| {
        let picked = is(s);
        if picked || pips & needed_mask(plan) != 0 {
            let to = if picked { &mut row } else { &mut open };
            room = room.and(to.push(s, pips));
        }
    })?;
    Ok(room.filter(|()| open.n != 0).map(|()| (row, open)))
}

/// Whether every permanent that could help surely loses the payment `help` of frame `f` when it is
/// tapped for it, so that the window has no use for convoke.
pub(in crate::control) fn all_lose<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    help: &Helped,
) -> Result<bool, StepError> {
    let plan = cx.read_plan(usize::from(f.at)).saturating_pips();
    let Some((row, open)) = rows(cx, f, seat, (&plan, &|_| false))? else {
        return Ok(false);
    };
    Ok(open.slots().iter().all(|&s| !help.spare(s)) && judged(help, &plan, (row, &open)).1)
}

/// Those of `seat` that could be tapped to help to pay for the spell in frame `f`; `None` where a tap
/// may not do that.
pub(in crate::control) fn helps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<Helps>, StepError> {
    let (mut helps, mut room) = (Helps::NONE, true);
    let tp = grant::frame_info(cx, f, true)?;
    let Some(tp) = tp.filter(|tp| tp.has(cx.env.derive.prog, false)) else {
        return Ok(Some(helps));
    };
    if pull_tap_repl(cx)? {
        return Ok(None);
    }
    let total = cx.read_plan(usize::from(f.at));
    if tp.capped(total.generic) {
        return Ok(None);
    }
    let of = needed_mask(&total.saturating_pips()) | 1 << GENERIC;
    each_untapped(cx, tp, seat, |s, pips| room &= helps.push(s, pips & of))?;
    Ok(room.then_some(helps))
}

/// The slots of `seat`'s permanents that surely lose the payment of frame `f` when they are tapped to
/// help beside those `is` says are picked; `None` where none does, or all do and none is picked: the
/// list has an answer.
#[cold]
#[inline(never)]
pub(super) fn lost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    is: &dyn Fn(u16) -> bool,
) -> Result<Option<[u32; SLOT_WORDS]>, StepError> {
    let plan = cx.read_plan(usize::from(f.at)).saturating_pips();
    let Some((row, open)) = rows(cx, f, seat, (&plan, is))? else {
        return Ok(None);
    };
    let Some(help) = Helped::new(cx, f, row.slots(), rests(&plan, row.able())) else {
        return Ok(None);
    };
    let first = row.n == 0;
    let (out, all) = judged(&help, &plan, (row, &open));
    Ok(Some(out).filter(|o| *o != [0; SLOT_WORDS] && !(first && all)))
}

/// Which of the permanents `open` surely lose the payment `h` beside those in `row`, and whether all
/// of them do.
fn judged(h: &Helped, plan: &Pips, (mut row, open): (Row, &Row)) -> ([u32; SLOT_WORDS], bool) {
    let (at, slots) = (row.n, open.slots());
    let mut out = [0u32; SLOT_WORDS];
    row.n += 1;
    let asks = slots.iter().filter(|&&s| !h.spare(s)).count() as u32;
    // What was said of those before.
    let (mut lost, mut all) = ([false; EACH], true);
    for (i, (&s, &able)) in slots.iter().zip(open.able()).enumerate() {
        let like = (0..i).find(|&j| {
            let twin = |&t: &u16| !h.spare(t) && h.equals(s, t);
            open.able().get(j) == Some(&able) && slots.get(j).is_some_and(twin)
        });
        let no = !h.spare(s)
            && match (like.and_then(|j| lost.get(j)), row.able.get_mut(at)) {
                (Some(&no), _) => no,
                (None, Some(to)) => {
                    *to = able;
                    h.loses((s, true), rests(plan, row.able()), asks)
                }
                // No room for one more.
                (None, None) => false,
            };
        if let Some(l) = lost.get_mut(i) {
            *l = no;
        }
        all &= no;
        if no {
            hand::mark(&mut out, s);
        }
    }
    (out, all)
}
