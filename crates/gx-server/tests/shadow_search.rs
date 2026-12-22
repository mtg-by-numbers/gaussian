// card-data: none (hand-built cards)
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
    BudgetStop, CandOrder, LeafMode, Prior, SearchConfig, SearchDecider, ShadowCatalog,
    ShadowConfig, ShadowPolicy, parse_cand_order,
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

fn write_synth_mlp3_cardlib(tag: &str, front: u32, tables: u32) -> PathBuf {
    let s = if tables > 0 {
        &gx_encode::rows::ROWS_4
    } else {
        &gx_encode::rows::ROWS_2
    };
    let (Rows::Fixed(opts) | Rows::Max(opts)) = s.options.rows;
    let put = |b: &mut Vec<u8>, t: &str, tail: &[u8]| {
        b.extend_from_slice(&(t.len() as u32).to_le_bytes());
        b.extend_from_slice(t.as_bytes());
        b.extend_from_slice(tail);
    };
    let (d_obj, d_hid, d_opt, d_pol) = (4u32, 8u32, 4u32, 4u32);
    let cfg_words = [d_obj, d_hid, d_opt, d_pol, 3, 0, 2, 0, tables, tables];
    let mut cfg_bytes = Vec::with_capacity(40);
    for w in cfg_words {
        cfg_bytes.extend_from_slice(&w.to_le_bytes());
    }
    let dense = |k: u32, n: u32| -> Vec<u8> {
        let mut v = vec![0u8; (k * n) as usize + n as usize * 4 + 8];
        let off = (k * n) as usize + n as usize * 4;
        v[off..off + 4].copy_from_slice(&1u32.to_le_bytes());
        v[off + 4..off + 8].copy_from_slice(&8u32.to_le_bytes());
        v
    };
    let ln = |n: u32| -> Vec<u8> {
        let mut v = vec![0u8; n as usize * 8];
        for i in 0..n as usize {
            v[i * 4..i * 4 + 4].copy_from_slice(&(256i32).to_le_bytes());
        }
        v
    };
    let tbl = |rows: u32, d: u32| -> Vec<u8> {
        if rows == 0 {
            Vec::new()
        } else {
            let mut v = vec![0u8; (rows * d) as usize + 4];
            let off = (rows * d) as usize;
            v[off..off + 4].copy_from_slice(&1u32.to_le_bytes());
            v
        }
    };
    let (seat_in, pol1_in) = (36 + 7 * d_obj, 3 * d_opt + 2 * d_hid);
    let layers: [(u8, u32, u32, Vec<u8>); 13] = [
        (0, 0, 10, cfg_bytes),
        (1, 136, d_obj, dense(136, d_obj)),
        (1, seat_in, d_hid, dense(seat_in, d_hid)),
        (1, 2 * d_hid, d_hid, dense(2 * d_hid, d_hid)),
        (3, d_hid, d_hid, ln(d_hid)),
        (1, d_hid, 1, dense(d_hid, 1)),
        (1, 32 + 4 * d_obj, d_opt, dense(32 + 4 * d_obj, d_opt)),
        (1, pol1_in, d_pol, dense(pol1_in, d_pol)),
        (1, d_pol, 1, dense(d_pol, 1)),
        (1, d_pol, 1, dense(d_pol, 1)),
        (1, d_pol, 1, dense(d_pol, 1)),
        (4, tables, d_obj, tbl(tables, d_obj)),
        (4, tables, d_opt, tbl(tables, d_opt)),
    ];
    let mut b = [vec![], vec![], vec![], vec![], vec![2, 0], vec![]];
    put(&mut b[0], &format!("mlp3-{tag}-f{front}"), &[]);
    put(&mut b[1], s.name, &s.hash().to_le_bytes());
    put(&mut b[2], "", &[0; 8]);
    put(&mut b[3], "mlp", &{
        let mut a = [0u8; 6];
        a[0..2].copy_from_slice(&3u16.to_le_bytes());
        a[2..6].copy_from_slice(&front.to_le_bytes());
        a
    });
    put(&mut b[4], "value", &[1, 2, 0, 1, 1]);
    put(&mut b[4], "policy", &[2, opts as u8, (opts >> 8) as u8, 2, 0]);
    b[5].extend_from_slice(&(layers.len() as u16).to_le_bytes());
    let hdr_len = 26 + b.iter().map(|v| 10 + v.len()).sum::<usize>() + layers.len() * 17;
    let mut off = hdr_len.div_ceil(64) * 64;
    let mut offs = Vec::with_capacity(layers.len());
    for (kind, k, n, body) in &layers {
        let loff = off;
        offs.push(loff);
        b[5].push(*kind);
        b[5].extend_from_slice(&k.to_le_bytes());
        b[5].extend_from_slice(&n.to_le_bytes());
        b[5].extend_from_slice(&(loff as u32).to_le_bytes());
        b[5].extend_from_slice(&(body.len() as u32).to_le_bytes());
        off = (off + body.len()).div_ceil(64) * 64;
    }
    let mut out = b"gxnet/2\0\0\0\x01\0".to_vec();
    out.extend_from_slice(&(offs[0] as u32).to_le_bytes());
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
    for (loff, (_, _, _, body)) in offs.into_iter().zip(layers) {
        out.resize(loff, 0);
        out.extend_from_slice(&body);
    }
    let dig = out[24..].iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    out[16..24].copy_from_slice(&dig.to_le_bytes());
    let path = std::env::temp_dir().join(format!(
        "gx_shadow_mlp3_{}_{tag}_f{front}.gxnet",
        std::process::id()
    ));
    std::fs::write(&path, &out).unwrap();
    path
}

#[test]
fn search_decider_requires_cardlib_for_front6_and_front7_and_rejects_custom_catalog_for_front7() {
    use gx_encode::facts::{CARDLIB_DIM, CardLib};

    let f6 = write_synth_mlp3_cardlib("cl6", 6, 0);
    let f7 = write_synth_mlp3_cardlib("cl7", 7, 8);
    let mut gxcl = Vec::with_capacity(24);
    gxcl.extend_from_slice(b"GXCL");
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
    gxcl.extend_from_slice(&0u32.to_le_bytes());
    gxcl.extend_from_slice(&0x9988_7766u64.to_le_bytes());
    let lib = Arc::new(CardLib::parse(&gxcl).unwrap());

    // Without CardLib (and assuming GX_CARDLIB unset in tests), front=6 and front=7 must fail loudly.
    if std::env::var_os("GX_CARDLIB").is_none() {
        for p in [&f6, &f7] {
            let sc = SearchConfig {
                net_path: Some(p.clone()),
                ..SearchConfig::default()
            };
            let err = SearchDecider::new(sc)
                .err()
                .expect("missing CardLib must fail");
            assert!(err.contains("CardLib"), "unexpected err: {err}");
        }
    }

    // With explicit --cardlib: front=6 succeeds on Custom catalog; front=7 requires real catalog.
    let mut sc6 = SearchConfig::default();
    (sc6.net_path, sc6.cardlib, sc6.sims, sc6.decision_ms) =
        (Some(f6.clone()), Some(Arc::clone(&lib)), 4, 0);
    let mut pol6 = ShadowPolicy::new_search(ShadowConfig::default(), synth_catalog(), sc6)
        .expect("front=6 with CardLib must succeed");
    pol6.game_start(&game_start());
    assert!([10, 11, 12].contains(&pol6.choose(&choose_req(5, ""))));

    let mut sc7 = SearchConfig::default();
    (sc7.net_path, sc7.cardlib) = (Some(f7.clone()), Some(lib));
    let err = ShadowPolicy::new_search(ShadowConfig::default(), synth_catalog(), sc7)
        .err()
        .expect("front=7 on Custom catalog must fail cleanly");
    assert!(err.contains("real Oracle catalog"), "unexpected err: {err}");

    let _ = (std::fs::remove_file(f6), std::fs::remove_file(f7));
}

#[test]
fn search_config_defaults_and_upgraded_knobs_run_cleanly() {
    let def = SearchConfig::default();
    assert_eq!(def.cpuct, None);
    assert_eq!(def.fpu, None);
    assert_eq!(def.cand_order, None);
    assert!(!def.hold_world);
    assert!(!def.tt);
    assert_eq!(def.urgency, None);

    assert_eq!(parse_cand_order("key").unwrap(), CandOrder::Key);
    assert_eq!(parse_cand_order("rank").unwrap(), CandOrder::Rank);
    assert_eq!(parse_cand_order("side").unwrap(), CandOrder::Side);
    assert_eq!(parse_cand_order("net").unwrap(), CandOrder::Net);
    assert!(parse_cand_order("other").is_err());

    let mut pol = policy((42, 48, 0, 8), |c| {
        c.cpuct = Some(49152);
        c.fpu = Some(16384);
        c.cand_order = Some(CandOrder::Net);
        c.hold_world = true;
        c.tt = true;
        c.urgency = Some(4096);
    });
    let pick = pol.choose(&choose_req(6, ""));
    assert!([10, 11, 12].contains(&pick));
    assert_eq!((pol.stats().mapped_ok, pol.stats().fallbacks), (1, 0));
    let j = parse(pol.stats_json().unwrap().as_bytes()).unwrap();
    let s = j.get("search").unwrap();
    assert_eq!(s.get("search_calls").unwrap().uint(), Some(1));
    assert!(s.get("sims_total").unwrap().uint().unwrap() >= 8);
}
