//! `gx-scenario::vizier::assign`: driving `assign combat_damage from $src = [...]`
//! (CR 510.1b-d, 702.19b-e, 702.22j-k;
//! [docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use super::drive::{PASSES, step_index};
use crate::dsl::{Arg, Verb};
use crate::run::engine::{CombatDivision, ExcessTarget, ForcedAssign};
use gx_core::control::choose::kind;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, Target};

/// The creature bit of [`crate::run::engine::ObjectRead::types`].
const CREATURE: u16 = 1 << 3;

/// Unconsumed forced single-recipient combat damage assignments captured for
/// one combat damage step, together with the alias-to-slot map live at that
/// step (so a combatant that died in that step still resolves by alias).
#[derive(Clone, Debug)]
pub(super) struct ForcedStep {
    aliases: Vec<(String, usize)>,
    entries: Vec<ForcedAssign>,
}

impl ForcedStep {
    fn slot_of(&self, alias: &str) -> Option<usize> {
        self.aliases
            .iter()
            .find(|(a, _)| a == alias)
            .map(|&(_, s)| s)
    }

    fn has_source(&self, alias: &str) -> bool {
        self.slot_of(alias)
            .is_some_and(|s| self.entries.iter().any(|e| e.source_slot == s))
    }

    fn take(&mut self, alias: &str) -> Option<ForcedAssign> {
        let s = self.slot_of(alias)?;
        let i = self.entries.iter().position(|e| e.source_slot == s)?;
        Some(self.entries.remove(i))
    }
}

/// An assignment the case wrote before the engine asked for its attacker.
#[derive(Clone, Debug)]
pub(super) struct HeldAssign {
    by: usize,
    source: String,
    slot: usize,
    shares: Vec<(Target, u32)>,
}

enum DamageStop {
    Open(CombatDivision),
    Forced(ForcedStep),
}

/// The shares of the blockers, the share past them, and what of the assignment
/// the engine may never be shown.
type Planned = (Vec<u32>, u32, Option<&'static str>);

impl Driver<'_> {
    /// Advances through combat priority to the engine's `kind::DAMAGE` choice
    /// (or validates a forced single-recipient assignment of that step),
    /// answers every open amount for `source`, and settles combat unless `hold`
    /// or another `assign` action follows. The attackers' damage is assigned
    /// together (CR 510.1), so one the engine asks for later is held until
    /// then, while `assign` actions follow.
    pub(super) fn assign(
        &mut self,
        by: usize,
        source: &str,
        shares: &[(Target, u32)],
        hold: bool,
    ) -> Result<(), Refusal> {
        let Arg::Handle(h) = self.handle(source)? else {
            return Err(Refusal::fault("a handle"));
        };
        if let Some(step) = self.as_though_unblocked(by, source, shares)? {
            self.forced_assigns = Some(step);
        }
        if let Some(entry) = self.take_forced(source) {
            self.validate_forced(by, source, entry, shares)?;
            return self.settle_after_assign(hold);
        }
        let dv = if let Some(dv) = self.combat_division()? {
            if self.forced_assigns.is_none() {
                self.forced_assigns = Some(self.snapshot_forced_assigns()?);
            }
            dv
        } else {
            self.forced_assigns = None;
            match self.pass_to_damage(by, source, shares)? {
                DamageStop::Open(dv) => {
                    self.forced_assigns = Some(self.snapshot_forced_assigns()?);
                    dv
                }
                DamageStop::Forced(step) => {
                    self.forced_assigns = Some(step);
                    let entry = self
                        .take_forced(source)
                        .ok_or_else(|| Refusal::fault("forced assign vanished"))?;
                    self.validate_forced(by, source, entry, shares)?;
                    return self.settle_after_assign(hold);
                }
            }
        };
        let Some(src) = self.eng.handle_slot(&h) else {
            return Err(Refusal::illegal(format!("${source} is not live")));
        };
        if src != dv.attacker_slot {
            if let Some(entry) = self.take_forced(source) {
                self.validate_forced(by, source, entry, shares)?;
                return Ok(());
            }
            return self.hold_assign(&dv, (by, source, src), shares);
        }
        self.answer_division(&dv, by, source, shares)?;
        self.answer_held()?;
        self.settle_after_assign(hold)
    }

    fn hold_assign(
        &mut self,
        dv: &CombatDivision,
        (by, source, slot): (usize, &str, usize),
        shares: &[(Target, u32)],
    ) -> Result<(), Refusal> {
        if !dv.other_open.contains(&slot) || self.held_assigns.iter().any(|h| h.slot == slot) {
            return Err(Refusal::illegal(format!("${source} has no open division")));
        }
        if !self.next_is_assign() {
            return Err(Refusal::unsupported("action:assign-order", source));
        }
        self.held_assigns.push(HeldAssign {
            by,
            source: source.to_owned(),
            slot,
            shares: shares.to_vec(),
        });
        Ok(())
    }

    /// Answers each held assignment the engine now asks for.
    fn answer_held(&mut self) -> Result<(), Refusal> {
        while let Some(dv) = self.combat_division()? {
            let asked = dv.attacker_slot;
            let Some(i) = self.held_assigns.iter().position(|h| h.slot == asked) else {
                break;
            };
            let h = self.held_assigns.remove(i);
            self.answer_division(&dv, h.by, &h.source, &h.shares)?;
        }
        Ok(())
    }

    /// Answers every amount of the division `dv` the engine is asking.
    fn answer_division(
        &mut self,
        dv: &CombatDivision,
        by: usize,
        source: &str,
        shares: &[(Target, u32)],
    ) -> Result<(), Refusal> {
        let src = dv.attacker_slot;
        let (blk, over, unjudged) = self.plan_assign(dv, source, shares)?;
        while let Some(cur) = self.combat_division()? {
            if cur.attacker_slot != src {
                break;
            }
            let n = if cur.current < cur.blockers.len() {
                let s = cur.blockers[cur.current].0;
                let i = dv.blockers.iter().position(|&(b, _)| b == s);
                blk[i.ok_or_else(|| Refusal::fault("blocker changed"))?]
            } else if cur.current == cur.blockers.len() {
                over
            } else {
                return Err(Refusal::fault("division index out of range"));
            };
            self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(n))])?;
        }
        unjudged.map_or(Ok(()), |what| Err(super::never_asked(what)))
    }

    fn settle_after_assign(&mut self, hold: bool) -> Result<(), Refusal> {
        if self.next_is_assign() {
            return Ok(());
        }
        if let Some(h) = self.held_assigns.first() {
            return Err(Refusal::unsupported("action:assign-order", &h.source));
        }
        if hold { Ok(()) } else { self.finish_combat() }
    }

    fn next_is_assign(&self) -> bool {
        matches!(
            self.case
                .actions
                .get(self.at + 1..)
                .unwrap_or(&[])
                .iter()
                .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay)),
            Some(Act::Assign { .. })
        )
    }

    fn take_forced(&mut self, source: &str) -> Option<ForcedAssign> {
        self.forced_assigns.as_mut().and_then(|s| s.take(source))
    }

    fn snapshot_forced_assigns(&mut self) -> Result<ForcedStep, Refusal> {
        let entries = self.combat_forced_assigns()?;
        let aliases = self
            .handles
            .iter()
            .filter_map(|(a, h)| self.eng.handle_slot(h).map(|s| (a.clone(), s)))
            .collect();
        Ok(ForcedStep { aliases, entries })
    }

    fn validate_forced(
        &mut self,
        by: usize,
        source: &str,
        entry: ForcedAssign,
        shares: &[(Target, u32)],
    ) -> Result<(), Refusal> {
        if by != usize::from(entry.assigner) {
            return Err(Refusal::illegal(format!(
                "wrong player for combat damage assignment of ${source}"
            )));
        }
        let mut got = None::<u32>;
        for (target, amount) in shares {
            let ok = match (target, entry.recipient) {
                (Target::Object(alias), ExcessTarget::Slot(want)) => {
                    self.forced_slot(alias) == Some(want)
                }
                (Target::Player(p), ExcessTarget::Seat(want)) => *p == usize::from(want),
                _ => false,
            };
            if !ok {
                let who = match target {
                    Target::Object(a) => format!("${a}"),
                    Target::Player(_) => "player".into(),
                };
                return Err(Refusal::illegal(format!(
                    "{who} not recipient of ${source}"
                )));
            }
            if got.replace(*amount).is_some() {
                return Err(Refusal::illegal("duplicate combat damage recipient"));
            }
        }
        let sum = got.unwrap_or(0);
        if sum != entry.total {
            return Err(Refusal::illegal(format!(
                "assigned {sum} != {}",
                entry.total
            )));
        }
        Ok(())
    }

    fn forced_slot(&mut self, alias: &str) -> Option<usize> {
        self.forced_assigns
            .as_ref()
            .and_then(|s| s.slot_of(alias))
            .or_else(|| match self.handle(alias) {
                Ok(Arg::Handle(h)) => self.eng.handle_slot(&h),
                _ => None,
            })
    }

    /// Before a pass that an `assign` follows: the damage divisions with one
    /// recipient, which the engine deals without a question (CR 510.1c), and
    /// the step they are read in.
    pub(super) fn forced_before_pass(&mut self) -> Result<Option<(u32, ForcedStep)>, Refusal> {
        if !self.next_is_assign() {
            return Ok(None);
        }
        Ok(Some((self.eng.step_no(), self.snapshot_forced_assigns()?)))
    }

    /// Keeps them for that `assign` when the pass dealt the damage.
    pub(super) fn keep_forced(&mut self, forced: Option<(u32, ForcedStep)>) -> Result<(), Refusal> {
        let Some((step, forced)) = forced else {
            return Ok(());
        };
        if self.eng.step_no() != step
            && self.read()?.step == "damage"
            && self.combat_division()?.is_none()
        {
            self.forced_assigns = Some(forced);
        }
        Ok(())
    }

    fn pass_to_damage(
        &mut self,
        by: usize,
        source: &str,
        shares: &[(Target, u32)],
    ) -> Result<DamageStop, Refusal> {
        let mut saw_combat = false;
        for _ in 0..PASSES {
            self.eng.rebind_handles();
            if let Some(dv) = self.combat_division()? {
                return Ok(DamageStop::Open(dv));
            }
            let r = self.read()?;
            let in_combat =
                (step_index("begin-combat")..=step_index("damage")).contains(&step_index(r.step));
            saw_combat |= in_combat;
            match r.decision {
                Some((p, "priority")) if in_combat => {
                    let pre_step = self.eng.step_no();
                    let pre_forced = self.snapshot_forced_assigns()?;
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?;
                    self.eng.rebind_handles();
                    if let Some(step) = self.as_though_unblocked(by, source, shares)? {
                        return Ok(DamageStop::Forced(step));
                    }
                    if self.combat_division()?.is_none()
                        && self.eng.step_no() != pre_step
                        && self.read()?.step == "damage"
                        && pre_forced.has_source(source)
                    {
                        return Ok(DamageStop::Forced(pre_forced));
                    }
                }
                Some((_, "priority")) if saw_combat => {
                    return Err(Refusal::unsupported("action:assign-unasked", source));
                }
                Some((_, "priority")) => {
                    return Err(Refusal::illegal("no combat damage assignment is pending"));
                }
                Some((_, k)) => {
                    return Err(Refusal::unsupported("drive:open-decision", k));
                }
                None => return Err(Refusal::illegal("the game is over")),
            }
        }
        Err(Refusal::unsupported("drive:no-rest", "assign not reached"))
    }

    /// "You may have this creature assign its combat damage as though it weren't
    /// blocked" (CR 510.1c, 702.19): the engine asks that at the damage step, the
    /// case says it with the shares. A share for a creature, which can only be a
    /// blocker, is no; else yes, and the whole power goes to what the case has
    /// `source` attack, returned as an assignment that was never asked for.
    fn as_though_unblocked(
        &mut self,
        by: usize,
        source: &str,
        shares: &[(Target, u32)],
    ) -> Result<Option<ForcedStep>, Refusal> {
        let r = self.read()?;
        let asked = self.asks_as_unblocked()?;
        let Some((seat, _)) = r.decision.filter(|_| asked) else {
            return Ok(None);
        };
        let slots: Vec<Target> = shares.iter().map(|(t, _)| t.clone()).collect();
        let slots = self.object_slots(&slots);
        let objects = || r.zones.iter().flat_map(|z| &z.2);
        let blocker = objects().any(|o| slots.contains(&o.slot) && o.types & CREATURE != 0);
        let slot = match self.handle(source)? {
            Arg::Handle(h) => self.eng.handle_slot(&h),
            _ => None,
        };
        let recipient = match self.attacked_by(source) {
            Some(Target::Player(p)) => ExcessTarget::Seat(p as u8),
            Some(t @ Target::Object(_)) => (self.object_slots(&[t]).first())
                .map_or(ExcessTarget::None, |&s| ExcessTarget::Slot(s)),
            None => ExcessTarget::None,
        };
        let from = objects().find(|o| Some(o.slot) == slot);
        let entry = from.map(|o| ForcedAssign {
            source_slot: o.slot,
            assigner: seat,
            recipient,
            total: u32::try_from(o.power).unwrap_or(0),
        });
        if by != usize::from(seat) {
            return Err(Refusal::illegal("another player assigns that damage"));
        }
        let mut step = match self.forced_assigns.clone() {
            Some(step) => step,
            None => self.snapshot_forced_assigns()?,
        };
        self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(!blocker))])?;
        self.eng.rebind_handles();
        if self.asks_as_unblocked()? {
            // The question does not say which of several attackers it is about: one with a single
            // creature to deal its damage to is judged by that.
            if (self.forced_assigns.as_ref()).is_some_and(|s| s.has_source(source)) {
                return Ok(None);
            }
            return Err(Refusal::unsupported("action:assign-order", source));
        }
        if blocker {
            return Ok(None);
        }
        step.entries.retain(|e| Some(e.source_slot) != slot);
        step.entries.extend(entry);
        Ok(Some(step))
    }

    /// Whether the open question is if an attacker assigns its damage as though it weren't blocked.
    fn asks_as_unblocked(&mut self) -> Result<bool, Refusal> {
        Ok(self.combat_division()?.is_none()
            && (self.pending_choice()?)
                .is_some_and(|p| p.ckind == Some(kind::DAMAGE) && p.choices == [0, 1]))
    }

    /// What the case's last attack with `source` is against.
    fn attacked_by(&self, source: &str) -> Option<Target> {
        self.case.actions[..self.at]
            .iter()
            .rev()
            .find_map(|a| match a {
                Act::Attack { attackers, at, .. } => (attackers.iter())
                    .find(|(a, _)| a == source)
                    .map(|(_, to)| to.clone().unwrap_or_else(|| at.clone())),
                _ => None,
            })
    }

    fn plan_assign(
        &mut self,
        dv: &CombatDivision,
        source: &str,
        shares: &[(Target, u32)],
    ) -> Result<Planned, Refusal> {
        let mut blk = vec![None::<u32>; dv.blockers.len()];
        let (mut over, mut pw_ctrl) = (None::<u32>, None::<u32>);
        for (target, amount) in shares {
            let cell = match target {
                Target::Object(alias) => {
                    let Arg::Handle(h) = self.handle(alias)? else {
                        return Err(Refusal::fault("a handle"));
                    };
                    let slot = self.eng.handle_slot(&h);
                    if let Some(i) =
                        slot.and_then(|s| dv.blockers.iter().position(|&(b, _)| b == s))
                    {
                        &mut blk[i]
                    } else if matches!((dv.over, slot), (ExcessTarget::Slot(s), Some(t)) if s == t)
                    {
                        &mut over
                    } else {
                        return Err(Refusal::illegal(format!(
                            "${alias} not recipient of ${source}"
                        )));
                    }
                }
                Target::Player(p) if matches!(dv.over, ExcessTarget::Seat(s) if usize::from(s) == *p) => {
                    &mut over
                }
                Target::Player(p) if matches!(dv.walker_controller, Some((c, _)) if usize::from(c) == *p) => {
                    &mut pw_ctrl
                }
                Target::Player(_) => {
                    return Err(Refusal::illegal(format!(
                        "player not recipient of ${source}"
                    )));
                }
            };
            if cell.replace(*amount).is_some() {
                return Err(Refusal::illegal("duplicate combat damage recipient"));
            }
        }
        let blocker_shares: Vec<u32> = blk.into_iter().map(Option::unwrap_or_default).collect();
        let (over_share, ctrl_share) = (over.unwrap_or(0), pw_ctrl.unwrap_or(0));
        // The engine is asked every share but the last: what only the whole
        // assignment breaks, it may never be shown.
        let sum = blocker_shares.iter().map(|&n| u64::from(n)).sum::<u64>()
            + u64::from(over_share)
            + u64::from(ctrl_share);
        let short = (blocker_shares.iter().zip(&dv.blockers)).any(|(&n, &(_, lethal))| n < lethal);
        let unjudged = if sum != u64::from(dv.total) {
            Some("a combat damage assignment that does not total the power")
        } else if (over_share > 0 || ctrl_share > 0) && short {
            Some("trample damage past a blocker assigned less than lethal")
        } else {
            None
        };
        if ctrl_share > 0 && dv.walker_controller.is_none_or(|(_, l)| over_share < l) {
            return Err(Refusal::illegal(
                "trample requires lethal planeswalker damage",
            ));
        }
        Ok((blocker_shares, over_share, unjudged))
    }
}
