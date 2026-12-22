// card-data: none (hand-built cards)
//! Integration tests for `gx-server::shadow::multidet`: multi-determinization
//! priority/combat search, wall-clock budget enforcement, and `TestNoLeak`.

gx_alloc::install!();

use core::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gx_bench::real::RealBook;
use gx_front::ir::{ability::*, card::Card, cost::*, effect::*, filter::CardType};
use gx_front::{json::parse, lower::Lowered};
use gx_server::sbagent::msg::{Choose, GameStart, parse_choose, parse_game_start};
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{
    CandOrder, SearchConfig, SearchDecider, ShadowCatalog, ShadowConfig, ShadowPolicy, ShadowStats,
    multidet::{
        choose_priority_distribution_with_prior, choose_priority_with_prior, vote_combat,
    },
    stage,
};
use gx_state::{event::EmitStore, store::n4::Store, zone};

fn synth_catalog() -> ShadowCatalog {
    let (mut land, mut body, mut sp) = (Card::default(), Body::default(), Card::default());
    land.types.push(CardType::Land);
    body.effects.push(Effect::AddMana(vec![(Mana::B, 1)]));
    let (mut cost, limits) = (Cost::default(), Limits::default());
    cost.parts.push(CostPart::Tap);
    land.abilities
        .push(Ability::Activated { cost, limits, body });
    let mc = ManaCost {
        generic: 1,
        ..Default::default()
    };
    (sp.types, sp.pt, sp.cost) = (vec![CardType::Creature], Some((2, 2)), Some(mc));
    let (mut l, mut s) = (Lowered::default(), Lowered::default());
    (l.oracle_id, l.card, s.oracle_id, s.card) = ("md-grove".into(), land, "md-sprite".into(), sp);
    let book = Arc::new(RealBook::of(&[&l, &s]).unwrap());
    ShadowCatalog::custom(book, vec!["Grove".into(), "Sprite".into()])
}
fn game_start() -> GameStart {
    parse_game_start(&parse(br#"{"game_id":"s-md","seat":"p0","agent_seed":19,"own_deck":{"deck_id":"d0","name":"D0","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]},"opponent_deck":{"deck_id":"d1","name":"D1","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]}}"#).unwrap())
}
fn priority_req(step: u64, opp_hc: u64, opp_lc: u64) -> Choose {
    let raw = format!(
        r#"{{"game_id":"s-md","clock":{{"remaining_ms":60000,"max_decision_ms":2000}},"decision":{{"acting_seat":"p0","seat_step":{step},"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":3,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":35,"hand":[{{"object_id":"h1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{{"types":["land"],"mana_value":0}}}},{{"object_id":"h2","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{{"types":["creature"],"mana_value":1,"power":2,"toughness":2}}}}],"battlefield":[{{"object_id":"b1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["land"],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}},{{"object_id":"b2","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["land"],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":{opp_hc},"library_count":{opp_lc},"hand":[],"battlefield":[{{"object_id":"o1","card_name":"Grove","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{{"types":["land"],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}}],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{{"candidate_id":10,"semantic":{{"kind":"pass"}}}},{{"candidate_id":11,"semantic":{{"kind":"play_land","source":{{"object_id":"h1"}}}}}},{{"candidate_id":12,"semantic":{{"kind":"cast_spell","source":{{"object_id":"h2"}}}}}}]}}}}"#
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}
fn combat_req(step: u64) -> Choose {
    let raw = format!(
        r#"{{"game_id":"s-md","clock":{{"remaining_ms":60000,"max_decision_ms":2000}},"decision":{{"acting_seat":"p0","seat_step":{step},"group":{{"group_id":7,"substep_index":0,"substep_count":1}},"context":{{"kind":"choice"}},"observation":{{"viewer":"p0","turn":4,"phase_step":"declare_attackers","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"hand_count":0,"library_count":35,"hand":[],"battlefield":[{{"object_id":"c1","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["creature"],"mana_value":1,"power":2,"toughness":2}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"hand_count":3,"library_count":35,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{{"candidate_id":20,"semantic":{{"kind":"declare_attack","attacker":{{"object_id":"c1"}},"defender":null}}}},{{"candidate_id":21,"semantic":{{"kind":"declare_attack","attacker":{{"object_id":"c1"}},"defender":{{"player":"p1"}}}}}}]}}}}"#
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}
fn policy(a: (u64, u32, u32, u64, u32), stop: bool) -> ShadowPolicy<SearchDecider> {
    let (mut c, mut sc) = (SearchConfig::default(), ShadowConfig::default());
    (c.determinizations, c.sims, c.decision_ms) = (a.1, a.2, a.3);
    (c.min_sims, c.stop_early, sc.seed, sc.verbose_stats) = (a.4, stop, a.0, true);
    let mut p = ShadowPolicy::new_search(sc, synth_catalog(), c).unwrap();
    p.game_start(&game_start());
    p
}
fn stat(p: &ShadowPolicy<SearchDecider>, k: &str) -> u64 {
    let j = parse(p.stats_json().unwrap().as_bytes()).unwrap();
    j.get("search").unwrap().get(k).unwrap().uint().unwrap()
}
fn hidden_canary(g: &mut Store) -> u64 {
    let (r, mut h) = (g.regions(), 0xcbf2_9ce4_8422_2325u64);
    for z in [zone::hand(1), zone::library(1), zone::library(0)] {
        for &si in zone::segment(r.order, r.zones, r.index, z) {
            let w = (u64::from(r.slots[usize::from(si)].card) << 16) | u64::from(si);
            h = (h ^ w).wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}
#[allow(clippy::disallowed_methods, reason = "a test deadline is real time")]
fn now() -> Instant {
    Instant::now()
}

#[test]
fn multidet_runs_four_redeals_and_votes_combat() {
    let mut pol = policy((7, 4, 64, 0, 8), true);
    assert!([10, 11, 12].contains(&pol.choose(&priority_req(1, 3, 35))));
    assert_eq!((pol.stats().mapped_ok, pol.stats().fallbacks), (1, 0));
    assert!(stat(&pol, "search_calls") == 1 && stat(&pol, "determinizations_total") >= 4);
    assert!([20, 21].contains(&pol.choose(&combat_req(2))) && pol.stats().fallbacks == 0);
    assert!(stat(&pol, "determinizations_total") >= 8);
    let m = |xs: &[(&str, &str)]| -> BTreeMap<String, Option<String>> {
        xs.iter()
            .map(|&(k, v)| (k.into(), Some(v.into())))
            .collect()
    };
    let (p0, p1) = (m(&[("a", "p1"), ("b", "p1")]), m(&[("a", "p1")]));
    let p2 = m(&[("b", "p1")]);
    let c = vote_combat(&[p0, p1.clone(), p1, p2.clone()]);
    assert!(c.get("a") == Some(&Some("p1".into())) && c.get("b") == Some(&Some("p1".into())));
    assert!(!vote_combat(&[p2, m(&[]), m(&[])]).contains_key("b"));
}
#[test]
fn multidet_enforces_wall_clock_budget() {
    let mut pol = policy((11, 8, 800, 10, 2), false);
    let (t0, pick) = (now(), pol.choose(&priority_req(3, 3, 35)));
    assert!([10, 11, 12].contains(&pick) && pol.stats().fallbacks == 0);
    assert!(t0.elapsed() < Duration::from_secs(2));
    assert!(stat(&pol, "determinizations_total") >= 1 && stat(&pol, "sims_total") < 800);
}
#[test]
fn multidet_no_leak_on_hidden_opponent_zones() {
    let sess = synth_catalog().build_session(&game_start(), 99);
    let base = priority_req(4, 3, 35);
    let mut sa = stage::stage_observation(&sess, &base, 101).unwrap();
    let mut sb = stage::stage_observation(&sess, &base, 202).unwrap();
    assert_ne!(hidden_canary(&mut sa.buf.0), hidden_canary(&mut sb.buf.0));
    let mut fork = sa.buf.0;
    let r = fork.regions();
    for z in [zone::library(0), zone::library(1)] {
        let hd = r.zones[usize::from(r.index[usize::from(z)])];
        r.order[usize::from(hd.start)..usize::from(hd.start + hd.len)].reverse();
    }
    let oh = r.zones[usize::from(r.index[usize::from(zone::hand(1))])];
    r.slots[usize::from(r.order[usize::from(oh.start)])].card ^= 3;
    let n = |z| zone::segment(r.order, r.zones, r.index, z).len() as u64;
    let req_b = priority_req(4, n(zone::hand(1)), n(zone::library(1)));
    assert_ne!(hidden_canary(&mut sa.buf.0), hidden_canary(&mut fork));
    assert_eq!(base, req_b);
    let mut pa = policy((99, 4, 32, 0, 4), true);
    let mut pb = policy((99, 4, 32, 0, 4), true);
    assert_eq!(pa.choose(&base), pb.choose(&req_b));
    assert_eq!(stat(&pa, "determinizations_total"), 4);
}

#[test]
fn multidet_distribution_matches_priority_winner_and_q_scale() {
    let sess = synth_catalog().build_session(&game_start(), 31);
    let req = priority_req(5, 3, 35);
    let mut cfg = SearchConfig::default();
    (cfg.determinizations, cfg.sims, cfg.decision_ms, cfg.min_sims) = (4, 64, 0, 8);
    cfg.hold_world = true;
    cfg.tt = true;
    cfg.fpu = Some(16384);
    cfg.cand_order = Some(CandOrder::Net);
    cfg.urgency = Some(4096);

    let mut dec_dist = SearchDecider::new(cfg.clone()).unwrap();
    let mut dec_pick = SearchDecider::new(cfg).unwrap();
    let (mut st_dist, mut st_pick) = (ShadowStats::default(), ShadowStats::default());

    let prior = |s: &mut gx_server::shadow::StagedState, _: &gx_server::shadow::map::CandidateMap| {
        Some(vec![0i32; s.codes.len()])
    };
    let dist =
        choose_priority_distribution_with_prior(&mut dec_dist, (&sess, &req, 777), &mut st_dist, prior)
            .unwrap();
    let pick =
        choose_priority_with_prior(&mut dec_pick, (&sess, &req, 777), &mut st_pick, prior).unwrap();

    assert!(!dist.is_empty());
    let mut total_det_wins = 0u32;
    for (&wid, &(visits, q_sum_q16, det_wins)) in &dist {
        assert!([10, 11, 12].contains(&wid));
        assert!(visits > 0);
        let mean_q = q_sum_q16 / (visits as i64);
        assert!(
            (0..=80_000).contains(&mean_q),
            "unexpected Q16 mean {mean_q} for wire {wid}"
        );
        total_det_wins += det_wins;
    }
    assert_eq!(total_det_wins, 4);

    let key = |&(&w, &(v, q, m)): &(&u64, &(u64, i64, u32))| (v, q, m, Reverse(w));
    let expected = dist.iter().max_by_key(key).map(|(&w, _)| w);
    assert_eq!(expected, pick);
}

#[test]
fn multidet_nonuniform_root_prior_and_consecutive_hold_world_reuse_pool() {
    let sess = synth_catalog().build_session(&game_start(), 53);
    let req_a = priority_req(6, 3, 35);
    let req_b = priority_req(7, 3, 35);
    let mut cfg = SearchConfig::default();
    (cfg.determinizations, cfg.sims, cfg.decision_ms, cfg.min_sims) = (3, 48, 0, 8);
    cfg.hold_world = true;
    cfg.tt = true;
    cfg.fpu = Some(16384);
    cfg.cand_order = Some(CandOrder::Net);
    cfg.urgency = Some(4096);
    cfg.cpuct = Some(49152);

    let mut dec = SearchDecider::new(cfg.clone()).unwrap();
    let mut fresh = SearchDecider::new(cfg).unwrap();
    let (mut st, mut st_fresh) = (ShadowStats::default(), ShadowStats::default());

    let favor_wire = |target_wire: u64| {
        move |s: &mut gx_server::shadow::StagedState,
              cmap: &gx_server::shadow::map::CandidateMap| {
            let mut logits = vec![-524_288i32; s.codes.len()];
            if let Some(&idx) = cmap.wire_to_code.get(&target_wire) {
                logits[idx] = 524_288;
            }
            Some(logits)
        }
    };

    // Decision 1: strongly favor wire 12 (cast Sprite) with non-uniform logits + CandOrder::Net.
    let dist_a = choose_priority_distribution_with_prior(
        &mut dec,
        (&sess, &req_a, 901),
        &mut st,
        favor_wire(12),
    )
    .unwrap();
    assert!(!dist_a.is_empty());
    let key = |&(&w, &(v, q, m)): &(&u64, &(u64, i64, u32))| (v, q, m, Reverse(w));
    assert_eq!(dist_a.iter().max_by_key(key).map(|(&w, _)| w), Some(12));

    // Decision 2 on the same SearchDecider: reuses ReusePool (World, SeatRoot, SnapBufs, Held)
    // and must match a fresh SearchDecider bit-for-bit on the exact same decision & seed.
    let dist_b_reused = choose_priority_distribution_with_prior(
        &mut dec,
        (&sess, &req_b, 902),
        &mut st,
        favor_wire(11),
    )
    .unwrap();
    let dist_b_fresh = choose_priority_distribution_with_prior(
        &mut fresh,
        (&sess, &req_b, 902),
        &mut st_fresh,
        favor_wire(11),
    )
    .unwrap();
    assert!(!dist_b_reused.is_empty());
    assert_eq!(dist_b_reused, dist_b_fresh);
    assert_eq!(dec.stats().determinizations_total, 6);
}
