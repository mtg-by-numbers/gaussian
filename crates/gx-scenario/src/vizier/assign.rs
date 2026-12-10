//! `gx-scenario::vizier::assign`: driving `assign combat_damage from $src = [...]`
//! (CR 510.1c, 702.19b-e; [docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use super::drive::{PASSES, step_index};
use crate::dsl::{Arg, Verb};
use crate::run::engine::{CombatDivision, ExcessTarget};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Target;

impl Driver<'_> {
    /// Advances through combat priority to the engine's `kind::DAMAGE` choice,
    /// validates the division against CR 510.1c / 702.19b-e, answers every open
    /// amount for `source`, and settles combat unless `hold`.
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
        if self.eng.is_blocking(&h) || self.blockers.iter().any(|b| b == source) {
            return Err(Refusal::unsupported("action:assign-blocker", source));
        }
        let dv = self.pass_to_damage(source)?;
        let Some(src) = self.eng.handle_slot(&h) else {
            return Err(Refusal::illegal(format!("${source} is not live")));
        };
        if src != dv.attacker_slot {
            return if dv.other_open.contains(&src) {
                Err(Refusal::unsupported("action:assign-order", source))
            } else {
                Err(Refusal::illegal(format!("${source} has no open division")))
            };
        }
        let (blk, over) = self.plan_assign(&dv, source, shares)?;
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
        if hold { Ok(()) } else { self.finish_combat() }
    }

    fn pass_to_damage(&mut self, source: &str) -> Result<CombatDivision, Refusal> {
        let mut saw_combat = false;
        for _ in 0..PASSES {
            self.eng.rebind_handles();
            if let Some(dv) = self.combat_division()? {
                return Ok(dv);
            }
            let r = self.read()?;
            let in_combat =
                (step_index("begin-combat")..=step_index("damage")).contains(&step_index(r.step));
            saw_combat |= in_combat;
            match r.decision {
                Some((p, "priority")) if in_combat => {
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?;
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

    fn plan_assign(
        &mut self,
        dv: &CombatDivision,
        source: &str,
        shares: &[(Target, u32)],
    ) -> Result<(Vec<u32>, u32), Refusal> {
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
        let sum = blocker_shares.iter().map(|&n| u64::from(n)).sum::<u64>()
            + u64::from(over_share)
            + u64::from(ctrl_share);
        if sum != u64::from(dv.total) {
            return Err(Refusal::illegal(format!("assigned {sum} != {}", dv.total)));
        }
        if (over_share > 0 || ctrl_share > 0)
            && dv
                .blockers
                .iter()
                .zip(&blocker_shares)
                .any(|(&(_, lethal), &n)| n < lethal)
        {
            return Err(Refusal::illegal("trample requires lethal blocker damage"));
        }
        if ctrl_share > 0 && dv.walker_controller.is_none_or(|(_, l)| over_share < l) {
            return Err(Refusal::illegal(
                "trample requires lethal planeswalker damage",
            ));
        }
        Ok((blocker_shares, over_share))
    }
}
