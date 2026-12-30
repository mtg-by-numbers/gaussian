//! Battle protector choice as a battle spell resolves onto the battlefield
//! (CR 310.9, 310.9a, 310.12a).

use gx_state::event::{Event, EventKind as K, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::{AUX, CTL, FLAGS, flag};
use crate::control::{Ctx, Decision, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Outcome of determining a resolving battle spell's protector (CR 310.9a, 310.12a).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    /// No legal protector can be chosen; it enters without one (SBA 704.5x).
    None,
    /// Protector seat determined (controller for non-Siege, or chosen/sole opponent for Siege).
    Set(u8),
    /// Siege with 2+ live opponents: ask `seat` to choose an opponent first.
    Ask(u8),
}

/// `Designate(PROTECTOR)` row riding right after the entering `ZoneMove` of `o`,
/// naming the object the move makes (`next_incarnation`, CR 400.7, 310.9a).
pub(crate) fn entering_protector(o: ObjRef, seat: u8) -> Event {
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    Event::new(K::Designate, 0)
        .with_a(me.to_u32())
        .with_c(u32::from(designation::PROTECTOR) | (u32::from(seat) + 1) << 8)
}

/// Determines the protector for a resolving battle spell in slot `si` (`chars`
/// already pulled by `destination`). For a Siege with 2+ live opponents and no
/// valid choice recorded yet, sets `CHOOSING_PROTECTOR` and returns `Ask(ctl)`.
pub(super) fn choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
    fl: u8,
) -> Result<Choice, StepError> {
    let ctl = cx.read(f.at as usize + CTL, 1) as u8;
    let siege = {
        let v = cx.d.view();
        chars::get(&v, si).is_some_and(|e| gx_view::sba_cand::is_siege(cx.env.derive.prog, &e))
    };
    if !siege {
        return Ok(Choice::Set(ctl));
    }
    let opponents = cx.live_mask() & !(1u8 << ctl);
    if fl & flag::PROTECTOR_CHOSEN != 0 {
        let chosen = cx.read(f.at as usize + AUX, 1) as u8;
        if chosen != 0 && chosen <= 8 && opponents & (1u8 << (chosen - 1)) != 0 {
            return Ok(Choice::Set(chosen - 1));
        }
    }
    if opponents == 0 {
        return Ok(Choice::None);
    }
    // Engine point `siege-protector-first-opponent` (CR 310.9a): wrong, the
    // controller does not choose; the first opponent is the protector.
    if opponents.count_ones() == 1 || gx_state::mutant::on("siege-protector-first-opponent") {
        return Ok(Choice::Set(opponents.trailing_zeros() as u8));
    }
    let next_fl = (fl & !flag::PROTECTOR_CHOSEN) | flag::CHOOSING_PROTECTOR;
    if next_fl != fl {
        cx.set(f.at as usize + FLAGS, 1, u64::from(next_fl))?;
    }
    Ok(Choice::Ask(ctl))
}

/// Legal list for a `Resolve` frame posing a Siege protector choice:
/// `CHOOSE | seat` for each live opponent of the spell's controller (CR 310.12a).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if kind != DecisionKind::Choose {
        return;
    }
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    if fl & flag::CHOOSING_PROTECTOR == 0 {
        return;
    }
    let ctl = cx.read(f.at as usize + CTL, 1) as u8;
    let opponents = cx.live_mask() & !(1u8 << ctl);
    let n = cx.seats().min(8) as u8;
    for s in 0..n {
        if opponents & (1u8 << s) != 0 && !sink.push(code(class::CHOOSE, u32::from(s))) {
            return;
        }
    }
}

/// Answers a `Resolve` frame's Siege protector choice: records `seat + 1` in
/// `aux` and switches `CHOOSING_PROTECTOR` to `PROTECTOR_CHOSEN`.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::CHOOSING_PROTECTOR == 0 || class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let seat = u8::try_from(arg_of(action)).map_err(|_| StepError::OutOfRange)?;
    let ctl = cx.read(at + CTL, 1) as u8;
    let opponents = cx.live_mask() & !(1u8 << ctl);
    if seat >= 8 || opponents & (1u8 << seat) == 0 {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + AUX, 1, u64::from(seat + 1))?;
    cx.set(
        at + FLAGS,
        1,
        u64::from((fl & !flag::CHOOSING_PROTECTOR) | flag::PROTECTOR_CHOSEN),
    )
}

/// A frame choosing a battle's protector (CR 310.8), or where a mutating spell goes (702.140c), only
/// finishes.
pub(super) fn protector<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, fl): (ObjRef, u8),
    spell: Option<&gx_prog::spell::Spell<'_>>,
) -> Option<Result<Flow, StepError>> {
    if fl & (flag::CHOOSING_PROTECTOR | flag::PROTECTOR_CHOSEN) == 0 {
        return None;
    }
    let targets = spell.map_or(0, |s| s.targets.len().min(8));
    Some(super::finish::finish(cx, f, o, targets, false))
}
