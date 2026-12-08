//! `gx-scenario::run::engine::mutant::life`: the mutations of life totals (CR 119.3, 119.5, 800.4i),
//! of a prevented loss (CR 101.2), of a departed seat's draw and counters
//! (CR 800.4a, 101.3) and of a phased-out permanent being moved (CR 702.26b).
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use core::mem::offset_of;
use gx_prog::op::Opcode;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

group! {
    Life;
    /// A life gain or loss changes no life total; its event still happens (CR 119.3).
    LifeUnchanged,
    /// Setting a life total writes it, with no loss or gain event (CR 119.5).
    SetLifeSilent,
    /// A departed seat's life total still moves: a life gain or loss on a seat that left the game happens (CR 800.4i).
    DepartedLifeMoves,
    /// A departed seat's life total reads 0 instead of last-known life (CR 800.4i).
    DepartedLifeReadsZero,
    /// A departed seat's life total is still set, or exchanged with a live
    /// seat's (CR 800.4i).
    DepartedLifeSetOrExchanged,
    /// `LOSE_GAME` on a seat a "can't lose" effect protects still ends the
    /// game, every other live seat winning: the half-departure the op once
    /// committed (CR 101.2).
    PreventedLossStillEnds,
    /// `DRAW`, `ADD_COUNTERS` and `ADD_MANA` on a departed seat act on it
    /// anyway: the seat draws (from an empty library), takes the counters and
    /// gets the mana (CR 800.4a, 101.3).
    DepartedSeatActs,
    /// A `DESTROY` or `EXILE` of a phased-out permanent moves it anyway, as
    /// though the phased-out permanent existed (CR 702.26b).
    PhasedOutMoved,
    /// A sacrifice moves a permanent whichever seat controls it, so a seat
    /// sacrifices another seat's permanent (CR 701.21a).
    SacrificeUncontrolled,
    /// A gain of 0 life is a life-gain event: it is logged as `GainLife` and
    /// a "whenever you gain life" ability triggers on it (CR 119.10).
    ZeroGainCounts,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::LifeUnchanged, &["119.3"]),
    (M::SetLifeSilent, &["119.5"]),
    (M::ZeroGainCounts, &["119.10"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DepartedLifeMoves,
        &["800.4i"],
        &["a-departed-seat-gains-no-life"],
    ),
    (
        M::DepartedLifeReadsZero,
        &["800.4i"],
        &["a-departed-seat-reports-last-known-life"],
    ),
    (
        M::DepartedLifeSetOrExchanged,
        &["800.4i"],
        &["a-departed-seat-life-is-not-set-or-exchanged"],
    ),
    (
        M::PreventedLossStillEnds,
        &["101.2"],
        &["a-seat-that-cannot-lose-keeps-everything"],
    ),
    (
        M::DepartedSeatActs,
        &["101.3"],
        &["a-departed-seat-draws-nothing-and-gets-no-counters-or-mana"],
    ),
    (
        M::PhasedOutMoved,
        &["702.26b"],
        &["a-phased-out-permanent-is-not-destroyed-or-exiled"],
    ),
    (
        M::SacrificeUncontrolled,
        &["701.21a"],
        &["a-seat-sacrifices-only-a-permanent-it-controls"],
    ),
];

impl Mutation {
    /// A routine's text as this group's mutation reads it: under
    /// `DepartedLifeReadsZero`, a `GET` of `prop::LIFE` (`#6`) on the
    /// departed seat (`r0` loaded with `#1`) reads `0` instead of its
    /// last-known life total (CR 800.4i).
    pub(in crate::run::engine) fn life_text(self, t: &str) -> Option<String> {
        if self == Self::DepartedLifeReadsZero && t.contains("LOAD r0, #1; GET r1, r0, #6;") {
            Some(t.replace("GET r1, r0, #6", "LOAD r1, #0"))
        } else if self == Self::SacrificeUncontrolled && t.contains("SACRIFICE r0") {
            // CR 701.21a broken: a destroy has no controller check, so the
            // spell moves a permanent whichever seat controls it.
            Some(t.replace("SACRIFICE r0", "DESTROY r0"))
        } else {
            None
        }
    }
}

impl<G: Layout> Game<G> {
    /// Runs an `op` the mutation replaces: `Some` when it did, instead of `exec`.
    pub(in crate::run::engine) fn mutate_op(&mut self, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        match (self.mutation, code) {
            (Mutation::SetLifeSilent, Opcode::SetLife) => {
                let seat = usize::try_from(regs[0]).ok()?;
                let life = regs[1] as i32;
                self.set_life(seat, life);
                Some(1)
            }
            (Mutation::DepartedLifeSetOrExchanged, Opcode::SetLife | Opcode::ExchangeLife) => {
                self.departed_life_op(code, regs)
            }
            (Mutation::DepartedLifeMoves, Opcode::GainLife | Opcode::LoseLife) => {
                let s = u8::try_from(regs[0]).ok()?;
                if s >= self.seats || s >= 8 {
                    return None;
                }
                let left = self
                    .g
                    .regions()
                    .header.seat_fields
                    .get(offset_of!(SeatHeader, left))
                    .copied()
                    .unwrap_or(0);
                let n = regs[1] as i32;
                if left & (1u8 << s) == 0 || n <= 0 {
                    return None;
                }
                let ev = if code == Opcode::GainLife {
                    Event::gain_life(0, s, n as u32, 0)
                } else {
                    Event::lose_life(0, s, n as u32, 0)
                };
                self.emit(ev).ok()?;
                Some(1)
            }
            // CR 119.10 broken: a gain of 0 is still a gain event, so a
            // "whenever you gain life" ability triggers on it.
            (Mutation::ZeroGainCounts, Opcode::GainLife) if regs[1] == 0 => {
                let s = self.seat_operand(regs[0])?;
                self.emit(Event::gain_life(0, s, 0, 0)).ok()?;
                Some(1)
            }
            (Mutation::PreventedLossStillEnds, Opcode::LoseGame) => {
                self.prevented_loss_ends(regs)
            }
            // CR 800.4a broken: a departed seat still draws a card (its
            // library is empty, so the row names no object).
            (Mutation::DepartedSeatActs, Opcode::Draw) => {
                let s = self.seat_operand(regs[0])?;
                if !self.departed(s) {
                    return None;
                }
                self.emit(Event::draw(0, s, 0)).ok()?;
                Some(1)
            }
            // CR 800.4a broken: a departed seat still takes counters.
            (Mutation::DepartedSeatActs, Opcode::AddCounters) => {
                let s = self.seat_operand(regs[0])?;
                if !self.departed(s) {
                    return None;
                }
                let c = regs[1] | regs[2] << 8;
                self.emit(Event::new(K::AddCounters, 0).with_seat(s).with_c(c))
                    .ok()?;
                Some(1)
            }
            // CR 702.26b broken: a phased-out permanent is destroyed or
            // exiled as though it existed, its own move row and all.
            (Mutation::PhasedOutMoved, Opcode::Destroy | Opcode::Exile) => {
                let o = ObjRef::from_u32(regs[0]);
                let n = self.g.regions().n;
                let owner = {
                    let r = self.g.regions();
                    let s = r.slots.get(usize::from(o.slot))?;
                    if s.incarnation != o.incarnation
                        || s.zone != zone::battlefield(n)
                        || s.status & status::PHASED_OUT == 0
                    {
                        return None;
                    }
                    s.owner()
                };
                let (to, cause) = if code == Opcode::Destroy {
                    (zone::graveyard(usize::from(owner)), Cause::Destroy)
                } else {
                    (zone::exile(n), Cause::Exile)
                };
                self.emit(Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), cause))
                    .ok()?;
                Some(1)
            }
            _ => None,
        }
    }

    /// CR 101.2 broken: a "can't lose" seat still leaves, every other live
    /// seat winning.
    fn prevented_loss_ends(&mut self, regs: &[u32; 8]) -> Option<u32> {
        let s = u8::try_from(regs[0]).ok()?;
        if s >= self.seats || s >= 8 {
            return None;
        }
        let left = self
            .g
            .regions()
            .header
            .seat_fields
            .get(offset_of!(SeatHeader, left))
            .copied()
            .unwrap_or(0);
        let all = ((1u16 << self.seats) - 1) as u8;
        let mask = all & !left & !(1u8 << s);
        self.emit(Event::new(K::GameOver, 0).with_b(u32::from(mask)))
            .ok()?;
        Some(1)
    }

    /// CR 800.4i broken: a departed seat's life is set, or exchanged with a
    /// live seat's, like any live seat's.
    fn departed_life_op(&mut self, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        if code == Opcode::SetLife {
            let s = self.seat_operand(regs[0]).filter(|&s| self.departed(s))?;
            self.set_life(usize::from(s), regs[1] as i32);
            return Some(1);
        }
        let (x, y) = (self.seat_operand(regs[0])?, self.seat_operand(regs[1])?);
        if !self.departed(x) && !self.departed(y) {
            return None;
        }
        let life = |g: &mut Self, s: u8| g.g.regions().seats.get(usize::from(s)).map(|t| t.life);
        let (lx, ly) = (life(self, x)?, life(self, y)?);
        self.set_life(usize::from(x), ly);
        self.set_life(usize::from(y), lx);
        Some(1)
    }

    /// `regs[0]` as the departed-seat mutations read it: a seat operand of
    /// this game, or `None` for an object or a seat past the table.
    fn seat_operand(&self, v: u32) -> Option<u8> {
        let s = u8::try_from(v).ok().filter(|_| v < 0x1_0000)?;
        (s < self.seats && s < 8).then_some(s)
    }

    /// Whether seat `s` has left the game (`13-seat-header.toml`, CR 800.4a).
    fn departed(&mut self, s: u8) -> bool {
        let mask = self
            .g
            .regions()
            .header.seat_fields
            .get(offset_of!(SeatHeader, left))
            .copied()
            .unwrap_or(0);
        mask & (1u8 << s) != 0
    }

    /// After an `op`, under `LifeUnchanged`, every life total is put back.
    pub(super) fn life_after(&mut self, b: &Before) {
        if self.mutation == Mutation::LifeUnchanged && !b.decided {
            for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
                s.life = *l;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// The scenario a wrong engine of this group must kill, and the `[expect]`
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

    /// CR 119.10: a gain of 0 makes no gain event, so a "whenever you gain
    /// life" ability never triggers on it.
    #[test]
    fn a_gain_of_zero_that_counts_fails_the_event_count() {
        let (msg, line) = killed("ZeroGainCounts", "119/a-gain-of-zero-is-not-a-gain.scn");
        assert_eq!(line, 26, "{msg}");
        assert_eq!(
            msg,
            "expected Events(\"GainLife\", 0), engine has 1 GainLife"
        );
    }
}
