//! Bidirectional mapping between SpellBench v2 wire candidates and staged
//! `gx-core::legal` action codes.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::BTreeMap;

use gx_core::legal::operand::{Action, Ref, decode, target};
use gx_front::json::Value;

use crate::sbagent::msg::{Candidate, Choose};
use crate::shadow::{CombatPlan, StagedState};

#[derive(Clone, Debug, Default)]
pub struct CandidateMap {
    pub wire_to_code: BTreeMap<u64, usize>,
    pub code_to_wire: BTreeMap<usize, u64>,
    pub unmapped_kinds: Vec<String>,
}

impl CandidateMap {
    pub fn build(staged: &StagedState, req: &Choose) -> Self {
        let (mut out, decoded) = (
            Self::default(),
            staged.codes.iter().map(|&c| decode(c)).collect::<Vec<_>>(),
        );
        for c in &req.decision.candidates {
            if let Some(idx) = match_candidate(staged, &decoded, c) {
                out.wire_to_code.insert(c.candidate_id, idx);
                out.code_to_wire.entry(idx).or_insert(c.candidate_id);
            } else {
                out.unmapped_kinds.push(c.semantic.kind.clone());
            }
        }
        out
    }
    pub fn to_wire(&self, code_idx: usize) -> Option<u64> {
        self.code_to_wire.get(&code_idx).copied()
    }
    pub fn to_code(&self, candidate_id: u64) -> Option<usize> {
        self.wire_to_code.get(&candidate_id).copied()
    }
}

fn match_candidate(staged: &StagedState, actions: &[Action], c: &Candidate) -> Option<usize> {
    let sem = &c.semantic;
    let src_slot = sem
        .source_id
        .as_deref()
        .and_then(|id| staged.v2_to_obj.get(id))
        .map(|o| o.slot);
    let ab = sem
        .raw_semantic
        .get("ability_index")
        .and_then(Value::uint)
        .and_then(|u| u8::try_from(u).ok());
    match sem.kind.as_str() {
        "pass" => actions.iter().position(|a| matches!(a, Action::Pass)),
        "play_land" => {
            let s = src_slot?;
            actions
                .iter()
                .position(|a| matches!(*a, Action::PlayLand { slot, .. } if slot == s))
        }
        "cast_spell" => {
            let s = src_slot?;
            actions
                .iter()
                .position(|a| matches!(*a, Action::Cast { slot, .. } if slot == s))
        }
        "activate_ability" => {
            let s = src_slot?;
            actions.iter().position(|a| matches!(*a, Action::Activate { slot, ability } if slot == s && ab.is_none_or(|w| w == ability)))
        }
        "activate_mana_ability" => {
            let s = src_slot?;
            actions.iter().position(|a| matches!(*a, Action::Mana { slot, ability } | Action::Activate { slot, ability } if slot == s && ab.is_none_or(|w| w == ability)))
        }
        "choose_target" | "select_object" | "choose_cost_target" => {
            let want = if let Some(p) = sem.target_player.as_deref() {
                Ref::Seat(u8::from(p == "p1"))
            } else {
                Ref::Object(
                    sem.target_object
                        .as_deref()
                        .or(sem.source_id.as_deref())
                        .and_then(|id| staged.v2_to_obj.get(id))?
                        .slot,
                )
            };
            actions
                .iter()
                .position(|a| matches!(*a, Action::Choose { n } if target(n) == want))
        }
        "choose_boolean" | "optional_cost" | "optional_cast" => {
            let want = u32::from(sem.value.or(sem.pay).or(sem.cast_it)?);
            actions
                .iter()
                .position(|a| matches!(*a, Action::Choose { n } if n == want))
        }
        "choose_number" | "choose_spell_mode" | "choose_color" | "arrange_card" => {
            let want = ["mode_index", "option_index", "amount", "value"]
                .into_iter()
                .find_map(|k| sem.raw_semantic.get(k).and_then(Value::uint))
                .and_then(|u| u32::try_from(u).ok())?;
            actions
                .iter()
                .position(|a| matches!(*a, Action::Choose { n } if n == want))
        }
        _ => None,
    }
}

pub fn pick_combat_candidate(plan: &CombatPlan, req: &Choose) -> Option<u64> {
    let cs = &req.decision.candidates;
    let src = cs.iter().find_map(|c| c.semantic.source_id.as_deref())?;
    if !plan.is_block {
        if let Some(tgt) = plan.assignments.get(src) {
            return cs
                .iter()
                .find(|c| {
                    c.semantic.defender_present
                        && (tgt.is_none()
                            || c.semantic.target_player.as_deref() == tgt.as_deref()
                            || c.semantic.target_object.as_deref() == tgt.as_deref())
                })
                .or_else(|| cs.iter().find(|c| c.semantic.defender_present))
                .map(|c| c.candidate_id);
        }
        return cs
            .iter()
            .find(|c| !c.semantic.defender_present)
            .map(|c| c.candidate_id);
    }
    if let Some(Some(att)) = plan.assignments.get(src) {
        return cs
            .iter()
            .find(|c| {
                c.semantic.attacker_present
                    && c.semantic.target_object.as_deref() == Some(att.as_str())
            })
            .map(|c| c.candidate_id);
    }
    cs.iter()
        .find(|c| !c.semantic.attacker_present)
        .map(|c| c.candidate_id)
}
