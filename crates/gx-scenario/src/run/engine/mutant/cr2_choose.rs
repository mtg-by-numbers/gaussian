//! `gx-scenario::run::engine::mutant::cr2_choose`: the wrong engines of the
//! wave-2 `choose` lane. Each reads a card's routine wrongly in
//! `program::cr2_choose` (a fixture, never a game); only this group's
//! mutations are active while one of them is.

use super::super::{Counts, Game, Layout, ScenarioTape};
use super::Before;
use crate::run::Refusal;
use core::mem::offset_of;
use gx_core::control::{Ctx, FrameKind, game};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::journal::Full;
use gx_state::store::d04_control_stack::FrameGame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use std::any::Any;

group! {
    Cr2Choose;
    /// `CHOOSE_OBJ` asks the first seat alone: the other seats never choose
    /// (CR 101.4: every player chooses, the active player first).
    ApnapOneSeat,
    /// An optional step runs without asking its controller (CR 121.3, 608.2d).
    OptionalForced,
    /// A vote leaves out the player who started it: every other seat votes
    /// (CR 701.38a: each player votes, starting with a specified player).
    VoteSkipsStarter,
    /// A choice between two options is ignored: the first is always
    /// performed (CR 701.55a: the chosen option is performed).
    ChoiceIgnored,
    /// A spell's choices and draws start one seat after the active seat, as
    /// if the next seat in turn order were the active player (CR 121.2c, 101.4).
    ApnapStartsLate,
    /// A starting-game choice (the mulligan bottoms) is asked of the seat
    /// after the one whose turn it is (CR 101.4e).
    StartChoiceAskedLate,
    /// A seat's two choices at one time land in each other's place: the
    /// first pick is used as the second (CR 101.4c).
    ChoicesSwapped,
    /// Moving the top card of a library into a hand is treated as drawing it,
    /// emitting `Draw` and firing draw triggers (CR 121.5).
    MoveToHandIsDraw,
    /// A modal spell's stack object keeps only its first chosen mode: every
    /// mode chosen after it is dropped from the mode word, so it neither
    /// resolves nor is recorded (CR 700.2d: a mode is chosen at most once and
    /// a repeated mode is a separate instance, so the spell has every mode
    /// chosen for it; 700.2 is the title, and this row names only the subrule).
    SecondModeDropped,
    /// A copy of a modal spell keeps no modes: its mode word is cleared, so
    /// the copy resolves with nothing (CR 700.2g: a copy keeps the modes
    /// chosen for the original).
    CopyLosesModes,
    /// A cast whose payment fails is not reversed: the card the rollback took
    /// off the stack goes back on it (CR 734.1: an illegal action is reversed
    /// entirely; 734.2: the proposing seat keeps priority).
    IllegalActionKeepsCard,
    /// A step's end leaves each seat's mana pool as it was: unspent mana stays
    /// in the pool across the step boundary (CR 703.4q: mana pools empty as
    /// each step and phase ends). Hosted in this group because only its
    /// `before`/`after` hooks carry a snapshot to restore from.
    ManaKeptAcrossSteps,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ApnapOneSeat, &["101.4a"]),
    (M::ApnapStartsLate, &["121.2c", "701.55d"]),
    (M::StartChoiceAskedLate, &["101.4e"]),
    (M::ChoicesSwapped, &["101.4c"]),
    (M::OptionalForced, &["121.3", "121.3a"]),
    (M::MoveToHandIsDraw, &["121.5"]),
    (M::VoteSkipsStarter, &["701.38", "701.38a"]),
    (M::ChoiceIgnored, &["701.55", "701.55a"]),
    (M::SecondModeDropped, &["700.2d"]),
    (M::CopyLosesModes, &["700.2g"]),
    (M::IllegalActionKeepsCard, &["734.1", "734.2"]),
    (M::ManaKeptAcrossSteps, &["703.4q"]),
];

impl super::hooks::Hooks for M {
    /// [`M::OptionalForced`]: `op DRAW ... may` draws without asking its
    /// seat (the card-table routines are rewritten in `program::cr2_choose`).
    /// [`M::MoveToHandIsDraw`]: `op MOVE` on the top card of its owner's
    /// library runs `DRAW` for that seat instead (CR 121.5).
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::OptionalForced if code == Opcode::Draw => {
                let op = Instr::new(code, Arg::Reg(0), Arg::Reg(1), Arg::None)
                    .encode()
                    .ok()?;
                g.exec(regs[0] as u8, *regs, &[op, Op::ZERO]).ok()?.ok()?;
                Some(1)
            }
            M::MoveToHandIsDraw if code == Opcode::Move => {
                let obj = ObjRef::from_u32(regs[0]);
                let owner = {
                    let r = g.g.regions();
                    let si = store::resolve(r.slots, obj)?;
                    let owner = usize::from(r.slots.get(usize::from(si))?.owner());
                    let top = zone::segment(r.order, r.zones, r.index, zone::library(owner))
                        .first()
                        .copied();
                    (top == Some(si)).then_some(owner)?
                };
                let draw = Instr::new(Opcode::Draw, Arg::Reg(0), Arg::Reg(1), Arg::None)
                    .encode()
                    .ok()?;
                let mut draw_regs = [0u32; 8];
                draw_regs[0] = owner as u32;
                draw_regs[1] = 1;
                g.exec(owner as u8, draw_regs, &[draw, Op::ZERO]).ok()?.ok()?;
                Some(1)
            }
            _ => None,
        }
    }

    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        if self == M::StartChoiceAskedLate {
            let _ = start_late(g);
        }
        let z = gx_state::zone::stack(g.n());
        let (stack, zones, pools) = {
            let r = g.g.regions();
            let stack =
                gx_state::zone::header_of(r.index, z).map_or(0, |h| r.zones[h].len as usize);
            // `IllegalActionKeepsCard` needs every slot's zone: the rollback
            // moves the card back to its owner's hand, and this group's hook
            // plan takes no zone snapshot of its own.
            let zones = (self == M::IllegalActionKeepsCard)
                .then(|| r.slots.iter().map(|s| s.zone).collect::<Vec<u8>>());
            let pools = (self == M::ManaKeptAcrossSteps).then(|| {
                let n = g.seats as usize;
                r.seats.iter().take(n).map(|s| s.mana_pool).collect()
            });
            (stack, zones, pools)
        };
        Some(Box::new(Saved {
            stack,
            zones,
            pools,
        }))
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::SecondModeDropped {
            first_mode_kept(g);
        }
        if self == M::CopyLosesModes {
            copies_lose_modes(g);
        }
        let saved = saved.and_then(|s| s.downcast_ref::<Saved>());
        if self == M::IllegalActionKeepsCard
            && let Some(s) = saved
        {
            keep_rolled_back_card(g, s)?;
        }
        if self == M::ManaKeptAcrossSteps
            && let Some(s) = saved
        {
            mana_kept_across_steps(g, s, _b)?;
        }
        let was = saved.map(|s| s.stack);
        let seats = g.n().max(1) as u8;
        // Once, in the action that puts the first object on the stack.
        if self == M::ApnapStartsLate {
            let z = gx_state::zone::stack(g.n());
            let p = g.g.regions();
            let now = gx_state::zone::header_of(p.index, z).map_or(0, |h| p.zones[h].len as usize);
            if was == Some(0) && now > 0 {
                p.turn_plan.active = (p.turn_plan.active + 1) % seats;
                if let Some(a) = p.header.seat_fields.get_mut(offset_of!(SeatHeader, active)) {
                    *a = (*a + 1) % seats;
                }
            }
        }
        Ok(())
    }
}

/// What this group's `before` hook kept for its `after` hook.
struct Saved {
    /// Stack objects before the action.
    stack: usize,
    /// Every slot's zone before the action (`IllegalActionKeepsCard` only).
    zones: Option<Vec<u8>>,
    /// Each seat's mana pool before the action (`ManaKeptAcrossSteps` only).
    pools: Option<Vec<[u8; 64]>>,
}

/// [`M::IllegalActionKeepsCard`]: a card the rollback returned from the stack
/// to a hand goes back on the stack, so the illegal cast is not reversed
/// (CR 734.1: the illegal action is reversed entirely).
fn keep_rolled_back_card<G: Layout>(g: &mut Game<G>, s: &Saved) -> Result<(), Refusal> {
    let Some(zones) = &s.zones else {
        return Ok(());
    };
    let n = g.n();
    let stack = zone::stack(n);
    for (si, old) in zones.iter().copied().enumerate() {
        let Some(now) = g.g.regions().slots.get(si).map(|x| x.zone) else {
            continue;
        };
        let to_hand = (0..g.n().max(1)).any(|seat| now == zone::hand(seat));
        if old == stack && to_hand {
            g.move_slot_dirty(si, now, stack, gx_state::zone::Pos::Top)?;
        }
    }
    Ok(())
}

/// [`M::SecondModeDropped`]: every stack object's mode word keeps its lowest
/// chosen mode and loses the rest (CR 700.2, 700.2d broken).
fn first_mode_kept<G: Layout>(g: &mut Game<G>) {
    let slots = g.g.regions().slots.len();
    for si in 0..slots {
        let Some(at) = g.g.regions().slots.get(si).map(|s| s.choice_at) else {
            continue;
        };
        let Some((first, _)) = gx_state::event::stack_word::run(at) else {
            continue;
        };
        let r = g.g.regions();
        let Some(w) = r.choices.get_mut(first) else {
            continue;
        };
        if *w != 0 {
            *w = 1 << w.trailing_zeros();
        }
    }
}

/// [`M::CopyLosesModes`]: every copy on the stack loses the modes chosen for
/// the spell it copies (CR 700.2g broken).
fn copies_lose_modes<G: Layout>(g: &mut Game<G>) {
    let slots = g.g.regions().slots.len();
    for si in 0..slots {
        let Some((at, copy)) = g
            .g
            .regions()
            .slots
            .get(si)
            .map(|s| (s.choice_at, s.status & gx_state::zone::status::COPY != 0))
        else {
            continue;
        };
        if !copy {
            continue;
        }
        let Some((first, _)) = gx_state::event::stack_word::run(at) else {
            continue;
        };
        if let Some(w) = g.g.regions().choices.get_mut(first) {
            *w = 0;
        }
    }
}

/// [`M::ManaKeptAcrossSteps`]: a step boundary leaves each seat's mana pool
/// as the snapshot before the action had it (CR 703.4q broken).
fn mana_kept_across_steps<G: Layout>(
    g: &mut Game<G>,
    s: &Saved,
    b: &Before,
) -> Result<(), Refusal> {
    let Some(pools) = &s.pools else {
        return Ok(());
    };
    if g.g.regions().turn_plan.step_no == b.step_no {
        return Ok(());
    }
    let mut restored = 0u8;
    {
        let r = g.g.regions();
        for (seat, saved) in pools.iter().enumerate() {
            if saved.iter().any(|&v| v != 0)
                && let Some(s) = r.seats.get_mut(seat)
                && s.mana_pool != *saved
            {
                s.mana_pool = *saved;
                restored |= 1 << seat;
            }
        }
    }
    let seats = g.seats;
    for seat in 0..seats {
        if restored & (1 << seat) != 0 {
            g.touched(None, Some(usize::from(seat)), gx_state::event::facet::POOL);
        }
    }
    Ok(())
}

/// Before the last seat's keep ends the mulligans: the starting seat moves
/// on one seat, so the bottoms are asked from the wrong seat (CR 101.4e).
fn start_late<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let n = g.n().max(1) as u64;
    g.control(|g, d, log, env| {
        let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
        let Some(f) = cx.top() else { return Ok(()) };
        if f.kind != FrameKind::Game || f.pc != game::pc::MULLIGAN {
            return Ok(());
        }
        let at = f.at as usize;
        let live = cx.live_mask();
        let kept = cx.read(at + offset_of!(FrameGame, reserve), 1) as u8 & live;
        if kept.count_ones() + 1 == live.count_ones() {
            let start = cx.read(at + offset_of!(FrameGame, start), 1);
            cx.set(at + offset_of!(FrameGame, start), 1, (start + 1) % n)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// The scenario a wrong engine of this batch must kill, and the `[expect]`
    /// line it dies on.
    fn killed(name: &str, file: &str) -> (String, u32) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} not registered"));
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{name}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{name}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].msg.clone(), ps[0].line)
    }

    /// CR 700.2: a modal spell's stack object has both modes chosen for it, so
    /// both happen, and a copy of it keeps them (700.2g).
    #[test]
    fn a_modal_spell_keeps_every_mode_chosen() {
        let (msg, line) = killed("SecondModeDropped", "700/choose-two-modes.scn");
        assert_eq!(line, 51, "{msg}");
        assert_eq!(msg, "expected Mode(\"rite\", 10), engine has mode mask 0b10");
        let (msg, line) =
            killed("CopyLosesModes", "700/a-mode-may-not-be-chosen-twice-unless-it-says-so.scn");
        assert_eq!(line, 81, "{msg}");
        assert_eq!(msg, "expected Count(Seat(0), Hand, 2), engine has count 1");
    }

    /// CR 734.1: an illegal cast is reversed entirely, the card back in hand.
    #[test]
    fn an_illegal_cast_is_reversed() {
        let (msg, line) = killed(
            "IllegalActionKeepsCard",
            "734/an-illegal-cast-is-reversed-and-its-payments-undone.scn",
        );
        assert_eq!(line, 28, "{msg}");
        assert_eq!(msg, "expected Zone(\"jab\", Hand), engine has zone Some(Stack)");
    }

    /// CR 703.4q: unspent mana empties as the step ends.
    #[test]
    fn unspent_mana_empties_at_the_end_of_a_step() {
        let (msg, line) = killed(
            "ManaKeptAcrossSteps",
            "703/untap-and-cleanup-use-no-stack-and-no-priority.scn",
        );
        assert_eq!(line, 38, "{msg}");
        assert_eq!(msg, "expected Pool(Seat(0), 0), engine has pool 1");
    }
}
