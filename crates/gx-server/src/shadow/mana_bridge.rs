//! `gx-server::shadow::mana_bridge`: SpellBench v2 priority bridge for
//! non-autopay mana abilities (`Eldrazi Spawn Token`, `Priest of Titania`,
//! `Overgrown Battlement`, `Wall of Roots`, `Saruli Caretaker`, `Lotus Petal`)
//! and pre-X-spell mana tapping (`Nyxborn Hydra` / `{X}` spells).
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::BTreeSet;

use gx_front::json::Value;

use crate::sbagent::msg::{Candidate, Choose, ObjRec, Observation, Player};

const SPAWN_THREATS: &str = "Krark-Clan Shaman|Galvanic Blast|Lightning Bolt|Makeshift Munitions|End the Festivities|Breath Weapon|Fiery Temper|Lava Dart|Fireblast";
const SIMPLE_DORKS: &str = "Elvish Mystic|Fyndhorn Elves|Llanowar Elves|Elves of Deep Shadow";

/// Overrides a priority pick when `AUTOPAY` suppressed a non-autopay mana ability.
pub(super) fn override_priority(req: &Choose, cid: u64) -> Option<u64> {
    if req.decision.context.kind != "priority" {
        return None;
    }
    let ch = req
        .decision
        .candidates
        .iter()
        .find(|c| c.candidate_id == cid)?;
    match ch.semantic.kind.as_str() {
        "cast_spell" => try_pre_x_spell_mana(req, ch),
        "pass" => try_eldrazi_spawn_mana(req).or_else(|| try_non_autopay_mana_dork(req)),
        _ => None,
    }
}

fn ci_has(xs: &[String], w: &str) -> bool {
    xs.iter().any(|s| s.eq_ignore_ascii_case(w))
}
fn in_list(list: &str, name: Option<&str>) -> bool {
    name.is_some_and(|n| list.split('|').any(|w| w == n))
}
fn is_x_spell(c: &ObjRec) -> bool {
    c.card_name.as_deref() == Some("Nyxborn Hydra")
        || c.mana_cost.as_deref().is_some_and(|m| m.contains("{X}"))
}
fn has_gen_cost(cost: &str) -> bool {
    cost.split('{').skip(1).any(|sym| {
        let s = sym.split('}').next().unwrap_or("");
        s == "C" || s == "X" || s.parse::<u32>().is_ok_and(|n| n > 0)
    })
}
fn main_kind(obs: &Observation, me: &str) -> Option<bool> {
    if obs.active_seat != me || !obs.stack.is_empty() {
        return None;
    }
    match obs.phase_step.to_ascii_lowercase().as_str() {
        "precombat_main" | "main_1" | "main1" => Some(true),
        "postcombat_main" | "main_2" | "main2" => Some(false),
        _ => None,
    }
}
fn own_mana_cands<'a>(req: &'a Choose, own: &'a Player) -> Vec<(&'a str, &'a str, &'a Candidate)> {
    let cs = &req.decision.candidates;
    cs.iter()
        .filter(|c| c.semantic.kind == "activate_mana_ability")
        .filter_map(|c| {
            let sid = c.semantic.source_id.as_deref()?;
            let p = own.battlefield.iter().find(|b| b.obj.object_id == sid)?;
            Some((sid, p.obj.card_name.as_deref()?, c))
        })
        .collect()
}
fn castable_ids(req: &Choose) -> Vec<&str> {
    let cs = &req.decision.candidates;
    cs.iter()
        .filter(|c| c.semantic.kind == "cast_spell")
        .filter_map(|c| c.semantic.source_id.as_deref())
        .collect()
}

fn dork_yield(obs: &Observation, seat: &str, name: &str) -> u32 {
    let count_bf = |p: &Player, f: fn(&ObjRec) -> bool| {
        p.battlefield.iter().filter(|b| f(&b.obj)).count() as u32
    };
    match name {
        "Priest of Titania" => obs
            .players
            .iter()
            .map(|p| count_bf(p, |o| ci_has(&o.subtypes, "elf")))
            .sum(),
        "Overgrown Battlement" => obs
            .players
            .iter()
            .find(|p| p.seat == seat)
            .map_or(0, |p| count_bf(p, |o| ci_has(&o.keywords, "defender"))),
        "Wall of Roots" => 1,
        _ => 0,
    }
}

fn try_pre_x_spell_mana(req: &Choose, chosen: &Candidate) -> Option<u64> {
    let (obs, me) = (&req.decision.observation, req.decision.acting_seat.as_str());
    let own = obs.players.iter().find(|p| p.seat == me)?;
    let sid = chosen.semantic.source_id.as_deref()?;
    is_x_spell(own.hand.iter().find(|c| c.object_id == sid)?).then_some(())?;
    own_mana_cands(req, own)
        .into_iter()
        .filter_map(|(_, nm, c)| {
            let y = dork_yield(obs, me, nm);
            (y > 0).then_some((y, c.candidate_id))
        })
        .max_by_key(|&(y, _)| y)
        .map(|(_, id)| id)
}

fn try_eldrazi_spawn_mana(req: &Choose) -> Option<u64> {
    let (obs, me) = (&req.decision.observation, req.decision.acting_seat.as_str());
    let own = obs.players.iter().find(|p| p.seat == me)?;
    let spawns: Vec<u64> = own_mana_cands(req, own)
        .into_iter()
        .filter(|&(_, nm, _)| matches!(nm, "Eldrazi Spawn Token" | "Eldrazi Scion Token"))
        .map(|(_, _, c)| c.candidate_id)
        .collect();
    let &first = spawns.first()?;
    let has_chrys = own
        .battlefield
        .iter()
        .any(|b| b.obj.card_name.as_deref() == Some("Writhing Chrysalis"));
    if has_chrys
        && obs
            .stack
            .iter()
            .any(|st| st.controller_seat != me && in_list(SPAWN_THREATS, st.card_name.as_deref()))
    {
        return Some(first);
    }
    let is_pre = main_kind(obs, me)?;
    if has_chrys {
        let opp_pow: i32 = obs
            .players
            .iter()
            .filter(|p| p.seat != me)
            .flat_map(|p| &p.battlefield)
            .filter(|b| !b.tapped && ci_has(&b.obj.types, "creature"))
            .map(|b| b.obj.power.unwrap_or(0).max(0))
            .sum();
        if is_pre || own.life > opp_pow {
            return Some(first);
        }
    }
    let lands = own
        .battlefield
        .iter()
        .filter(|b| !b.tapped && ci_has(&b.obj.types, "land"))
        .count() as u32;
    let base = lands.saturating_add(own.mana_pool.values().copied().sum());
    let max_m = base.saturating_add(spawns.len() as u32);
    let cast = castable_ids(req);
    let unlocks = own.hand.iter().any(|c| {
        !ci_has(&c.types, "land")
            && !cast.contains(&c.object_id.as_str())
            && c.mana_cost
                .as_deref()
                .map_or(c.mana_value > 0, has_gen_cost)
            && c.mana_value > base
            && c.mana_value <= max_m
    });
    unlocks.then_some(first)
}

fn try_non_autopay_mana_dork(req: &Choose) -> Option<u64> {
    let (obs, me) = (&req.decision.observation, req.decision.acting_seat.as_str());
    main_kind(obs, me)?;
    let own = obs.players.iter().find(|p| p.seat == me)?;
    let srcs = own
        .battlefield
        .iter()
        .filter(|b| {
            !b.tapped
                && (ci_has(&b.obj.types, "land")
                    || (!b.summoning_sick && in_list(SIMPLE_DORKS, b.obj.card_name.as_deref())))
        })
        .count() as u32;
    let base = srcs.saturating_add(own.mana_pool.values().copied().sum());
    let cast = castable_ids(req);
    let uncast: Vec<&ObjRec> = own
        .hand
        .iter()
        .filter(|c| !ci_has(&c.types, "land") && !cast.contains(&c.object_id.as_str()))
        .collect();
    let mc = own_mana_cands(req, own);
    let rep: Vec<(u32, u64)> = mc
        .iter()
        .filter_map(|&(_, nm, c)| {
            let y = dork_yield(obs, me, nm);
            (y > 0).then_some((y, c.candidate_id))
        })
        .collect();
    let rep_sum: u32 = rep.iter().map(|&(y, _)| y).sum();
    if !rep.is_empty()
        && (own.hand.iter().any(is_x_spell)
            || uncast
                .iter()
                .any(|c| c.mana_value <= base.saturating_add(rep_sum)))
    {
        return rep.into_iter().max_by_key(|&(y, _)| y).map(|(_, id)| id);
    }
    try_special_dork(&mc, own, &uncast, base.saturating_add(rep_sum))
}

fn try_special_dork(
    mc: &[(&str, &str, &Candidate)],
    own: &Player,
    uncast: &[&ObjRec],
    base: u32,
) -> Option<u64> {
    if uncast.is_empty() {
        return None;
    }
    let (mut distinct, mut special) = (BTreeSet::new(), Vec::new());
    for &(sid, nm, c) in mc {
        let prio = match nm {
            "Saruli Caretaker" => 2u8,
            "Lotus Petal" => 1u8,
            _ => continue,
        };
        distinct.insert(sid);
        let col = c
            .semantic
            .raw_semantic
            .get("mana_choice")
            .and_then(Value::str)
            .unwrap_or("G");
        special.push((prio, col, c.candidate_id));
    }
    let target = uncast
        .iter()
        .find(|c| c.mana_value <= base.saturating_add(distinct.len() as u32))?;
    let wanted = ["B", "G", "R", "U", "W"]
        .into_iter()
        .find(|col| {
            target
                .mana_cost
                .as_deref()
                .is_some_and(|m| m.contains(&format!("{{{col}}}")))
                && own.mana_pool.get(*col).copied().unwrap_or(0) == 0
        })
        .unwrap_or("G");
    special
        .iter()
        .filter(|&&(_, col, _)| col.eq_ignore_ascii_case(wanted))
        .max_by_key(|&&(p, _, _)| p)
        .or_else(|| special.iter().max_by_key(|&&(p, _, _)| p))
        .map(|&(_, _, id)| id)
}
