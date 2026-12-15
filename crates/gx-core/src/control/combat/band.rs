//! `gx-core::control::combat::band`: the band choice of `DeclareAttackers`
//! (CR 508.1e, 702.22c, 702.22d, 702.22m).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Banding".
//!
//! After `DONE` and before the attackers tap (508.1f) the frame asks the
//! attacking seat one `Choose` at a time. With no band open, the list holds
//! each unbanded attacker with banding that has a bandmate it could take
//! (a leader opens a new band), and `CHOOSE 0` to announce no more bands;
//! with a band open, each unbanded attacker that may join it, and `CHOOSE 0`
//! to close it once it holds two. `CHOOSE n` names the attacker of combatant row `n - 1`. A band
//! holds any number of creatures with banding and at most one without
//! (702.22c), all attacking the one declared target (702.22d). Ids are
//! 1 to 15 in the combatant row's `band`; the open band is a byte of the
//! frame's reserve. "Bands with other" is not built (no bit), and nothing
//! offers a band while no attacker has banding, so no card is affected.

use core::mem::offset_of;

use gx_state::event::emit::{combat_flag, combat_role, combat_snap_band};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d10_combat::FrameAttackers;

use super::attack::{SEAT, pc};
use super::kw;
use crate::control::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The frame byte holding the open band's id (0: none); past the attack cost
/// plan's 8 bytes in `reserve`, which this stage precedes.
const OPEN: usize = offset_of!(FrameAttackers, reserve) + 9;
/// [`OPEN`] once the seat announced no more bands.
const FINISHED: u8 = 0xFF;
/// The most bands one combat holds: the 4 bits of the row's `band`.
const MAX_ID: u8 = 15;

/// One declared attacker, as the band choice reads it.
#[derive(Clone, Copy)]
struct Att {
    row: usize,
    band: u8,
    target: u32,
    banding: bool,
}

/// Every declared attacker (CR 508.1a; one that entered attacking is not
/// declared, 508.4), in row order; caller pulled `chars`.
fn attackers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut each: impl FnMut(Att),
) {
    for row in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, row) else {
            continue;
        };
        if c.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let slot = usize::from(ObjRef::from_u32(c.obj).slot);
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        each(Att {
            row,
            band: c.bits_band & 0xF,
            target: c.declared_target,
            banding: u.any(kw::BANDING),
        });
    }
}

/// What the stage may offer now.
struct Options {
    /// The attacker rows that may be chosen.
    rows: u64,
    /// Whether `CHOOSE 0` is offered: it closes the open band (two members) or,
    /// with none open and a leader listed, announces no more bands.
    close: bool,
    /// The open band's id, 0 with none.
    open: u8,
    /// The id a leader opens.
    next: u8,
}

fn options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Options, StepError> {
    super::pull(cx)?;
    let open = cx.read(f.at as usize + OPEN, 1) as u8;
    if open == FINISHED {
        return Ok(Options {
            rows: 0,
            close: false,
            open,
            next: 0,
        });
    }
    let (mut all, mut n) = ([None; 64], 0usize);
    attackers(cx, |a| {
        if let Some(x) = all.get_mut(n) {
            *x = Some(a);
            n += 1;
        }
    });
    let all = all.iter().flatten().copied();
    let next = all.clone().map(|a| a.band).max().unwrap_or(0) + 1;
    let (mut members, mut plain, mut target) = (0u32, 0u32, None);
    for a in all.clone().filter(|a| open != 0 && a.band == open) {
        members += 1;
        plain += u32::from(!a.banding);
        target = Some(a.target);
    }
    // Engine points (CR 702.22d, 702.22c): a band takes attackers of another
    // target, or any number of creatures without banding.
    let (any_target, any_plain) = (
        gx_state::mutant::on("band-target-ignored"),
        gx_state::mutant::on("band-takes-any-plain"),
    );
    let mut rows = 0u64;
    for a in all.clone().filter(|a| a.band == 0) {
        let joins = match target {
            // A leader: it has banding and another unbanded attacker shares
            // its target (702.22c, 702.22d).
            None => {
                a.banding
                    && next <= MAX_ID
                    && all.clone().any(|b| {
                        b.row != a.row && b.band == 0 && (b.target == a.target || any_target)
                    })
            }
            Some(t) => (a.target == t || any_target) && (a.banding || plain == 0 || any_plain),
        };
        if joins {
            rows |= 1u64.checked_shl(a.row as u32).unwrap_or(0);
        }
    }
    Ok(Options {
        rows,
        close: if open == 0 { rows != 0 } else { members >= 2 },
        open,
        next,
    })
}

fn list(o: &Options, sink: &mut Sink) -> bool {
    if o.close && !sink.push(code(class::CHOOSE, 0)) {
        return false;
    }
    (0..64)
        .filter(|r| o.rows >> r & 1 != 0)
        .all(|r| sink.push(code(class::CHOOSE, r + 1)))
}

/// The stage after the declaration: [`pc::BAND`] when a band may be announced,
/// else [`pc::TAP`], so a declaration with no banding adds no stage.
pub(super) fn after_declare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<u16, StepError> {
    let o = options(cx, f)?;
    Ok(if o.rows != 0 { pc::BAND } else { pc::TAP })
}

/// The stage: asks the next band choice, or taps the attackers (508.1f).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let n = crate::legal::listed(cx, |cx, s| {
        let o = options(cx, f)?;
        list(&o, s);
        Ok(())
    })?;
    if n == 0 {
        cx.set_pc(f.at, pc::TAP)?;
        return Ok(Flow::Continue);
    }
    crate::legal::keep_listed(cx.env.legal_tag, n);
    Ok(Flow::Decide(Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    }))
}

/// The legal list at the stage.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let o = options(cx, f)?;
    list(&o, sink);
    Ok(())
}

/// Answers the stage: `CHOOSE 0` closes the open band; `CHOOSE n` puts the
/// attacker of row `n - 1` in it, opening a new one first when none is.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let o = options(cx, f)?;
    let at = f.at as usize + OPEN;
    let Some(row) = arg_of(action).checked_sub(1) else {
        if !o.close {
            return Err(StepError::OutOfRange);
        }
        // Closing the open band, or announcing no more.
        return cx.set(at, 1, if o.open == 0 { u64::from(FINISHED) } else { 0 });
    };
    if row >= 64 || o.rows >> row & 1 == 0 {
        return Err(StepError::OutOfRange);
    }
    let id = if o.open == 0 { o.next } else { o.open };
    let obj = super::row(cx.g, row as usize)
        .ok_or(StepError::OutOfRange)?
        .obj;
    if o.open == 0 {
        cx.set(at, 1, u64::from(id))?;
    }
    let b = cx.batch()?;
    let ev = Event::new(K::CombatSnap, b)
        .with_a(obj)
        .with_b(u32::from(id))
        .with_flags(combat_snap_band);
    cx.emit_with(&ev, &[])?;
    Ok(())
}
