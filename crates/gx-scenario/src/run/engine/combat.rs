//! `gx-scenario::run::engine::combat`: the combat verbs and facts
//! (docs/hld/16-scenarios.md, Data: the verb shapes; 10-combat).
//!
//! `attack @h SEAT|@w` answers the `DeclareAttackers` frame with
//! `ATTACK(slot, target)`: a seat index, or a permanent as
//! `TARGET_OBJ + slot` (CR 508.1b). `block @b @a` answers the
//! `DeclareBlockers` frame with `BLOCK(slot, row)`, the row the attacker
//! holds in the combat table (CR 509.1a). `attack done` and `block done`
//! answer `DONE`: the declaration is finished, and a first `attack done`
//! declares no attack (CR 508.8).

use super::{CoreEngine, Either, Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, CombatFact, Verb};
use crate::run::Refusal;
use gx_core::control::combat::{self as cb, TARGET_OBJ, operand};
use gx_core::control::{Ctx, DecisionKind, FrameKind, StepError, Topic};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::Full;
use gx_state::store::{self, ObjRef};
use gx_state::zone::status;

/// Where excess combat damage may go past an attacker's blockers (CR 702.19b-e).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExcessTarget {
    None,
    Seat(u8),
    Slot(usize),
}

/// Pending combat damage assignment for one attacker (CR 510.1c, 702.19b-e).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatDivision {
    pub attacker_slot: usize,
    pub total: u32,
    pub blockers: Vec<(usize, u32)>,
    pub current: usize,
    pub over: ExcessTarget,
    pub walker_controller: Option<(u8, u32)>,
    /// Other attackers in the same damage step that also have open divisions.
    pub other_open: Vec<usize>,
}

macro_rules! on_game {
    ($self:expr, $g:ident => $body:expr, $none:expr) => {
        match &mut $self.game {
            Some(Either::N2($g)) => $body,
            Some(Either::N4($g)) => $body,
            Some(Either::N8($g)) => $body,
            None => $none,
        }
    };
}

impl CoreEngine {
    /// The live slot a handle currently names, if on any zone with its bound incarnation.
    pub fn handle_slot(&mut self, handle: &str) -> Option<usize> {
        on_game!(self, g => g.live_slot(handle), None)
    }

    /// `(chances, shuffles)` the RNG fallback answered with more than one
    /// possible result (`(0, 0)` before setup).
    pub fn fallback_draws(&mut self) -> (u32, u32) {
        on_game!(self, g => g.tape.fallback_draws(), (0, 0))
    }

    /// Whether the pending decision is a replacement-effect or state-based
    /// choice (CR 616.1, 903.9a), which only a `choose` action answers.
    pub fn rule_choice_pending(&mut self) -> Option<Result<bool, Refusal>> {
        on_game!(self, g => Some(g.rule_choice_pending()), None)
    }

    /// Whether the object `handle` names currently holds a live blocker combat row.
    pub fn is_blocking(&mut self, handle: &str) -> bool {
        on_game!(self, g => g.row_of(handle, combat_role::BLOCKER).is_some(), false)
    }

    /// The pending combat damage division when the top decision is a
    /// `kind::DAMAGE` choice (CR 510.1c, 702.19b-e); `None` before setup.
    pub fn combat_division(&mut self) -> Option<Result<Option<CombatDivision>, Refusal>> {
        on_game!(self, g => Some(g.combat_division()), None)
    }
}

impl<G: Layout> Game<G> {
    fn rule_choice_pending(&mut self) -> Result<bool, Refusal> {
        use gx_core::control::{DecisionKind, Topic};
        Ok(self.pending()?.is_some_and(|d| {
            d.kind == DecisionKind::Choose
                && matches!(d.topic, Topic::Replacement | Topic::StateBased)
        }))
    }

    /// The action code an `attack` or `block` names.
    pub(super) fn combat_code(&mut self, a: &Action) -> Result<u32, Refusal> {
        let attack = a.verb == crate::dsl::Verb::Attack;
        match a.args.as_slice() {
            [Arg::Word(w)] if w == "done" => Ok(code(class::DONE, 0)),
            // CR 508.1e: the band choice; `done` closes the open band.
            [Arg::Word(b), Arg::Word(w)] if attack && b == "band" && w == "done" => {
                Ok(code(class::CHOOSE, 0))
            }
            [Arg::Word(b), Arg::Handle(h)] if attack && b == "band" => {
                let row = self
                    .row_of(h, combat_role::ATTACKER)
                    .ok_or_else(|| refused(format!("@{h} is not attacking")))?;
                Ok(code(class::CHOOSE, row as u32 + 1))
            }
            [Arg::Handle(h), to] if attack => {
                let slot = self.combat_slot(h)?;
                let t = match to {
                    Arg::Seat(s) => u32::from(s.0),
                    Arg::Handle(w) => TARGET_OBJ + u32::from(self.combat_slot(w)?),
                    other => return Err(refused(format!("attack {other:?}"))),
                };
                let (slot, t) = self.mutate_attack(a.seat.0, slot, t);
                Ok(code(class::ATTACK, operand(slot, t)))
            }
            [Arg::Handle(b), Arg::Handle(at)] => {
                let slot = self.combat_slot(b)?;
                let row = self
                    .row_of(at, combat_role::ATTACKER)
                    .ok_or_else(|| refused(format!("@{at} is not attacking")))?;
                Ok(code(class::BLOCK, operand(slot, row as u32)))
            }
            other => Err(refused(format!("{:?} {other:?}", a.verb))),
        }
    }

    /// The band choice of attacker `h`, as the `[code, code]` of an offer.
    fn band_pair(&mut self, h: &str) -> Option<[u32; 2]> {
        let c = code(
            class::CHOOSE,
            self.row_of(h, combat_role::ATTACKER)? as u32 + 1,
        );
        Some([c, c])
    }

    /// The codes an `offered VERB ARG...` expectation looks for in the
    /// pending legal list, read as the real engine names them (no mutation).
    pub(super) fn offered_codes(&mut self, verb: Verb, args: &[Arg]) -> Option<[u32; 2]> {
        match (verb, args) {
            (Verb::Attack, [Arg::Word(b), Arg::Handle(h)]) if b == "band" => self.band_pair(h),
            (Verb::Attack, [Arg::Handle(h), to]) => {
                let slot = self.combat_slot(h).ok()?;
                let t = match to {
                    Arg::Seat(s) => u32::from(s.0),
                    Arg::Handle(w) => {
                        TARGET_OBJ + self.live_slot(w).or_else(|| self.follow(w))? as u32
                    }
                    _ => return None,
                };
                let c = code(class::ATTACK, operand(slot, t));
                Some([c, c])
            }
            (Verb::Block, [Arg::Handle(b), Arg::Handle(at)]) => {
                let slot = self.combat_slot(b).ok()?;
                let row = self.row_of(at, combat_role::ATTACKER)?;
                let c = code(class::BLOCK, operand(slot, row as u32));
                Some([c, c])
            }
            (Verb::Cast, [Arg::Handle(h), Arg::Int(mode)]) => {
                let slot = self.slot_of(h).ok()? as u16;
                let face = u8::try_from(*mode >> 8).ok()?;
                let mode = (*mode & 0xff) as u8;
                let c = code(
                    class::CAST,
                    gx_core::control::cast::operand(slot, face, mode),
                );
                Some([c, c])
            }
            (Verb::Activate, [Arg::Handle(h), Arg::Int(i)]) => {
                // A permanent that entered during the game (played, cast,
                // drawn) is followed as `slot_of` does (CR 400.7).
                let slot = self.slot_of(h).ok()? as u16;
                let o = gx_core::control::activate::operand(slot, u8::try_from(*i).ok()?);
                Some([code(class::ACTIVATE, o), code(class::MANA, o)])
            }
            // A target decision's candidate: the handle's card where it is
            // now, on the stack for a spell (`cast`'s own code, 601.2c).
            (Verb::Choose, [Arg::Handle(h)]) => {
                let c = code(class::CHOOSE, self.slot_of(h).ok()? + OBJECT_BASE);
                Some([c, c])
            }
            // An object choice candidate: `CHOOSE | slot` for a library search
            // (`Topic::Library`, CR 701.23a), `CHOOSE | OBJECT_BASE + slot` for
            // all object choices (#642 option A).
            (Verb::Choose, [Arg::Word(w), Arg::Handle(h)]) if w == "choose" => {
                let base = match self.pending().ok().flatten().map(|d| d.topic) {
                    Some(Topic::Library) => 0,
                    _ => OBJECT_BASE,
                };
                // A milled card is a new object in the graveyard (CR 400.7j):
                // its handle follows the card there.
                let slot = self.live_slot(h).or_else(|| self.follow(h))?;
                let c = code(class::CHOOSE, base + slot as u32);
                Some([c, c])
            }
            // A seat candidate of a mixed choice (proliferate, CR 701.34a):
            // `CHOOSE | seat`, listed next to the objects.
            (Verb::Choose, [Arg::Word(w), Arg::Seat(s)]) if w == "choose" => {
                let c = code(class::CHOOSE, u32::from(s.0));
                Some([c, c])
            }
            // Finishing an object choice with the picks made so far (e.g. a
            // search that finds nothing, CR 701.23b): `DONE`.
            (Verb::Choose, [Arg::Word(w)]) if w == "done" => {
                let c = code(class::DONE, 0);
                Some([c, c])
            }
            // A mode decision's entry: mode N, or `DONE` (CR 601.2b, 700.2).
            (Verb::Choose, [Arg::Int(m)]) => {
                let c = code(class::CHOOSE, u32::try_from(*m).ok()?);
                Some([c, c])
            }
            (Verb::Choose, [Arg::Word(w)]) if w == "done" => {
                let c = code(class::DONE, 0);
                Some([c, c])
            }
            // A seat choice candidate (e.g. Siege protector, CR 310.12a, 704.5x).
            (Verb::Choose, [Arg::Seat(s)]) => {
                let c = code(class::CHOOSE, u32::from(s.0));
                Some([c, c])
            }
            (Verb::Convoke, []) => {
                Some([code(class::CHOOSE, gx_core::control::cast::convoke::OPEN); 2])
            }
            // The mana window's delve action (CR 702.66a).
            (Verb::Delve, []) => {
                let c = code(class::CHOOSE, gx_core::control::cast::delve::OPEN);
                Some([c, c])
            }
            _ => None,
        }
    }

    fn combat_slot(&mut self, h: &str) -> Result<u16, Refusal> {
        let n = self.g.regions().n;
        let on_bf = self.follow(h).filter(|&i| {
            self.g
                .regions()
                .slots
                .get(i)
                .is_some_and(|s| s.zone == gx_state::zone::battlefield(n))
        });
        self.live_slot(h)
            .or(on_bf)
            .map(|s| s as u16)
            .ok_or_else(|| refused(format!("@{h} is gone")))
    }

    /// The combat row of the object `h` names, in `role`, while it is live
    /// (following a card that entered the battlefield after setup, as
    /// `combat_slot` does; CR 509.1a).
    pub(super) fn row_of(&mut self, h: &str, role: u8) -> Option<usize> {
        let slot = usize::from(self.combat_slot(h).ok()?);
        let g = &mut *self.g;
        (0..cb::n_rows(g)).find(|&i| {
            cb::row(g, i).is_some_and(|c| {
                let o = ObjRef::from_u32(c.obj);
                c.flags & combat_role::MASK == role
                    && usize::from(o.slot) == slot
                    && store::resolve(g.regions().slots, o).is_some()
            })
        })
    }

    /// `attacking`, `blocking`, `blocked`, `out-of-combat` (CR 506.4,
    /// 509.1h), of the card the handle named wherever it is now: a card
    /// that left the battlefield is out of combat (506.4).
    pub(super) fn combat_fact(&mut self, h: &str, f: CombatFact) -> Observed {
        let Some(si) = self.follow(h) else {
            return Observed::Differs("the card is in no zone".into());
        };
        let st = self.g.regions().slots.get(si).map_or(0, |s| s.status);
        let (att, blk) = (st & status::ATTACKING != 0, st & status::BLOCKING != 0);
        let ok = match f {
            CombatFact::Attacking => att,
            CombatFact::Blocking => blk,
            CombatFact::OutOfCombat => !att && !blk,
            CombatFact::Banded | CombatFact::Unbanded => {
                let band = self
                    .row_of(h, combat_role::ATTACKER)
                    .and_then(|i| cb::row(&mut *self.g, i))
                    .map(|c| c.bits_band & 0xF);
                band.is_some_and(|b| (b != 0) == (f == CombatFact::Banded))
            }
            CombatFact::Blocked => self
                .row_of(h, combat_role::ATTACKER)
                .and_then(|i| cb::row(&mut *self.g, i))
                .is_some_and(|c| c.flags & combat_flag::BLOCKED != 0),
        };
        if ok {
            Observed::Holds
        } else {
            Observed::Differs(format!("attacking {att}, blocking {blk}"))
        }
    }

    pub(super) fn combat_division(&mut self) -> Result<Option<CombatDivision>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != DecisionKind::Choose || dec.topic != Topic::Plain {
            return Ok(None);
        }
        let seats = self.n();
        let (raw, others, n_others) = self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, super::Counts, G, super::ScenarioTape>::new(g, d, log, env);
            let Some(f) = cx.frame(dec.frame).filter(|f| f.kind == FrameKind::Choose) else {
                return Ok((None, [0u16; 32], 0usize));
            };
            let dv = match cb::assign::division(&mut cx, f) {
                Some(dv) => dv,
                None if cb::assign::default_amount(&mut cx, f).is_some() => {
                    return Err(StepError::Unbuilt(FrameKind::CombatDamage));
                }
                None => return Ok((None, [0u16; 32], 0)),
            };
            let (mut others, mut n) = ([0u16; 32], 0usize);
            cb::assign::open_divisions(&mut cx, f, |d| {
                if d.attacker != dv.attacker && n < others.len() {
                    others[n] = ObjRef::from_u32(d.attacker).slot;
                    n += 1;
                }
            });
            Ok((Some(dv), others, n))
        })?;
        let Some(dv) = raw else {
            return Ok(None);
        };
        let over = match dv.over {
            cb::assign::Over::None => ExcessTarget::None,
            cb::assign::Over::Recipient(t)
            | cb::assign::Over::Walker(t)
            | cb::assign::Over::Controller(t)
                if (t as usize) < seats =>
            {
                ExcessTarget::Seat(t as u8)
            }
            cb::assign::Over::Recipient(t)
            | cb::assign::Over::Walker(t)
            | cb::assign::Over::Controller(t) => {
                ExcessTarget::Slot(usize::from(ObjRef::from_u32(t).slot))
            }
        };
        Ok(Some(CombatDivision {
            attacker_slot: usize::from(ObjRef::from_u32(dv.attacker).slot),
            total: dv.total,
            blockers: (0..dv.n)
                .map(|i| {
                    (
                        usize::from(ObjRef::from_u32(dv.blockers[i]).slot),
                        dv.lethal[i],
                    )
                })
                .collect(),
            current: dv.current,
            over,
            walker_controller: dv.walker.map(|w| (w.controller as u8, w.lethal)),
            other_open: others[..n_others].iter().map(|&s| usize::from(s)).collect(),
        }))
    }
}
