//! Bidirectional mapping between SpellBench v2 wire candidates and staged
//! `gx-core::legal` action codes.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::BTreeMap;

use gx_core::legal::operand::{Action, Ref, decode, target};
use gx_front::json::Value;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::{event::mana, store::n4, zone};
use gx_view::{ce::part::Program, chars, derive::Buffer};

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
        "special_action" => match_special(actions, src_slot?, &sem.raw_semantic),
        "activate_ability" => match_activate(staged, actions, src_slot?, ab),
        "activate_mana_ability" => match_mana(
            staged,
            actions,
            src_slot?,
            (ab, mana_choice_type(&sem.raw_semantic)),
        ),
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

fn slot_face(staged: &StagedState, slot: u16) -> Option<(u16, u8)> {
    let sl = staged.buf.0.slots.get(usize::from(slot))?;
    let v = staged.buf.1.view();
    let on_bf = sl.zone == zone::battlefield(n4::N);
    let copies = chars::copies(v.ce_orders) && on_bf;
    chars::ability_face(&staged.prog, copies, sl, v.chars, usize::from(slot))
}

fn ability_ordinal(staged: &StagedState, slot: u16, raw: u8, want_mana: bool) -> u8 {
    let Some((card, face)) = slot_face(staged, slot) else {
        return raw;
    };
    (0..raw)
        .filter(|&j| {
            staged
                .prog
                .ability(card, face, j)
                .is_none_or(|a| a.mana == want_mana)
        })
        .count() as u8
}

fn ability_mana_type(staged: &StagedState, slot: u16, raw: u8) -> Option<u8> {
    let (card, face) = slot_face(staged, slot)?;
    let ab = staged.prog.ability(card, face, raw)?;
    let mut found = None;
    for &op in ab.effect.ops {
        if !op.is(Opcode::AddMana) {
            continue;
        }
        let ins = Instr::decode(op).ok()?;
        let w = match ins.args.get(1)? {
            Arg::Const(k) => *ab.effect.consts.get(usize::from(*k))?,
            Arg::Imm(v) => u32::from(*v),
            _ => continue,
        };
        let ty = mana::ty(mana::key_of(w));
        if usize::from(ty) < mana::TYPES {
            if found.is_some_and(|prev| prev != ty) {
                return None;
            }
            found = Some(ty);
        }
    }
    found
}

fn mana_choice_type(raw: &Value) -> Option<u8> {
    let s = raw.get("mana_choice").and_then(Value::str)?;
    (s.len() == 1)
        .then(|| {
            "WUBRGC"
                .find(s.to_ascii_uppercase().as_str())
                .map(|i| i as u8)
        })
        .flatten()
}

fn match_special(actions: &[Action], s: u16, raw: &Value) -> Option<usize> {
    match raw.get("action").and_then(Value::str) {
        Some("plot") => actions
            .iter()
            .position(|a| matches!(*a, Action::Plot { slot } if slot == s)),
        Some("foretell") => actions
            .iter()
            .position(|a| matches!(*a, Action::Foretell { slot } if slot == s)),
        Some("suspend") => actions
            .iter()
            .position(|a| matches!(*a, Action::Suspend { slot } if slot == s)),
        Some("turn_face_up") => actions
            .iter()
            .position(|a| matches!(*a, Action::TurnFaceUp { slot } if slot == s)),
        _ => actions.iter().position(|a| {
            matches!(
                *a,
                Action::Plot { slot }
                    | Action::Foretell { slot }
                    | Action::Suspend { slot }
                    | Action::TurnFaceUp { slot }
                    if slot == s
            )
        }),
    }
}

fn match_activate(
    staged: &StagedState,
    actions: &[Action],
    s: u16,
    ab: Option<u8>,
) -> Option<usize> {
    actions.iter().position(|a| {
        matches!(
            *a,
            Action::Activate { slot, ability }
                if slot == s && ab.is_none_or(|w| ability_ordinal(staged, slot, ability, false) == w)
        )
    })
}

fn match_mana(
    staged: &StagedState,
    actions: &[Action],
    s: u16,
    (ab, want_ty): (Option<u8>, Option<u8>),
) -> Option<usize> {
    let is_mana = |a: &Action| matches!(*a, Action::Mana { slot, .. } if slot == s);
    let exact = actions.iter().position(|a| {
        is_mana(a)
            && matches!(*a, Action::Mana { slot, ability }
                if ab.is_none_or(|w| ability_ordinal(staged, slot, ability, true) == w)
                && want_ty.is_none_or(|t| ability_mana_type(staged, slot, ability).is_none_or(|at| at == t)))
    });
    if exact.is_some() {
        return exact;
    }
    if let Some(t) = want_ty {
        let by_color = |min_ord: bool| {
            actions.iter().position(|a| {
                matches!(*a, Action::Mana { slot, ability }
                    if slot == s
                    && ability_mana_type(staged, slot, ability) == Some(t)
                    && (!min_ord || ab.is_none_or(|w| ability_ordinal(staged, slot, ability, true) >= w)))
            })
        };
        if let Some(idx) = by_color(true).or_else(|| by_color(false)) {
            return Some(idx);
        }
    }
    actions
        .iter()
        .position(|a| {
            matches!(*a, Action::Mana { slot, ability }
                if slot == s && ab.is_none_or(|w| ability_ordinal(staged, slot, ability, true) == w))
        })
        .or_else(|| match_activate(staged, actions, s, ab))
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
