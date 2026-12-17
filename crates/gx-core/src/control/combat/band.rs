//! `gx-core::control::combat::band`: the band choice of `DeclareAttackers`
//! (CR 508.1e, 702.22c, 702.22d, 702.22m).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Banding".
//!
//! After `DONE` and before the attackers tap (508.1f) the frame asks the
//! attacking seat one `Choose` at a time, per leader: the lowest-row unbanded
//! attacker with banding that has a possible bandmate, from the stage's cursor
//! on. The list is `CHOOSE 0` (done: no more members, the cursor passes the
//! leader) and `CHOOSE n` for each possible bandmate, the unbanded attacker of
//! combatant row `n - 1` (never the leader). The first pick opens the band
//! (leader and mate join); the list is posed again without the pick. A band
//! holds any number of creatures with banding and at most one without
//! (702.22c), all attacking the one declared target (702.22d). Ids are 1 to 15
//! in the combatant row's `band`; the open band and the cursor are two bytes
//! of the frame's reserve. "Bands with other" is not built (no bit), and
//! nothing offers a band while no attacker has banding, so no card is affected.

use core::mem::offset_of;

use gx_state::event::emit::{combat_flag, combat_role};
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
/// The frame byte holding the leader cursor: rows below it were asked already
/// (the open band's leader is the row at it).
const LEAD: usize = offset_of!(FrameAttackers, reserve) + 8;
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
    /// The leader's row; `None` once no leader is left.
    leader: Option<usize>,
    /// The attacker rows that may be picked as bandmates.
    rows: u64,
    /// The open band's id, 0 with none.
    open: u8,
    /// The id a first pick opens.
    next: u8,
}

fn options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Options, StepError> {
    super::pull(cx)?;
    let open = cx.read(f.at as usize + OPEN, 1) as u8;
    let cursor = cx.read(f.at as usize + LEAD, 1) as usize;
    let (mut all, mut n) = ([None; 64], 0usize);
    attackers(cx, |a| {
        if let Some(x) = all.get_mut(n) {
            *x = Some(a);
            n += 1;
        }
    });
    let all = all.iter().flatten().copied();
    let next = all.clone().map(|a| a.band).max().unwrap_or(0) + 1;
    // Engine points (CR 702.22d, 702.22c, 508.1e): a band takes attackers of
    // another target, any number of creatures without banding, an attacker of
    // another band; the leader is the highest row instead of the lowest.
    let (any_target, any_plain, any_banded, last) = (
        gx_state::mutant::on("band-target-ignored"),
        gx_state::mutant::on("band-takes-any-plain"),
        gx_state::mutant::on("band-takes-banded"),
        gx_state::mutant::on("band-leader-not-lowest"),
    );
    let mate = |a: &Att, b: &Att| {
        b.row != a.row && (b.band == 0 || any_banded) && (b.target == a.target || any_target)
    };
    let mut leaders = all.clone().filter(|a| {
        a.row >= cursor
            && a.banding
            && a.band == open
            && (open != 0 || (next <= MAX_ID && all.clone().any(|b| mate(a, &b))))
    });
    let leader = if open != 0 {
        leaders.find(|a| a.row == cursor)
    } else if last {
        leaders.next_back()
    } else {
        leaders.next()
    };
    let Some(l) = leader else {
        return Ok(Options {
            leader: None,
            rows: 0,
            open,
            next,
        });
    };
    let plain = all
        .clone()
        .filter(|a| open != 0 && a.band == open && !a.banding)
        .count();
    let mut rows = 0u64;
    for b in all.filter(|b| mate(&l, b) && (b.banding || plain == 0 || any_plain)) {
        rows |= 1u64.checked_shl(b.row as u32).unwrap_or(0);
    }
    Ok(Options {
        leader: Some(l.row),
        rows,
        open,
        next,
    })
}

/// `CHOOSE 0` (done), then each possible bandmate.
fn list(o: &Options, sink: &mut Sink) -> bool {
    if o.leader.is_none() || !sink.push(code(class::CHOOSE, 0)) {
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
    Ok(if o.leader.is_some() {
        pc::BAND
    } else {
        pc::TAP
    })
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

/// Answers the stage: `CHOOSE 0` passes the leader (closing its band, if any);
/// `CHOOSE n` puts the attacker of row `n - 1` in the leader's band, opening it
/// first (the leader joins) when none is.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let o = options(cx, f)?;
    let Some(lead) = o.leader else {
        return Err(StepError::OutOfRange);
    };
    let Some(row) = arg_of(action).checked_sub(1) else {
        // The leader is done: the next one is a higher row, with no band open.
        cx.set(f.at as usize + OPEN, 1, 0)?;
        return cx.set(f.at as usize + LEAD, 1, lead as u64 + 1);
    };
    if row >= 64 || o.rows >> row & 1 == 0 {
        return Err(StepError::OutOfRange);
    }
    let id = if o.open == 0 { o.next } else { o.open };
    let b = cx.batch()?;
    if o.open == 0 {
        cx.set(f.at as usize + OPEN, 1, u64::from(id))?;
        cx.set(f.at as usize + LEAD, 1, lead as u64)?;
        let obj = super::row(cx.g, lead).ok_or(StepError::OutOfRange)?.obj;
        let ev = Event::new(K::BandJoin, b).with_a(obj).with_b(u32::from(id));
        cx.emit_with(&ev, &[])?;
    }
    let obj = super::row(cx.g, row as usize)
        .ok_or(StepError::OutOfRange)?
        .obj;
    let ev = Event::new(K::BandJoin, b).with_a(obj).with_b(u32::from(id));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
