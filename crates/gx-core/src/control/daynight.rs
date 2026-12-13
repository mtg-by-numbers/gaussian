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
use gx_state::store::d04_control_stack::FramePriority;
use gx_state::zone::{self, status};
use gx_view::derive::Program;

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

/// CR 732.2: the check, run once in each untap step.
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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

/// Whether face `(card, face)` carries daybound or nightbound, so that only
/// the day and night rules turn it over (CR 702.145b, 702.145e). The wrong
/// engine (`daybound-transforms-freely`) lets any effect do it.
#[inline]
pub(crate) fn bound(prog: &dyn Program, card: u16, face: u8) -> bool {
    prog.has_entries()
        && prog.entry(card, face).bound != kw::NONE
        && !gx_state::mutant::on("daybound-transforms-freely")
}

/// The face each designation shows for a permanent of a day and night card:
/// the daybound face by day, the nightbound face by night.
const fn shows(now: u8, keyword: u8) -> bool {
    (now == day_night::DAY && keyword == kw::DAY)
        || (now == day_night::NIGHT && keyword == kw::NIGHT)
}

/// CR 702.145c, 702.145f: the immediate check, run before the state-based
/// check of every priority loop. Each face-up, phased-in permanent showing
/// the face the designation does not call for is turned over, all in one batch
/// (not a state-based action: no pass is owed for it). Costs one byte read
/// while the game is neither day nor night.
#[inline(always)]
pub(super) fn hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    if cx.g.regions().header.day_night == day_night::NEITHER
        || cx.env.derive.prog.rare() & gx_prog::rare::BOUND == 0
    {
        return Ok(None);
    }
    hook_cold(cx)
}

#[cold]
#[inline(never)]
fn hook_cold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority) else {
        return Ok(None);
    };
    let mut rows = [Event::ZERO; 16];
    let mut n = 0usize;
    {
        let prog = cx.env.derive.prog;
        let r = cx.g.regions();
        let now = r.header.day_night;
        // Engine points: the check forgets one of the two faces.
        let skip_night = gx_state::mutant::on("nightbound-stays-back-at-day");
        let skip_day = gx_state::mutant::on("daybound-stays-front-at-night");
        for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            if s.status & (status::PHASED_OUT | status::FACE_DOWN) != 0 || s.pile != 0 {
                continue;
            }
            let k = prog.entry(s.card, s.face).bound;
            let wrong = k != kw::NONE
                && !shows(now, k)
                && !(skip_night && k == kw::NIGHT)
                && !(skip_day && k == kw::DAY);
            if !wrong {
                continue;
            }
            let Some(dst) = rows.get_mut(n) else {
                break;
            };
            let to = u32::from(s.face == 0);
            *dst = Event::new(K::SetFace, 0)
                .with_a(
                    ObjRef {
                        slot: si,
                        incarnation: s.incarnation,
                    }
                    .to_u32(),
                )
                .with_cause(face_change::TRANSFORM)
                .with_c(to);
            n += 1;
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
