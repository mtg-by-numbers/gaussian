//! Bidirectional mapping between SpellBench v2 wire candidates and staged
//! `gx-core::legal` action codes.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::BTreeMap;

use gx_core::chosen::CHOSEN_COLOUR_LINK;
use gx_core::legal::operand::{Action, Ref, decode, target};
use gx_core::marks::used_rows;
use gx_front::json::Value;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::{
    event::mana,
    store::{ObjRef, n4},
    zone,
};
use gx_view::{act_sets, chars, derive::Buffer};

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
            if let Some(idx) = match_candidate(staged, &decoded, c, &out.code_to_wire) {
                out.wire_to_code.insert(c.candidate_id, idx);
                out.code_to_wire.entry(idx).or_insert(c.candidate_id);
            } else {
                out.unmapped_kinds.push(c.semantic.kind.clone());
            }
        }
        fill_extra_mana_codes(staged, &decoded, &req.decision.candidates, &mut out);
        out
    }
    pub fn to_wire(&self, code_idx: usize) -> Option<u64> {
        self.code_to_wire.get(&code_idx).copied()
    }
    pub fn to_code(&self, candidate_id: u64) -> Option<usize> {
        self.wire_to_code.get(&candidate_id).copied()
    }
}

fn fill_extra_mana_codes(
    staged: &StagedState,
    actions: &[Action],
    cands: &[Candidate],
    out: &mut CandidateMap,
) {
    for (idx, act) in actions.iter().enumerate() {
        let Action::Mana { slot, ability } = *act else {
            continue;
        };
        if out.code_to_wire.contains_key(&idx) {
            continue;
        }
        let ty = ability_mana_type(staged, slot, ability);
        if let Some(c) = cands.iter().find(|c| {
            c.semantic.kind == "activate_mana_ability"
                && c.semantic
                    .source_id
                    .as_deref()
                    .and_then(|id| staged.v2_to_obj.get(id))
                    .is_some_and(|o| o.slot == slot)
                && ty == mana_choice_type(&c.semantic.raw_semantic)
        }) {
            out.code_to_wire.insert(idx, c.candidate_id);
        }
    }
}

fn match_candidate(
    staged: &StagedState,
    actions: &[Action],
    c: &Candidate,
    claimed: &BTreeMap<usize, u64>,
) -> Option<usize> {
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
            claimed,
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

fn slot_ability<'p>(
    staged: &'p StagedState,
    slot: u16,
    raw: u8,
) -> Option<gx_prog::spell::Ability<'p>> {
    let face = slot_face(staged, slot);
    let v = staged.buf.1.view();
    act_sets::ability_at(&staged.prog, &v, face, usize::from(slot), raw)
}

fn ability_ordinal(staged: &StagedState, slot: u16, raw: u8, want_mana: bool) -> u8 {
    (0..raw)
        .filter(|&j| slot_ability(staged, slot, j).is_some_and(|a| a.mana == want_mana))
        .count() as u8
}

fn slot_chosen_colour(staged: &StagedState, slot: u16) -> Option<u8> {
    let sl = staged.buf.0.slots.get(usize::from(slot))?;
    let host = ObjRef {
        slot,
        incarnation: sl.incarnation,
    }
    .to_u32();
    let find = |owner: u32| {
        used_rows(&staged.buf.0.links_free, staged.buf.0.links.len())
            .filter_map(|i| staged.buf.0.links.get(i))
            .find(|r| r.owner == owner && r.link == CHOSEN_COLOUR_LINK && r.value < 5)
            .map(|r| r.value as u8)
    };
    find(host).or_else(|| {
        staged
            .buf
            .0
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.zone == zone::battlefield(n4::N) && s.attached == host)
            .find_map(|(i, s)| {
                find(
                    ObjRef {
                        slot: i as u16,
                        incarnation: s.incarnation,
                    }
                    .to_u32(),
                )
            })
    })
}

fn ability_mana_type(staged: &StagedState, slot: u16, raw: u8) -> Option<u8> {
    let ab = slot_ability(staged, slot, raw)?;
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
        let raw_ty = mana::ty(mana::key_of(w));
        let ty = if raw_ty == mana::CHOSEN {
            slot_chosen_colour(staged, slot)?
        } else {
            raw_ty
        };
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
    claimed: &BTreeMap<usize, u64>,
) -> Option<usize> {
    let find_pref = |pred: &dyn Fn(u8) -> bool| -> Option<usize> {
        let mut first = None;
        for (i, a) in actions.iter().enumerate() {
            if let Action::Mana { slot, ability } = *a
                && slot == s
                && pred(ability)
            {
                if !claimed.contains_key(&i) {
                    return Some(i);
                }
                first.get_or_insert(i);
            }
        }
        first
    };
    let exact = find_pref(&|ability| {
        ab.is_none_or(|w| ability_ordinal(staged, s, ability, true) == w)
            && want_ty
                .is_none_or(|t| ability_mana_type(staged, s, ability).is_none_or(|at| at == t))
    });
    if exact.is_some_and(|i| !claimed.contains_key(&i)) {
        return exact;
    }
    if let Some(t) = want_ty {
        let by_min = find_pref(&|ability| {
            ability_mana_type(staged, s, ability) == Some(t)
                && ab.is_none_or(|w| ability_ordinal(staged, s, ability, true) >= w)
        });
        if by_min.is_some_and(|i| !claimed.contains_key(&i)) {
            return by_min;
        }
        let by_any = find_pref(&|ability| ability_mana_type(staged, s, ability) == Some(t));
        if by_any.is_some_and(|i| !claimed.contains_key(&i)) {
            return by_any;
        }
        if let Some(i) = exact.or(by_min).or(by_any) {
            return Some(i);
        }
    }
    exact
        .or_else(|| {
            find_pref(&|ability| ab.is_none_or(|w| ability_ordinal(staged, s, ability, true) == w))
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
