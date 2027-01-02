//! Day and night at the untap step (CR 502.2, 703.4b, 732.2): the turn-based
//! action after phasing and before the permanents untap. It reads the spells
//! the previous turn's active seat cast, which `TurnBegin` left in the store
//! header, and proposes one `SetFace{day-night}` when the designation changes
//! (design: `docs/hld/11-copy-faces.md`, "Day and night"). A game that is
//! neither day nor night is left alone (732.2c).
//!
//! The faces that carry daybound or nightbound (CR 702.145) are turned over
//! by [`hook`], not by any effect: it runs before every state-based check, so
//! a permanent whose face disagrees with the designation changes at once and
//! is never seen in the wrong face (702.145c, 702.145f). The same rules refuse
//! every other transform of such a permanent ([`bound`], 702.145b, 702.145e).

use core::mem::offset_of;

use super::step::propose_one;
use super::{Ctx, Flow, FrameKind, GameStore, StepError, priority, sba};
use crate::act;
use gx_prog::enter::bound as kw;
use gx_state::event::emit::face_change::{self, day_night};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::FramePriority;
use gx_state::store::d11_copy_faces::{Patch, Pile};
use gx_state::zone::{self, status};
use gx_view::ce::part::layout;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, View, ViewId};

/// What the check turns the designation into, if it changes: day to night
/// after a turn whose active seat cast no spell (732.2a), night to day after
/// one that cast two or more (732.2b).
pub(crate) fn next(now: u8, prev_cast: u8) -> Option<u8> {
    match now {
        day_night::DAY if prev_cast == 0 => Some(day_night::NIGHT),
        day_night::NIGHT if prev_cast >= 2 => Some(day_night::DAY),
        _ => None,
    }
}

/// Engine point (CR 502.2): wrong, the day/night check runs at the draw step
/// instead of during the untap step.
#[inline(always)]
fn deferred_to_draw() -> bool {
    gx_state::mutant::on("daynight-checks-at-draw")
}

/// CR 502.2, 732.2: the check, run once in each untap step.
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    if deferred_to_draw() {
        return Ok(());
    }
    check(cx, at)
}

/// Engine point (CR 502.2): deferred day/night check during the draw step.
#[inline(always)]
pub(super) fn at_draw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    if deferred_to_draw() {
        check(cx, at)
    } else {
        Ok(())
    }
}

fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    if !super::choose::has(cx.live_mask(), super::step::active(cx.g)) {
        return Ok(());
    }
    let (mut now, mut cast) = {
        let h = &*cx.g.regions().header;
        (h.day_night, h.spells_prev_active)
    };
    // Engine points (wrong engines of the scenarios in `scenarios/732`).
    // The check forgets what the previous turn's active seat cast.
    if gx_state::mutant::on("night-ignores-previous-turn") && now == day_night::NIGHT {
        cast = 0;
    }
    // One spell is taken for none.
    if gx_state::mutant::on("day-turns-at-one-spell") && cast == 1 {
        cast = 0;
    }
    // A game that is neither is taken for day.
    if gx_state::mutant::on("neither-turns-night") && now == day_night::NEITHER {
        now = day_night::DAY;
    }
    if let Some(to) = next(now, cast) {
        let ev = Event::new(K::SetFace, 0)
            .with_c(u32::from(to))
            .with_cause(face_change::DAY_NIGHT);
        propose_one(cx, at, ev)?;
    }
    Ok(())
}

/// The day and night keyword the permanent in slot `si` has now (CR 702.145a):
/// what its abilities are, not what is printed on its face. One that lost all
/// its abilities has neither, and a copy has the ones it copied (CR 613.1f,
/// 707.2). Only a game with an effect that rewrites abilities reads past the
/// printed face.
#[inline]
pub(crate) fn keyword_of(prog: &dyn Program, v: &View<'_>, s: &Slot, si: usize) -> u8 {
    if !prog.has_entries() {
        return kw::NONE;
    }
    // Engine point (CR 702.145b, 613.1f): the printed face is read always.
    if !chars::rewrites_abilities(v.ce_orders) || gx_state::mutant::on("bound-reads-printed-face") {
        return prog.entry_bound(s.card, s.face) & kw::KEYWORDS;
    }
    if chars::get(v, si).is_some_and(|e| e.flags & ch_flag::LOST_ALL != 0) {
        return kw::NONE;
    }
    chars::ability_face(prog, chars::copies(v.ce_orders), s, v.chars, si)
        .map_or(kw::NONE, |(card, face)| {
            prog.entry_bound(card, face) & kw::KEYWORDS
        })
}

/// The keyword that turns the merged permanent `s` and the face of the part it is on (CR 702.140e, 731.2i): of the
/// parts whose abilities it has, the topmost with one.
#[cold]
#[inline(never)]
fn merged_keyword(
    prog: &dyn Program,
    v: &View<'_>,
    patches: &[Patch],
    (s, si): (&Slot, usize),
) -> (u8, u8) {
    let lost = chars::get(v, si).is_some_and(|e| e.flags & ch_flag::LOST_ALL != 0);
    if !prog.has_entries() || lost {
        return (0, kw::NONE);
    }
    chars::ability_faces(prog, (chars::copies(v.ce_orders), patches), s, v.chars, si)
        .map(|(card, face)| (face, prog.entry_bound(card, face) & kw::KEYWORDS))
        .find(|&(_, k)| k != kw::NONE)
        .unwrap_or((0, kw::NONE))
}

/// Whether the permanent in slot `si` carries daybound or nightbound, so that
/// only the day and night rules turn it over (CR 702.145b, 702.145e). The
/// wrong engine (`daybound-transforms-freely`) lets any effect do it.
#[inline]
pub(crate) fn bound(
    prog: &dyn Program,
    v: &View<'_>,
    patches: &[Patch],
    (s, si): (&Slot, usize),
) -> bool {
    let k = match s.pile {
        0 => keyword_of(prog, v, s, si),
        _ => merged_keyword(prog, v, patches, (s, si)).1,
    };
    k != kw::NONE && !gx_state::mutant::on("daybound-transforms-freely")
}

/// The face each designation shows for a permanent of a day and night card:
/// the daybound face by day, the nightbound face by night.
const fn shows(now: u8, keyword: u8) -> bool {
    (now == day_night::DAY && keyword == kw::DAY)
        || (now == day_night::NIGHT && keyword == kw::NIGHT)
}

/// Whether daybound or nightbound turns a permanent showing `face`: daybound
/// one with its front face up (702.145c), nightbound one with its back face up
/// (702.145f). A copy that already shows the other face is left, or it would be
/// turned back at once for ever. Engine point: the test the wrong way round
/// (the right one, removed, never settles, so no scenario can run it).
fn turns(face: u8, keyword: u8) -> bool {
    ((keyword == kw::DAY && face == 0) || (keyword == kw::NIGHT && face == 1))
        != gx_state::mutant::on("bound-turns-the-wrong-face")
}

/// Whether the permanent in `s` has another face to turn to (CR 701.27d,
/// 712.9): its card is double-faced (or it is a double-faced token whose faces
/// share copied values, CR 707.8a), it does not show a copied face, and it is
/// no token made with only that card's copiable values (CR 707.8a).
fn has_other_face(prog: &dyn Program, patches: &[Patch], s: &Slot) -> bool {
    chars::same_faces_token(patches, s)
        || (s.face <= 1
            && prog.layout(s.card) == layout::TRANSFORMING
            && !chars::single_faced_token(patches, s))
}

/// CR 702.145c, 702.145f: the immediate check, run before the state-based
/// check of every priority loop. Each face-up, phased-in permanent showing
/// the face the designation does not call for is turned over, all in one batch
/// (not a state-based action: no pass is owed for it). Costs one byte read
/// while the game is neither day nor night, and one more when it is neither
/// and some effect rewrites abilities (CR 702.145d, 702.145g: only such a
/// permanent can be on the battlefield with a keyword the entry did not see).
#[inline(always)]
pub(super) fn hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    if cx.env.derive.prog.rare() & gx_prog::rare::BOUND == 0 {
        return Ok(None);
    }
    // Engine point (CR 702.145d): a daybound permanent already there is not seen.
    if cx.g.regions().header.day_night == day_night::NEITHER
        && (!chars::rewrites_abilities(cx.d.view().ce_orders)
            || gx_state::mutant::on("neither-scan-skipped"))
    {
        return Ok(None);
    }
    hook_cold(cx)
}

/// What the check asks of one permanent: the designation, its keyword, and whether an engine point skips
/// nightbound or daybound ones.
type Check = (u8, u8, bool, bool);

/// Whether a permanent with the face `up` up shows the wrong one for the designation (CR 702.145c, 702.145f).
fn in_wrong_face(up: u8, (now, k, skip_night, skip_day): Check) -> bool {
    now != day_night::NEITHER
        && k != kw::NONE
        && turns(up, k)
        && !shows(now, k)
        && !(skip_night && k == kw::NIGHT)
        && !(skip_day && k == kw::DAY)
}

/// [`turn_event`] of a merged permanent whose part with the keyword has the face `up` up: every double-faced
/// part turns with it (CR 731.2i).
fn turn_parts_event(
    prog: &dyn Program,
    pile: &Pile,
    (si, s): (u16, &Slot),
    (up, is): (u8, Check),
) -> Option<Event> {
    if !in_wrong_face(up, is) {
        return None;
    }
    let (face, parts) = crate::exec::faces::turn::turned_parts(prog, pile, s, false)?;
    let obj = ObjRef {
        slot: si,
        incarnation: s.incarnation,
    };
    Some(
        Event::new(K::SetFace, 0)
            .with_a(obj.to_u32())
            .with_b(parts)
            .with_cause(face_change::TRANSFORM)
            .with_c(u32::from(face)),
    )
}

/// The `SetFace` event that turns `s` (at slot `si`) when its keyword `k` disagrees with `now`,
/// or `None` when it stays as it is (CR 702.145c, 702.145f, 707.8a).
fn turn_event(
    prog: &dyn Program,
    patches: &[Patch],
    (si, s): (u16, &Slot),
    is: Check,
) -> Option<Event> {
    let same = chars::same_faces_token(patches, s);
    let up = if same {
        u8::from(s.status & status::TRANSFORMED != 0)
    } else {
        s.face
    };
    if !in_wrong_face(up, is) || !has_other_face(prog, patches, s) {
        return None;
    }
    let obj = ObjRef {
        slot: si,
        incarnation: s.incarnation,
    };
    Some(
        Event::new(K::SetFace, 0)
            .with_a(obj.to_u32())
            .with_cause(face_change::TRANSFORM)
            .with_c(u32::from(up == 0))
            .with_flags(if same { face_change::SAME_FACE_FLAG } else { 0 }),
    )
}

#[cold]
#[inline(never)]
fn hook_cold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority) else {
        return Ok(None);
    };
    cx.env
        .derive
        .pull(&*cx.g, cx.d, ViewId::Chars)
        .map_err(super::derive_error)?;
    let mut rows = [Event::ZERO; 16];
    let mut n = 0usize;
    let mut seen = 0u8;
    {
        let prog = cx.env.derive.prog;
        let v = cx.d.view();
        let (r, (piles, _)) = cx.g.regions_piles();
        let now = r.header.day_night;
        // Engine points: the check forgets one of the two faces.
        let skip_night = gx_state::mutant::on("nightbound-stays-back-at-day");
        let skip_day = gx_state::mutant::on("daybound-stays-front-at-night");
        for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            if s.status & (status::PHASED_OUT | status::FACE_DOWN) != 0 {
                continue;
            }
            let pile = (s.pile.checked_sub(1)).and_then(|p| piles.get(usize::from(p)));
            let (up, k) = match pile {
                Some(_) => merged_keyword(prog, &v, r.patches, (s, usize::from(si))),
                None => (s.face, keyword_of(prog, &v, s, usize::from(si))),
            };
            seen |= k;
            // Most permanents have neither keyword, and such a one shows no wrong face ([`in_wrong_face`]).
            if k == kw::NONE {
                continue;
            }
            let is = (now, k, skip_night, skip_day);
            let Some(ev) = (match pile {
                Some(p) => turn_parts_event(prog, p, (si, s), (up, is)),
                None => turn_event(prog, r.patches, (si, s), is),
            }) else {
                continue;
            };
            let Some(dst) = rows.get_mut(n) else {
                break;
            };
            *dst = ev;
            n += 1;
        }
        // CR 702.145d, 702.145g: neither day nor night with a daybound
        // permanent on the battlefield, it becomes day; with only nightbound
        // ones, night.
        if now == day_night::NEITHER && seen != kw::NONE {
            // Engine point (CR 702.145g): nightbound alone makes it day.
            let to = if seen & kw::DAY != 0 || gx_state::mutant::on("nightbound-alone-makes-day") {
                day_night::DAY
            } else {
                day_night::NIGHT
            };
            if let Some(dst) = rows.get_mut(n) {
                *dst = Event::new(K::SetFace, 0)
                    .with_c(u32::from(to))
                    .with_cause(face_change::DAY_NIGHT);
                n += 1;
            }
        }
    }
    let Some(batch) = rows.get(..n).filter(|b| !b.is_empty()) else {
        return Ok(None);
    };
    act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut cx.env.derive, batch, &[], &[])
        .map_err(|e| super::act_error(e, StepError::Derive))?;
    let at = top.at as usize + offset_of!(FramePriority, flags);
    let fl = cx.read(at, 1) as u8;
    cx.set(
        at,
        1,
        (fl & !(sba::QUIET | priority::flag::LOOP_DONE)) as u64,
    )?;
    Ok(Some(Flow::Continue))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_prog::enter::Entry;

    /// A program whose bound byte is answered by `entry_bound` and whose
    /// `entry` must never be called.
    struct Bound(u8);

    impl Program for Bound {
        fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
            unreachable!("the day and night check reads no face")
        }
        fn has_entries(&self) -> bool {
            true
        }
        fn entry(&self, _: u16, _: u8) -> Entry {
            panic!("keyword_of copied a whole entry")
        }
        fn entry_bound(&self, _: u16, _: u8) -> u8 {
            self.0
        }
    }

    /// The printed face's bound byte comes through `entry_bound` (never
    /// `entry`), masked to the keywords (CR 702.145a, 702.145b).
    #[test]
    fn keyword_of_reads_the_bound_byte_only() {
        let zero = [0u8; 4096];
        let v = View {
            n: 2,
            s: 0,
            generations: &zero,
            sba_cand: &zero,
            repl_index: &zero,
            trig_index: &zero,
            mana_potential: &zero,
            cast_cand: &zero,
            chars: &zero,
            chars_spill: &zero,
            ce_entries: &zero,
            ce_orders: &zero,
        };
        let slot = Slot::ZERO;
        for b in [kw::NONE, kw::DAY, kw::NIGHT] {
            assert_eq!(keyword_of(&Bound(b), &v, &slot, 0), b);
        }
    }
}
