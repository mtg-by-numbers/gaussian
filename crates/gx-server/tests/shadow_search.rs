//! Integration tests for `gx-server::shadow::search` (`SearchDecider`, anytime `BudgetStop`,
//! synthetic 2-seat `gxnet/2` loading, stats JSON, and no-leak property).

gx_alloc::install!();

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gx_bench::real::RealBook;
use gx_encode::Rows;
use gx_front::ir::{ability::*, card::Card, cost::*, effect::*, filter::CardType};
use gx_front::json::parse;
use gx_front::lower::Lowered;
use gx_search::sim::Stop;
use gx_server::sbagent::msg::{Choose, GameStart, parse_choose, parse_game_start};
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{
    BudgetStop, LeafMode, Prior, SearchConfig, SearchDecider, ShadowCatalog, ShadowConfig,
    ShadowPolicy,
};

fn synth_catalog() -> ShadowCatalog {
    let mut land = Card {
        types: vec![CardType::Land],
        ..Card::default()
    };
    land.abilities.push(Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            effects: vec![Effect::AddMana(vec![(Mana::B, 1)])],
            ..Default::default()
        },
    });
    let mut sp = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        ..Card::default()
    };
    sp.cost = Some(ManaCost {
        generic: 1,
        ..ManaCost::default()
    });
    let low = |id: &str, card| Lowered {
        oracle_id: id.into(),
        card,
        ..Default::default()
    };
    let (l, s) = (low("synth-grove", land), low("synth-sprite", sp));
    let book = RealBook::of(&[&l, &s]).unwrap_or_else(|e| panic!("{e}"));
    ShadowCatalog::custom(Arc::new(book), vec!["Grove".into(), "Sprite".into()])
}

fn game_start() -> GameStart {
    parse_game_start(&parse(br#"{"game_id":"s-search","seat":"p0","agent_seed":19,"own_deck":{"deck_id":"d0","name":"D0","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]},"opponent_deck":{"deck_id":"d1","name":"D1","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]}}"#).unwrap())
}

fn choose_req(step: u64, opp_hand: &str) -> Choose {
    let raw = format!(
        r#"{{"game_id":"s-search","clock":{{"remaining_ms":60000,"max_decision_ms":2000}},"decision":{{"acting_seat":"p0","seat_step":{step},"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":3,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":35,"hand":[{{"object_id":"h1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{{"types":["land"],"mana_value":0}}}},{{"object_id":"h2","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{{"types":["creature"],"mana_value":1,"power":2,"toughness":2}}}}],"battlefield":[{{"object_id":"b1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["land"],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}},{{"object_id":"b2","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["land"],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":36,"hand":[{opp_hand}],"battlefield":[{{"object_id":"o1","card_name":"Grove","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{{"types":["land"],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}},{{"object_id":"o2","card_name":"Sprite","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{{"types":["creature"],"mana_value":1,"power":2,"toughness":2}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}}],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{{"candidate_id":10,"semantic":{{"kind":"pass"}}}},{{"candidate_id":11,"semantic":{{"kind":"play_land","source":{{"object_id":"h1"}}}}}},{{"candidate_id":12,"semantic":{{"kind":"cast_spell","source":{{"object_id":"h2"}}}}}}]}}}}"#
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

fn write_synth_gxnet(tag: &str, seats: u8) -> PathBuf {
    let s = &gx_encode::rows::ROWS_2;
    let (Rows::Fixed(opts) | Rows::Max(opts)) = s.options.rows;
    let put = |b: &mut Vec<u8>, t: &str, tail: &[u8]| {
        b.extend_from_slice(&(t.len() as u32).to_le_bytes());
        b.extend_from_slice(t.as_bytes());
        b.extend_from_slice(tail);
    };
    let mut b = [vec![], vec![], vec![], vec![], vec![2, 0], vec![0, 0]];
    put(&mut b[0], &format!("synth-{tag}-{seats}"), &[]);
    put(&mut b[1], s.name, &s.hash().to_le_bytes());
    put(&mut b[2], "", &[0; 8]);
    put(&mut b[3], "uniform", &[1, 0, 0, 0, 0, 0]);
    put(&mut b[4], "value", &[1, seats, 0, 1, 1]);
    put(
        &mut b[4],
        "policy",
        &[2, opts as u8, (opts >> 8) as u8, 2, 0],
    );
    let data = (26 + b.iter().map(|v| 10 + v.len()).sum::<usize>()).div_ceil(64) * 64;
    let mut out = b"gxnet/2\0\0\0\x01\0".to_vec();
    out.extend_from_slice(&(data as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 6, 0]);
    for (t, body) in [*b"NAME", *b"ENC ", *b"VOC ", *b"ARCH", *b"HEAD", *b"LAYR"]
        .into_iter()
        .zip(b)
    {
        out.extend_from_slice(&t);
        out.extend_from_slice(&[1, 0]);
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
    }
    out.resize(data, 0);
    let dig = out[24..].iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    out[16..24].copy_from_slice(&dig.to_le_bytes());
    let path = std::env::temp_dir().join(format!(
        "gx_shadow_search_{}_{tag}_{seats}.gxnet",
        std::process::id()
    ));
    std::fs::write(&path, &out).unwrap();
    path
}

fn policy(
    (seed, sims, ms, min_sims): (u64, u32, u64, u32),
    f: impl FnOnce(&mut SearchConfig),
) -> ShadowPolicy<SearchDecider> {
    let mut cfg = SearchConfig::default();
    (cfg.sims, cfg.decision_ms, cfg.min_sims) = (sims, ms, min_sims);
    f(&mut cfg);
    let sc = ShadowConfig {
        seed,
        verbose_stats: true,
        ..ShadowConfig::default()
    };
    let mut p = ShadowPolicy::new_search(sc, synth_catalog(), cfg).unwrap();
    p.game_start(&game_start());
    p
}

fn stat(p: &ShadowPolicy<SearchDecider>, k: &str) -> u64 {
    parse(p.stats_json().unwrap().as_bytes())
        .unwrap()
        .get("search")
        .unwrap()
        .get(k)
        .unwrap()
        .uint()
        .unwrap()
}

#[test]
fn search_decider_played_mode_returns_mapped_candidate() {
    let mut pol = policy((7, 12, 0, 4), |_| {});
    assert!([10, 11, 12].contains(&pol.choose(&choose_req(1, ""))));
    assert_eq!((pol.stats().mapped_ok, pol.stats().fallbacks), (1, 0));
    let ch = parse_choose(&parse(br#"{"game_id":"s-search","decision":{"acting_seat":"p0","seat_step":2,"context":{"kind":"choice"},"observation":{"viewer":"p0","turn":3,"phase_step":"precombat_main","active_seat":"p0","players":[]},"candidates":[{"candidate_id":20,"semantic":{"kind":"choose_target","target":{"player":"p0"}}},{"candidate_id":21,"semantic":{"kind":"choose_target","target":{"player":"p1"}}}]}}"#).unwrap());
    assert!([20, 21].contains(&pol.choose(&ch)));
    assert_eq!(
        pol.stats().fallback_reasons.get("choice:choose_target"),
        Some(&1)
    );
    assert_eq!(stat(&pol, "search_calls"), 1);
}

#[test]
fn search_decider_with_synth_net_pure_mix_seat_check_and_stats() {
    let (net2, net1) = (write_synth_gxnet("s2", 2), write_synth_gxnet("s1", 1));
    let mut bad = SearchConfig::default();
    (bad.net_path, bad.leaf_mode) = (Some(net1.clone()), Some(LeafMode::Mix));
    assert!(SearchDecider::new(bad).is_err());
    for mode in [LeafMode::Pure, LeafMode::Mix] {
        let mut pol = policy((0, 12, 0, 4), |c| {
            (c.leaf_mode, c.prior, c.net_path) = (Some(mode), Some(Prior::Net), Some(net2.clone()));
        });
        assert!([10, 11, 12].contains(&pol.choose(&choose_req(2, ""))));
        assert!(stat(&pol, "search_calls") >= 1 && stat(&pol, "sims_total") >= 1);
    }
    let _ = (std::fs::remove_file(net2), std::fs::remove_file(net1));
}

#[allow(clippy::disallowed_methods, reason = "a test deadline is real time")]
fn now() -> Instant {
    Instant::now()
}

#[test]
fn anytime_budget_stop_caps_sims_and_uses_root_visits() {
    let mut stop = BudgetStop {
        deadline: now().checked_sub(Duration::from_millis(1)),
        min_sims: 2,
    };
    assert!(!stop.stop(0) && !stop.stop(1) && stop.stop(2));
    let mut pol = policy((0, 500, 1, 2), |c| c.stop_early = false);
    assert!([10, 11, 12].contains(&pol.choose(&choose_req(3, ""))));
    assert_eq!(pol.stats().fallbacks, 0);
    let (sims, hits) = (stat(&pol, "sims_total"), stat(&pol, "deadline_hits"));
    assert!(
        (2..500).contains(&sims) && hits >= 1,
        "sims={sims}, hits={hits}"
    );
}

#[test]
fn search_policy_no_leak_on_hidden_opponent_zones() {
    let net2 = write_synth_gxnet("noleak", 2);
    let set = |c: &mut SearchConfig| {
        (c.leaf_mode, c.prior, c.net_path) =
            (Some(LeafMode::Mix), Some(Prior::Net), Some(net2.clone()));
    };
    let hand_a = r#"{"object_id":"oh1","card_name":"Grove","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["land"],"mana_value":0}},{"object_id":"oh2","card_name":"Grove","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}"#;
    let hand_b = r#"{"object_id":"oh1","card_name":"Sprite","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["creature"],"mana_value":1,"power":2,"toughness":2}},{"object_id":"oh2","card_name":"Sprite","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["creature"],"mana_value":1,"power":2,"toughness":2}}"#;
    let (mut pa, mut pb) = (policy((99, 16, 0, 4), set), policy((99, 16, 0, 4), set));
    assert_eq!(
        pa.choose(&choose_req(4, hand_a)),
        pb.choose(&choose_req(4, hand_b))
    );
    let _ = std::fs::remove_file(net2);
}
