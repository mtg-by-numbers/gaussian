//! `gx-core::control::combat::attack_tap`: the declaration's tap batch
//! (CR 508.1f, 508.7a, 603.2).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_state::event::Event;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;

use crate::control::step::{Proposed, propose, stage};
use crate::control::{Ctx, GameStore, StepError};

use super::kw;

/// Which of a declared attacker's rows [`stage_attackers`] stages: the tap
/// (CR 508.1f) and the bookkeeping (CR 508.7a's declared seat, CR 603.2's
/// attack count), or one kind of them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    All,
    Taps,
    Book,
}

/// CR 508.1f: every declared attacker taps, in one batch through `act`,
/// except one with vigilance (702.20b). The declared seat and the attack
/// count ride in that batch while it fits the staged rows. A declaration
/// with more rows than that (three rows an attacker: over 106 attackers at
/// four seats) writes the bookkeeping first, in batches of their own: no
/// trigger reads those kinds, and the taps stay one batch, so what a tap
/// trigger sees is the same.
pub(super) fn tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    super::history::attacked(cx)?;
    // One pull for the whole batch: nothing is emitted until `propose` (F39).
    super::pull(cx)?;
    match stage_attackers(cx, 0, Part::All) {
        Ok((k, _)) => {
            propose(cx, at, k)?;
            return Ok(());
        }
        Err(StepError::Stall(_)) => {}
        Err(e) => return Err(e),
    }
    let mut from = 0;
    while from < super::n_rows(cx.g) {
        let (k, next) = stage_attackers(cx, from, Part::Book)?;
        if next == from {
            return Err(StepError::BadFrame(at));
        }
        // Bookkeeping kinds have no replacement: a batch that waits in a
        // `Replace` frame would lose the parts after it.
        if propose(cx, at, k)? == Proposed::Suspended {
            return Err(StepError::BadFrame(at));
        }
        from = next;
        super::pull(cx)?;
    }
    let (k, _) = stage_attackers(cx, 0, Part::Taps)?;
    propose(cx, at, k)?;
    Ok(())
}

/// Stages the rows `part` names of the declared attackers from combat row
/// `from` on, at slot 0 of `env.staged`. `Part::Book` stops before the
/// attacker whose two rows would not fit, and says where to go on; any other
/// part past the staged rows is the caller's capacity stall. Returns the rows
/// staged and the next combat row.
fn stage_attackers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
    part: Part,
) -> Result<(usize, usize), StepError> {
    let mut k = 0;
    let n = super::n_rows(cx.g);
    // A program fact, read once for the declaration (not for a tap-only part).
    let prog = cx.env.derive.prog;
    let memory = part != Part::Taps
        && (prog.has_when_attacked()
            || prog.tally_reads() & (1 << gx_prog::spell::tally::OPPONENTS_ATTACKED) != 0);
    let changing = part != Part::Taps
        && (prog.history_watches().iter()).any(gx_prog::spell::tally::changing_attack);
    let players = keeps_players(part, prog);
    let mut seen = 0u8;
    let mut spared = false;
    for i in from..n {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        let declared = c.flags & combat_flag::ENTERED == 0;
        if !declared || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let rows = 2 + usize::from(memory) + usize::from(players);
        if part == Part::Book && k + rows > cx.env.staged.len() {
            return Ok((k, i));
        }
        let slot = ObjRef::from_u32(c.obj).slot as usize;
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        let vigilant = u.any(kw::VIGILANCE) && !vigilance_point(&mut spared);
        // Engine point (CR 508.1f): wrong, the attackers stay untapped.
        if !gx_state::mutant::on("attackers-stay-untapped")
            && part != Part::Book
            && u.status & status::TAPPED == 0
            && !vigilant
        {
            stage(cx, k, Event::tap(0, c.obj))?;
            k += 1;
        }
        if part == Part::Taps {
            continue;
        }
        // CR 508.7a: the player it was declared against, kept for the combat.
        if let Some(ev) = super::declared::designation(c.obj, c.declared_target) {
            stage(cx, k, ev)?;
            k += 1;
        }
        // CR 603.2, 508.1: per-object this-turn count of declared attacks.
        k = super::attack_count::stage_count(cx, k, c.obj, changing)?;
        // CR 508.1, 508.6: whom it attacks, kept for the turn in a program that asks.
        if memory || players {
            let kept = (memory.then_some(&mut seen), players);
            k = stage_kept(cx, k, (c.obj, c.declared_target), kept)?;
        }
    }
    Ok((k, n))
}

/// Whether the program asks whom a creature attacked this turn (CR 508.6): "a player it has already attacked".
fn keeps_players(part: Part, prog: &dyn gx_view::derive::Program) -> bool {
    part != Part::Taps
        && prog.side_flags() & gx_prog::side::flag(gx_prog::side::ATTACKED_PLAYERS) != 0
}

/// Stages what the declaration of attacker `obj` against `target` leaves behind for the turn: the seat it attacks,
/// for a "been attacked this step" cast restriction (`seen`, [`stage_memory`]), and with `players` whom the creature
/// itself attacked ([`super::declared::remembered`]).
#[cold]
#[inline(never)]
fn stage_kept<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut k: usize,
    (obj, target): (u32, u32),
    (seen, players): (Option<&mut u8>, bool),
) -> Result<usize, StepError> {
    if let Some(seen) = seen {
        k = stage_memory(cx, k, (obj, target), seen)?;
    }
    if players && let Some(ev) = super::declared::remembered(cx.g, obj, target) {
        stage(cx, k, ev)?;
        k += 1;
    }
    Ok(k)
}

/// Stages the declaration's memory row of attacker `obj` at slot `k`
/// ([`super::declared::memory`]), returning the next slot index. One row a
/// seat is enough, so the seats in `seen` stage no second one. Cold: only a
/// program with such a restriction reaches it.
#[cold]
#[inline(never)]
fn stage_memory<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    k: usize,
    (obj, target): (u32, u32),
    seen: &mut u8,
) -> Result<usize, StepError> {
    let bit = 1u8.checked_shl(target).unwrap_or(0);
    // Engine point: the first attacked seat is the only one remembered.
    let one = gx_state::mutant::on("attacked-memory-one-seat") && *seen != 0;
    if *seen & bit != 0 || one {
        return Ok(k);
    }
    *seen |= bit;
    let step = cx.g.regions().turn_plan.step_no;
    match super::declared::memory(obj, target, step) {
        Some(ev) => {
            stage(cx, k, ev)?;
            Ok(k + 1)
        }
        None => Ok(k),
    }
}

/// Engine point (CR 702.20b): wrong, only the first attacker with vigilance
/// stays untapped; `spared` says one already did. Debug builds only.
#[cold]
fn vigilance_point(spared: &mut bool) -> bool {
    if !gx_state::mutant::on("vigilance-spares-only-the-first") {
        return false;
    }
    core::mem::replace(spared, true)
}
