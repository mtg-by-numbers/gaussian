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

use core::mem::offset_of;

use super::{CoreEngine, Either, Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, CombatFact, Verb};
use crate::run::Refusal;
use gx_core::control::combat::{self as cb, TARGET_OBJ, operand};
use gx_core::control::{Ctx, DecisionKind, FrameKind, StepError, Topic};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_state::event::EmitStore;
use gx_state::event::emit::{combat_at, combat_flag, combat_header_flag, combat_role};
use gx_state::journal::Full;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d10_combat::{Combatant, FrameAttackers, FrameDamage};
use gx_state::store::{self, ObjRef};
use gx_state::zone::status;
use gx_view::chars;
use gx_view::derive::Buffer;

/// Where excess combat damage may go past an attacker's blockers (CR 702.19b-e).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExcessTarget {
    None,
    Seat(u8),
    Slot(usize),
}

/// One combatant whose combat damage assignment in the current or upcoming
/// combat damage step is uniquely determined (no `kind::DAMAGE` choice is
/// posed; CR 510.1b-d, 702.22j-k).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForcedAssign {
    pub source_slot: usize,
    pub assigner: u8,
    pub recipient: ExcessTarget,
    pub total: u32,
}

/// Pending combat damage assignment for one attacker or blocker (CR 510.1c-d, 702.19b-e, 702.22j-k).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatDivision {
    pub attacker_slot: usize,
    pub total: u32,
    pub blockers: Vec<(usize, u32)>,
    pub current: usize,
    pub over: ExcessTarget,
    pub walker_controller: Option<(u8, u32)>,
    /// Other combatants in the same damage step that also have open divisions.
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

/// The face nibbles of a face-down cast from a graveyard: by a permission of the card's own or one
/// that names it, by a rule for one spell of each type (its creature spell), by a once-each-turn rule,
/// and by the second for a type that an effect gives the spell (`top_permit::down`, CR 702.37c, 708.4,
/// 601.3, 205.2a).
pub(super) const YARD_DOWN: [u8; 7] = [0, 7, 8, 9, 10, 12, 13];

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

    /// The number of the effect on offer whose source is `handle`, at an open replacement choice (CR 616.1).
    pub fn replacement_of(&mut self, handle: &str) -> Option<Result<Option<u32>, Refusal>> {
        on_game!(self, g => Some(g.replacement_of(handle)), None)
    }

    /// Whether `handle` is offered as a bandmate at the pending band choice (CR 508.1e).
    pub fn band_offered(&mut self, handle: &str) -> bool {
        on_game!(
            self,
            g => {
                // Another question lists its choices with the same small numbers.
                matches!(g.pending_kind(), Ok(Some((FrameKind::DeclareAttackers, cb::attack::pc::BAND))))
                    && g.band_pair(handle).is_some_and(|[c, _]| matches!(g.listed(c), Ok(true)))
            },
            false
        )
    }

    /// The turn plan's monotonic step counter (`0` before setup).
    pub fn step_no(&mut self) -> u32 {
        on_game!(self, g => u32::from(g.g.regions().turn_plan.step_no), 0)
    }

    /// The pending combat damage division when the top decision is a
    /// `kind::DAMAGE` choice (CR 510.1c-d, 702.19b-e, 702.22j-k); `None` before setup.
    pub fn combat_division(&mut self) -> Option<Result<Option<CombatDivision>, Refusal>> {
        on_game!(self, g => Some(g.combat_division()), None)
    }

    /// Combatants whose combat damage assignment in the current or upcoming
    /// combat damage step is uniquely determined (no `kind::DAMAGE` choice;
    /// CR 510.1b-d, 702.22j-k).
    pub fn combat_forced_assigns(&mut self) -> Option<Result<Vec<ForcedAssign>, Refusal>> {
        on_game!(self, g => Some(g.combat_forced_assigns()), None)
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

    fn replacement_of(&mut self, handle: &str) -> Result<Option<u32>, Refusal> {
        let topic = gx_core::control::Topic::Replacement;
        let Some(dec) = self.pending()?.filter(|d| d.topic == topic) else {
            return Ok(None);
        };
        let slot = self.chosen_slot(handle);
        let code = slot.and_then(|slot| self.replacement_code(&dec, slot).ok());
        Ok(code.map(gx_core::legal::arg_of))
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

    /// Whether a cast named by `slot`, `face` and `mode` is a face-down one from
    /// a graveyard with no rule named ([`YARD_DOWN`]).
    pub(super) fn yard_down(&mut self, slot: u16, face: u8, mode: u8) -> bool {
        let r = self.g.regions();
        face == 0
            && mode == gx_state::event::emit::cast_as::FACE_DOWN
            && r.slots
                .get(usize::from(slot))
                .is_some_and(|s| (0..r.n).any(|p| s.zone == gx_state::zone::graveyard(p)))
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
                let slot = self.slot_of_card(h).ok()? as u16;
                let face = u8::try_from(*mode >> 8).ok()?;
                let mode = (*mode & 0xff) as u8;
                let c = |f| code(class::CAST, gx_core::control::cast::operand(slot, f, mode));
                // CR 708.4: from a graveyard the face nibble names the rule used.
                let by = self
                    .yard_down(slot, face, mode)
                    .then_some(YARD_DOWN)
                    .and_then(|all| {
                        all.into_iter()
                            .find(|&f| self.listed(c(f)).unwrap_or(false))
                    });
                Some([c(by.unwrap_or(face)); 2])
            }
            (Verb::Activate, [Arg::Handle(h), Arg::Int(i)]) => {
                // A permanent that entered during the game (played, cast,
                // drawn) is followed as `slot_of` does (CR 400.7).
                let slot = self.slot_of(h).ok()? as u16;
                let o = gx_core::control::activate::operand(slot, u8::try_from(*i).ok()?);
                Some([code(class::ACTIVATE, o), code(class::MANA, o)])
            }
            (Verb::Choose, _) => self.offered_choose(args),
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

    /// Offered code pair for a `Choose` expectation (CR 608.2d, 701.23a).
    fn offered_choose(&mut self, args: &[Arg]) -> Option<[u32; 2]> {
        let c = match args {
            // A target decision's candidate: the handle's card where it is now (601.2c).
            [Arg::Handle(h)] => code(class::CHOOSE, self.slot_of(h).ok()? + OBJECT_BASE),
            // An object choice candidate: `CHOOSE | slot` for a library search (701.23a),
            // `CHOOSE | OBJECT_BASE + slot` for all object choices (#642 option A).
            [Arg::Word(w), Arg::Handle(h)] if w == "choose" => {
                let slot = self.chosen_slot(h)?;
                // A question of what is attacked numbers its defenders (CR 508.4), as the action
                // `choose @h` reads it; one that is not on the list is never listed.
                match self.defender_code(slot) {
                    Ok(Some(c)) => return Some([c, c]),
                    Err(_) => return Some([code(class::CHOOSE, u32::from(u16::MAX)); 2]),
                    Ok(None) => {}
                }
                let base = match self.pending().ok().flatten().map(|d| d.topic) {
                    Some(Topic::Library) => 0,
                    _ => OBJECT_BASE,
                };
                code(class::CHOOSE, base + slot as u32)
            }
            // A seat candidate of a mixed or seat choice (701.34a, 310.12a).
            [Arg::Word(w), Arg::Seat(s)] if w == "choose" => self.offered_player(s.0)?,
            [Arg::Seat(s)] => self.offered_player(s.0)?,
            // An option of the question which mana is spent, by its number (CR 118.3a).
            [Arg::Word(w)]
                if w.parse::<u32>().is_ok() && self.spend_asked().is_ok_and(|asked| asked) =>
            {
                code(class::CHOOSE, w.parse().ok()?)
            }
            // Finishing an object choice, a yes/no choice, or abandoning payment.
            [Arg::Word(w)] if w == "done" => code(class::DONE, 0),
            [Arg::Word(w)] if w == "yes" => code(class::CHOOSE, 1),
            [Arg::Word(w)] if w == "no" => code(class::CHOOSE, 0),
            [Arg::Word(w)] if w == "abandon" => code(class::DONE, gx_core::control::cast::ABANDON),
            // A mode decision's entry: mode N (601.2b, 700.2).
            [Arg::Int(m)] => code(class::CHOOSE, u32::try_from(*m).ok()?),
            _ => return None,
        };
        Some([c, c])
    }

    /// The code `offered choose pN` looks for; one that is never listed when the
    /// question has a list of defenders without that player.
    fn offered_player(&mut self, seat: u8) -> Option<u32> {
        let found = self.player_code(seat).ok()?;
        Some(found.unwrap_or(code(class::CHOOSE, u32::from(u16::MAX))))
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
                // CR 510.1c, 609.4: a yes or no before the division.
                None if cb::assign::asks_as_unblocked(&mut cx, f) => {
                    return Ok((None, [0u16; 32], 0));
                }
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

    pub(super) fn combat_forced_assigns(&mut self) -> Result<Vec<ForcedAssign>, Refusal> {
        let (dec, seats) = (self.pending()?, self.n());
        let blank = forced_row(0, 0, ExcessTarget::None, 0);
        let (buf, len) = self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, super::Counts, G, super::ScenarioTape>::new(g, d, log, env);
            cb::pull(&mut cx)?;
            let open_step = dec
                .filter(|d| d.kind == DecisionKind::Choose && d.topic == Topic::Plain)
                .and_then(|d| cx.frame(d.frame).filter(|f| f.kind == FrameKind::Choose))
                .and_then(|f| {
                    let dest = cx.read(usize::from(f.at) + offset_of!(FrameChoose, dest), 2) as u16;
                    cx.frame(dest)
                        .filter(|d| d.kind == FrameKind::CombatDamage)
                        .map(|_| {
                            cx.read(usize::from(dest) + offset_of!(FrameDamage, step), 1) as u8
                        })
                });
            let flags =
                cx.g.regions()
                    .combat
                    .get(combat_at::FLAGS)
                    .copied()
                    .unwrap_or(0);
            let first_done = flags & combat_header_flag::FIRST_STEP != 0;
            let upcoming_first = open_step.is_none() && !first_done && has_first_striker(&mut cx);
            let (mut out, mut n) = ([blank; 64], 0usize);
            for i in 0..cb::n_rows(cx.g) {
                let Some(c) = cb::row(cx.g, i) else { continue };
                let Some(u) = live_unit(&mut cx, c.obj).filter(|u| u.types & cb::ty::CREATURE != 0)
                else {
                    continue;
                };
                if !deals_in_step(&c, &u, open_step, first_done, upcoming_first) {
                    continue;
                }
                let power = combat_power(&mut cx, &u);
                if power == 0 {
                    continue;
                }
                let item = if cb::is(cx.g, &c, combat_role::ATTACKER) {
                    forced_attacker(&mut cx, i, &c, &u, power, seats)
                } else if cb::is(cx.g, &c, combat_role::BLOCKER) {
                    only_partner(&mut cx, i, false).flatten().map(|a| {
                        let seat = if a.any(cb::kw::BANDING) {
                            a.controller
                        } else {
                            u.controller
                        };
                        forced_row(
                            usize::from(u.obj.slot),
                            seat,
                            ExcessTarget::Slot(usize::from(a.obj.slot)),
                            power,
                        )
                    })
                } else {
                    None
                };
                if let Some(f) = item
                    && n < out.len()
                {
                    out[n] = f;
                    n += 1;
                }
            }
            Ok((out, n))
        })?;
        Ok(buf[..len].to_vec())
    }
}

const NO_ROW: u16 = 0xFFFF;
type GameCx<'a, 'b, G> = Ctx<'a, 'b, Full, super::Counts, G, super::ScenarioTape>;

const fn forced_row(
    source_slot: usize,
    assigner: u8,
    recipient: ExcessTarget,
    total: u32,
) -> ForcedAssign {
    ForcedAssign {
        source_slot,
        assigner,
        recipient,
        total,
    }
}

fn deals_in_step(
    c: &Combatant,
    u: &cb::Unit,
    open_step: Option<u8>,
    first_done: bool,
    upcoming_first: bool,
) -> bool {
    let regular = c.flags & combat_flag::FS_SNAP == 0 || u.any(cb::kw::DOUBLE_STRIKE);
    match open_step {
        Some(s) if s == cb::damage::FIRST => c.flags & combat_flag::FS_SNAP != 0,
        Some(_) => regular,
        None if first_done => regular,
        None if upcoming_first => u.any(cb::kw::FIRST_STRIKE | cb::kw::DOUBLE_STRIKE),
        None => true,
    }
}

fn live_unit<G: Layout>(cx: &mut GameCx<'_, '_, G>, obj: u32) -> Option<cb::Unit> {
    let s = store::resolve(cx.g.regions().slots, ObjRef::from_u32(obj))?;
    cb::unit(cx, s as usize)
}

fn combat_power<G: Layout>(cx: &mut GameCx<'_, '_, G>, u: &cb::Unit) -> u32 {
    if cb::assigns_none(cx, u.obj) {
        return 0;
    }
    let rule = cx.env.derive.prog.has_rules()
        && chars::toughness_damage(&cx.d.view(), usize::from(u.obj.slot));
    if u.power < 0 && !rule && cb::damage::as_positive(cx, u) {
        return u32::from(u.power.unsigned_abs());
    }
    chars::combat_damage(i32::from(u.power), i32::from(u.toughness), rule)
}

fn has_first_striker<G: Layout>(cx: &mut GameCx<'_, '_, G>) -> bool {
    (0..cb::n_rows(cx.g)).any(|i| {
        cb::row(cx.g, i).is_some_and(|c| {
            (cb::is(cx.g, &c, combat_role::ATTACKER) || cb::is(cx.g, &c, combat_role::BLOCKER))
                && live_unit(cx, c.obj).is_some_and(|u| {
                    u.types & cb::ty::CREATURE != 0
                        && u.any(cb::kw::FIRST_STRIKE | cb::kw::DOUBLE_STRIKE)
                })
        })
    })
}

fn attacked_recipient<G: Layout>(
    cx: &mut GameCx<'_, '_, G>,
    target: u32,
    seats: usize,
) -> Option<ExcessTarget> {
    if (target as usize) < seats {
        return (cx.live_mask() & (1 << target) != 0).then_some(ExcessTarget::Seat(target as u8));
    }
    let u = live_unit(cx, target)?;
    let attacked = (0..cb::n_rows(cx.g)).any(|i| {
        cb::row(cx.g, i).is_some_and(|c| {
            c.obj == u.obj.to_u32() && c.flags & combat_role::MASK == combat_role::ATTACKED
        })
    });
    (u.types & (cb::ty::PLANESWALKER | cb::ty::BATTLE) != 0 && attacked)
        .then_some(ExcessTarget::Slot(usize::from(u.obj.slot)))
}

/// Unique live partner of combat row `i`: `Some(None)` if none, `Some(Some(u))`
/// if exactly one, `None` if two or more (the engine poses a division).
fn only_partner<G: Layout>(
    cx: &mut GameCx<'_, '_, G>,
    i: usize,
    want_blocker: bool,
) -> Option<Option<cb::Unit>> {
    let role = if want_blocker {
        combat_role::BLOCKER
    } else {
        combat_role::ATTACKER
    };
    let mut only = None;
    for p in 0..cb::n_pairs(cx.g) {
        let Some(pr) = cb::pair(cx.g, p) else {
            continue;
        };
        let (mine, other) = if want_blocker {
            (pr.attacker, pr.blocker)
        } else {
            (pr.blocker, pr.attacker)
        };
        if mine as usize != i || other == NO_ROW {
            continue;
        }
        if let Some(row) = cb::row(cx.g, other as usize)
            && cb::is(cx.g, &row, role)
            && let Some(u) = live_unit(cx, row.obj)
            && only.replace(u).is_some()
        {
            return None;
        }
    }
    Some(only)
}

fn forced_attacker<G: Layout>(
    cx: &mut GameCx<'_, '_, G>,
    i: usize,
    c: &Combatant,
    u: &cb::Unit,
    power: u32,
    seats: usize,
) -> Option<ForcedAssign> {
    let src = usize::from(u.obj.slot);
    if c.flags & combat_flag::BLOCKED == 0 {
        let recipient = attacked_recipient(cx, c.target, seats)?;
        return (!(u.any(cb::kw::TRAMPLE) && matches!(recipient, ExcessTarget::Slot(_))))
            .then_some(forced_row(src, u.controller, recipient, power));
    }
    let Some(b) = only_partner(cx, i, true)? else {
        return u
            .any(cb::kw::TRAMPLE)
            .then(|| attacked_recipient(cx, c.target, seats))
            .flatten()
            .filter(|r| matches!(r, ExcessTarget::Seat(_)))
            .map(|r| forced_row(src, u.controller, r, power));
    };
    let rest = (b.toughness.max(0) as u32).saturating_sub(u32::from(b.damage));
    let lethal = if u.any(cb::kw::DEATHTOUCH) {
        rest.min(1)
    } else {
        rest
    };
    let has_over = u.any(cb::kw::TRAMPLE)
        && (attacked_recipient(cx, c.target, seats).is_some() || (c.target as usize) >= seats);
    if has_over && power > lethal {
        return None;
    }
    let seat = if b.any(cb::kw::BANDING) {
        b.controller
    } else {
        u.controller
    };
    Some(forced_row(
        src,
        seat,
        ExcessTarget::Slot(usize::from(b.obj.slot)),
        power,
    ))
}

impl<G: Layout> Game<G> {
    /// The slot of the attacker `dec` asks an optional exert of, `None` for any
    /// other decision (CR 508.1g, 701.43d).
    pub(super) fn exert_asked(&mut self, dec: &gx_core::control::Decision) -> Option<usize> {
        let row = {
            let r = self.g.regions();
            let f =
                gx_core::control::frame_at(r.frames, r.control.used, dec.frame).filter(|f| {
                    f.kind == FrameKind::DeclareAttackers && f.pc == cb::attack::pc::EXERT
                })?;
            let at = usize::from(f.at) + offset_of!(FrameAttackers, cursor);
            let &[lo, hi] = r.frames.get(at..at + 2)? else {
                return None;
            };
            u16::from_le_bytes([lo, hi])
        };
        let c = cb::row(&mut *self.g, usize::from(row))?;
        Some(usize::from(ObjRef::from_u32(c.obj).slot))
    }
}
