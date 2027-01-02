//! `gx-scenario::run::engine::mutant::cr2_choose`: the wrong engines of the
//! wave-2 `choose` lane. Each reads a card's routine wrongly in
//! `program::cr2_choose` (a fixture, never a game); only this group's
//! mutations are active while one of them is.

use super::super::{Game, Layout};
use super::Before;
use crate::run::Refusal;
use core::mem::offset_of;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use std::any::Any;

group! {
    Cr2Choose;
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
    /// A cast that is taken back leaves a permanent given up for its mana in the graveyard (CR 734.1: the
    /// mana abilities activated for it are reversed too).
    TakenBackKeepsGivenUp,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ApnapStartsLate, &["121.2c", "701.55d"]),
    (M::OptionalForced, &["121.3", "121.3a"]),
    (M::VoteSkipsStarter, &["701.38", "701.38a"]),
    (M::ChoiceIgnored, &["701.55", "701.55a"]),
    (M::SecondModeDropped, &["700.2d"]),
    (M::CopyLosesModes, &["700.2g"]),
    (M::IllegalActionKeepsCard, &["734.1", "734.2"]),
];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TakenBackKeepsGivenUp,
    &["601.6"],
    &["a-cast-taken-back-after-a-sacrifice-mana-trigger-undoes-both-mana"],
)];

impl super::hooks::Hooks for M {
    /// [`M::OptionalForced`]: `op DRAW ... may` draws without asking its
    /// seat (the card-table routines are rewritten in `program::cr2_choose`).
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::OptionalForced if code == Opcode::Draw => {
                let op = Instr::new(code, Arg::Reg(0), Arg::Reg(1), Arg::None)
                    .encode()
                    .ok()?;
                g.exec(regs[0] as u8, *regs, &[op, Op::ZERO]).ok()?.ok()?;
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
        let z = gx_state::zone::stack(g.n());
        let (stack, zones) = {
            let r = g.g.regions();
            let stack =
                gx_state::zone::header_of(r.index, z).map_or(0, |h| r.zones[h].len as usize);
            // The two wrong reversals need every slot's zone: the rollback
            // moves the cards back, and this group's hook plan takes no zone
            // snapshot of its own.
            let zones = matches!(self, M::IllegalActionKeepsCard | M::TakenBackKeepsGivenUp)
                .then(|| r.slots.iter().map(|s| s.zone).collect::<Vec<u8>>());
            (stack, zones)
        };
        Some(Box::new(Saved { stack, zones }))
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
        if self == M::TakenBackKeepsGivenUp
            && let Some(s) = saved
        {
            keep_given_up(g, s)?;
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
    /// Every slot's zone before the action (the two wrong reversals only).
    zones: Option<Vec<u8>>,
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

/// [`M::TakenBackKeepsGivenUp`]: where an action took a card from the stack back to a hand, each permanent it
/// brought back from a graveyard goes there again (CR 734.1 broken).
fn keep_given_up<G: Layout>(g: &mut Game<G>, s: &Saved) -> Result<(), Refusal> {
    let Some(zones) = &s.zones else {
        return Ok(());
    };
    let seats = g.n().max(1);
    let stack = zone::stack(g.n());
    let now: Vec<u8> = g.g.regions().slots.iter().map(|x| x.zone).collect();
    let moved = || zones.iter().copied().zip(now.iter().copied());
    if !moved().any(|(old, new)| old == stack && (0..seats).any(|p| new == zone::hand(p))) {
        return Ok(());
    }
    for (si, (old, new)) in moved().enumerate() {
        if new == zone::battlefield(seats) && (0..seats).any(|p| old == zone::graveyard(p)) {
            g.move_slot_dirty(si, new, old, zone::Pos::Top)?;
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
        let file = "734/an-illegal-cast-is-reversed-and-its-payments-undone.scn";
        let (msg, line) = killed("IllegalActionKeepsCard", file);
        let board = ledger::root().expect("repo root").join("scenarios").join(file);
        let text = std::fs::read_to_string(board).expect("the board");
        let told = text.lines().nth(line as usize - 1);
        assert_eq!(told, Some("zone @jab hand"), "{msg}");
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
