//! `gx-core::exec` `ENTER_BLOCKING` (CR 506.3e, 509.4, 509.4a, 509.4b): puts a
//! creature onto the battlefield blocking an attacking creature without
//! declaring it as a blocker.
//!
//! - `ENTER_BLOCKING creature, attacker` stages a `DeclareBlocker` row with the
//!   `entered` flag (`flags = 2`, bit 1; `03-events-journal.md`) when:
//!   - `creature` is a live, phased-in battlefield creature (and no battle,
//!     CR 506.3a, 506.3f) that is not attacking and not already paired with
//!     `attacker`;
//!   - `attacker` is a live, phased-in battlefield attacking creature with an
//!     `ATTACKER` combatant row (CR 509.4a);
//!   - `attacker` is attacking `creature`'s layer-2 controller, a live
//!     planeswalker that player controls, or a live battle that player protects
//!     (CR 506.3e, 310.9c).
//! - `ENTER_BLOCKING -, attacker, #1` says it of what the ops after it make: a marker behind their rows
//!   (`act::joins`) puts them onto the block as they enter. The creatures of one batch need it: they are not
//!   there before it closes.
//! - Blocking requirements and restrictions (tapped status, flying, menace,
//!   "can't block", etc.) are not checked (CR 509.4b).
//! - Because `DeclareBlocker` carries the `entered` flag, `fold_declare_blocker`
//!   sets `row_flag::ENTERED`, leaves `header_flag::BLOCKERS` clear, and
//!   `trigger::program` does not fire "whenever [creature] blocks" triggers
//!   (CR 509.4).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: runs only when `ENTER_BLOCKING` executes; zero cost otherwise.

use gx_state::event::emit::combat_role;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::{Exec, ExecError, SEAT_LIMIT, derive_err, live};
use super::At;
use crate::control::combat::{self, ty};
use gx_prog::op::Arg;

/// `DeclareBlocker` `flags` bit 1: entered blocking, not declared (CR 509.4).
const ENTERED_BLOCKER: u8 = 2;
/// `DeclareBlocker` `flags` bit 2: the attacker becomes blocked, no blocker.
pub(super) const BECOME_BLOCKED: u8 = 4;
pub(super) use combat::count::{blockers_changed, live_blocker_count};

impl Exec<'_> {
    /// `ENTER_BLOCKING creature, attacker` (CR 506.3e, 509.4, 509.4a, 509.4b).
    pub(super) fn enter_blocking_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, c] = at.ins.args;
        if matches!(c, Arg::Imm(_)) {
            return self.next_blocks(g, at);
        }
        let (Some(o), Some(atk)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return Ok(());
        };
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let flags = self.work.derive.prog.side_flags();
        for ev in entered_blocker(g, d, (o, atk), flags).into_iter().flatten() {
            self.stage(ev, pc)?;
        }
        Ok(())
    }

    /// `ENTER_BLOCKING -, attacker, #NEXT` (CR 509.4): what the ops after it put onto the battlefield in this
    /// batch blocks `attacker` as it enters, until the next op of this kind.
    #[cold]
    #[inline(never)]
    fn next_blocks<G: EmitStore>(&mut self, g: &mut G, at: &At<'_, '_>) -> Result<(), ExecError> {
        if self.arriving.kind != 0 {
            self.mark_arrivals(g);
        }
        self.arriving = Event::ZERO;
        let atk = self.val(at.routine, at.ins.args[1], at.pc, at.ins.op)?;
        // Engine point (CR 509.4): what a batch makes enters without blocking.
        let dropped = gx_state::mutant::on("batch-blocker-dropped");
        if let Some(atk) = atk.filter(|&a| !dropped && attacker_row(g, a).is_some()) {
            self.arriving = crate::act::joins::blocks(atk);
        }
        Ok(())
    }
}

/// The rows that put creature `o`, on the battlefield, onto the block of `atk` without declaring it, none
/// for one that enters but never blocks (CR 506.3, 509.4).
/// Caller pulled `ViewId::Chars`.
pub(crate) fn entered_blocker<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    (o, atk): (u32, u32),
    flags: u32,
) -> [Option<Event>; 3]
where
    G::Derived: Buffer,
{
    let [block, count] = pair(g, d, o, atk).unwrap_or([None; 2]);
    let noted = block.and_then(|b| combat::history::made_blocked(g, flags, b.b));
    [block, count, noted]
}

/// [`entered_blocker`], with `None` for no block.
fn pair<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    o: u32,
    atk: u32,
) -> Option<[Option<Event>; 2]>
where
    G::Derived: Buffer,
{
    let (si, ai) = (live(g, o)?, live(g, atk)?);
    // Engine point (CR 509.4a): a creature that is not attacking is blocked too,
    // as the first attacker.
    let wrong = gx_state::mutant::on("non-attacker-blocked");
    let found = attacker_row(g, atk).or_else(|| wrong.then(|| first_attacker(g)).flatten());
    let (arow, target) = found?;
    let atk = if wrong {
        g.regions().combatants.get(arow).map_or(atk, |c| c.obj)
    } else {
        atk
    };
    if already_paired(g, o, arow) {
        return None;
    }
    let bf = zone::battlefield(g.regions().n);
    if !on_field_phased_in(g, ai, bf) || !on_field_phased_in(g, si, bf) {
        return None;
    }
    let st = g.regions().slots.get(si).map_or(0, |s| s.status);
    if st & status::ATTACKING != 0 {
        return None;
    }
    let (ctl, types) = chars_ctl_types(d, si)?;
    // CR 506.3, 506.3a, 506.3f/g: a creature (and no battle) may block.
    // Engine point (CR 506.3g): a creature battle may be made to block.
    let battle = types & ty::BATTLE != 0 && !gx_state::mutant::on("battle-creature-blocks");
    if types & ty::CREATURE == 0 || battle {
        return None;
    }
    // CR 506.3e, 310.9c: attacker must be attacking blocker's controller,
    // a planeswalker that player controls, or a battle that player protects.
    // Engine point (CR 506.3e): a creature blocks an attacker that is not
    // attacking its controller.
    if attacked_seat(g, (arow, target), bf) != Some(ctl)
        && !crate::control::combat::foreign_blocker_blocks()
    {
        return None;
    }
    // Engine point (CR 509.4b): a creature put onto the block never blocks.
    if gx_state::mutant::on("entered-blocker-dropped") {
        return None;
    }
    let before = live_blocker_count(g, arow);
    let block = Event::new(K::DeclareBlocker, 0)
        .with_a(o)
        .with_b(atk)
        .with_flags(ENTERED_BLOCKER);
    // CR 509.3e: an effect that adds a blocker can trigger a count ability.
    let seat = crate::control::step::active(g);
    // Engine point (CR 509.3e): the added blocker stages no count row.
    let count = (!gx_state::mutant::on("entered-blocker-count-unstaged"))
        .then(|| blockers_changed(atk, before, before + 1, seat));
    Some([Some(block), count])
}

impl Exec<'_> {
    /// `BECOME_BLOCKED attacker` (CR 509.1h, 509.3c): a live attacker nothing
    /// blocks becomes a blocked creature, with no blocker declared. An attacker
    /// that is already blocked, or is not attacking, is left alone (CR 608.2b).
    pub(super) fn become_blocked_step<G: EmitStore>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let Some(atk) = self.val(at.routine, at.ins.args[0], pc, op)? else {
            return Ok(());
        };
        if live(g, atk).is_none() {
            return Ok(());
        }
        let Some((arow, _)) = attacker_row(g, atk) else {
            return Ok(());
        };
        // CR 702.22i: one member of an attacking band made blocked blocks the
        // whole band; each member not yet blocked becomes blocked.
        let (nr, seat) = (combat::n_rows(g), crate::control::step::active(g));
        let band = g
            .regions()
            .combatants
            .get(arow)
            .map_or(0, |c| c.bits_band & 0xF);
        // Engine point (CR 702.22i): the effect blocks the named member only.
        let band = if gx_state::mutant::on("band-blocked-not-spread") {
            0
        } else {
            band
        };
        for r in 0..nr {
            let Some(m) = g.regions().combatants.get(r).copied() else {
                continue;
            };
            let mate = r == arow || (band != 0 && m.bits_band & 0xF == band);
            if !mate
                || m.flags & combat_role::MASK != combat_role::ATTACKER
                || m.flags & gx_state::event::emit::combat_flag::BLOCKED != 0
            {
                continue;
            }
            self.stage(
                Event::new(K::DeclareBlocker, 0)
                    .with_a(m.obj)
                    .with_flags(BECOME_BLOCKED),
                pc,
            )?;
            // CR 509.3c: "becomes blocked" also hears a block an effect makes; the
            // count row names one blocker for the attacker's own row.
            // Engine point (CR 509.3c): the effect announces nothing.
            if !gx_state::mutant::on("become-blocked-unannounced") {
                self.stage(blockers_changed(m.obj, 0, 1, seat), pc)?;
            }
            let flags = self.work.derive.prog.side_flags();
            if let Some(ev) = combat::history::made_blocked(g, flags, m.obj) {
                self.stage(ev, pc)?;
            }
        }
        Ok(())
    }
}

/// The combatant row index and attack target of live attacker `atk` (CR 509.4a).
fn attacker_row<G: EmitStore>(g: &mut G, atk: u32) -> Option<(usize, u32)> {
    let n = combat::n_rows(g);
    let r = g.regions();
    r.combatants
        .get(..n)?
        .iter()
        .enumerate()
        .find(|(_, c)| c.obj == atk && c.flags & combat_role::MASK == combat_role::ATTACKER)
        .map(|(i, c)| (i, c.target))
}

/// The first attacker's combatant row and attack target (an engine point only).
fn first_attacker<G: EmitStore>(g: &mut G) -> Option<(usize, u32)> {
    let n = combat::n_rows(g);
    g.regions()
        .combatants
        .get(..n)?
        .iter()
        .enumerate()
        .find(|(_, c)| c.obj != 0 && c.flags & combat_role::MASK == combat_role::ATTACKER)
        .map(|(i, c)| (i, c.target))
}

/// Whether `o` already has a block pair against attacker row `arow`.
fn already_paired<G: EmitStore>(g: &mut G, o: u32, arow: usize) -> bool {
    let nr = combat::n_rows(g);
    let np = combat::n_pairs(g);
    let r = g.regions();
    let Some(brow) = r
        .combatants
        .get(..nr)
        .and_then(|cs| cs.iter().position(|c| c.obj == o))
    else {
        return false;
    };
    r.block_pairs.get(..np).is_some_and(|ps| {
        ps.iter()
            .any(|p| usize::from(p.blocker) == brow && usize::from(p.attacker) == arow)
    })
}

/// Whether slot `si` is on battlefield `bf` and phased in.
fn on_field_phased_in<G: EmitStore>(g: &mut G, si: usize, bf: u8) -> bool {
    g.regions()
        .slots
        .get(si)
        .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0)
}

/// Layer-2 controller and layer-4 card types of slot `si` from fresh `chars`.
fn chars_ctl_types<D: Buffer>(d: &D, si: usize) -> Option<(u8, u16)> {
    let v = d.view();
    let e = gx_view::chars::get(&v, si)?;
    Some((e.controller(), gx_view::chars::types(&e)))
}

/// The seat that attacker row `arow`, whose target is `target`, attacks (CR 506.3e, 310.9c): its
/// defending player, while the planeswalker or battle it attacks is still attacked and phased in.
fn attacked_seat<G: EmitStore>(g: &mut G, (arow, target): (usize, u32), bf: u8) -> Option<u8> {
    if target >= SEAT_LIMIT {
        let ti = live(g, target)?;
        if !on_field_phased_in(g, ti, bf) || !combat::defended::is_attacked(&g.regions(), target) {
            return None;
        }
    }
    combat::defended_of(g, u16::try_from(arow).ok()?)
}

/// The attackers that blocker `o` blocks, each as `(attacker object, its live
/// blocker count)` (CR 509.3e): what a removal of `o` from combat changes.
/// A blocker blocks at most four attackers here, in pair order.
pub(super) fn blocked_by<G: EmitStore>(g: &mut G, o: u32) -> [Option<(u32, u32)>; 4] {
    let (nr, np) = (combat::n_rows(g), combat::n_pairs(g));
    let mut rows = [u16::MAX; 4];
    {
        let r = g.regions();
        let cs = r.combatants.get(..nr).unwrap_or(&[]);
        if let Some(brow) = cs.iter().position(|c| c.obj == o) {
            let ps = r.block_pairs.get(..np).unwrap_or(&[]);
            let mine = ps.iter().filter(|p| usize::from(p.blocker) == brow);
            for (slot, p) in rows.iter_mut().zip(mine) {
                *slot = p.attacker;
            }
        }
    }
    rows.map(|a| {
        let obj = g.regions().combatants.get(usize::from(a))?.obj;
        Some((obj, live_blocker_count(g, usize::from(a))))
    })
}
