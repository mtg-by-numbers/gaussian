//! Integration tests for `gx-server::shadow::redeal` and `shadow::belief`:
//! exact positional library placement, unpinned searching scatter,
//! `x_public_history_v1` Spec 6.7 tracking, hidden-decklist Bayesian posterior
//! inference, token/spell-copy exclusion, determinism and stats accounting.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gx_front::json::parse;
use gx_server::sbagent::msg::{Choose, Deck, GameStart, parse_choose, parse_game_start};
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{
    ShadowCatalog, ShadowConfig, ShadowPolicy, parse_deck_catalog_json, stage,
};
use gx_state::event::EmitStore;
use gx_state::zone;
use gx_view::ce::part::NoProgram;

fn zone_cards(staged: &mut stage::StagedState, z: u8) -> Vec<u16> {
    let r = staged.buf.0.regions();
    zone::segment(r.order, r.zones, r.index, z)
        .iter()
        .map(|&si| r.slots[usize::from(si)].card)
        .collect()
}

fn count_cards(ids: &[u16]) -> BTreeMap<u16, u32> {
    let mut m = BTreeMap::new();
    for &c in ids {
        *m.entry(c).or_default() += 1;
    }
    m
}

fn custom_cat() -> ShadowCatalog {
    ShadowCatalog::custom(Arc::new(NoProgram), Vec::new())
}

fn gs_json(own_list: &str, opp_deck: &str, known_cards: bool) -> GameStart {
    let raw = format!(
        r#"{{"game_id":"b1","seat":"p0","agent_seed":19,"own_deck":{{"deck_id":"d0","name":"Own","decklist":[{own_list}]}},"opponent_deck":{opp_deck},"rules":{{"opponent_decklist":"visible"}},"engine_profile":{{"observation":{{"known_cards":{known_cards}}}}}}}"#
    );
    parse_game_start(&parse(raw.as_bytes()).unwrap())
}

fn choose_json(
    step: u64,
    (p0_lib, p1_hand, p1_lib): (u32, u32, u32),
    p1_bf: &str,
    stack: &str,
    known: &str,
    hist: &str,
) -> Choose {
    let ext = if hist.is_empty() {
        String::new()
    } else {
        format!(
            r#","extensions":{{"x_public_history_v1":{{"schema":"x_public_history_v1","events":[{hist}]}}}}"#
        )
    };
    let raw = format!(
        r#"{{"game_id":"b1","decision":{{"acting_seat":"p0","seat_step":{step},"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":2,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played_this_turn":0,"hand_count":0,"library_count":{p0_lib},"hand":[],"battlefield":[],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"lands_played_this_turn":0,"hand_count":{p1_hand},"library_count":{p1_lib},"hand":[],"battlefield":[{p1_bf}],"graveyard":[],"exile":[]}}],"stack":[{stack}],"known":[{known}]}},"candidates":[{{"candidate_id":0,"semantic":{{"kind":"pass"}}}},{{"candidate_id":1,"semantic":{{"kind":"pass"}}}}]{ext}}}}}"#
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

#[test]
fn exact_library_positions_top_and_bottom() {
    let deck = r#"{"name":"Drossforge Bridge","count":5},{"name":"Forest","count":5},{"name":"Swamp","count":5},{"name":"Writhing Chrysalis","count":5}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp, true);
    let cat = custom_cat();

    // Alphabetical `known` order places bottomed Bridge first and top Chrysalis last.
    let known = r#"
        {"owner_seat":"p0","zone":"library","card_name":"Drossforge Bridge","object_id":null,"position_from_top":19,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Forest","object_id":null,"position_from_top":null,"position_from_bottom":1,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Swamp","object_id":null,"position_from_top":1,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Writhing Chrysalis","object_id":null,"position_from_top":0,"position_from_bottom":null,"how":"looked_at"}
    "#;
    let req = choose_json(1, (20, 4, 16), "", "", known, "");

    // Default `ShadowConfig` enables belief redeal out of the box.
    let mut sess = cat.build_session(&gs, 7);
    sess.observe(&req);
    let mut st = stage::stage_board(&sess, &req, 42);
    let lib = zone_cards(&mut st, zone::library(0));
    assert_eq!(lib.len(), 20);
    assert_eq!(lib[0], sess.name_to_card["Writhing Chrysalis"]);
    assert_eq!(lib[1], sess.name_to_card["Swamp"]);
    assert_eq!(lib[18], sess.name_to_card["Forest"]);
    assert_eq!(lib[19], sess.name_to_card["Drossforge Bridge"]);
    assert!(st.belief_stats.active);
    assert_eq!(st.belief_stats.known_top_cards, 2);
    assert_eq!(st.belief_stats.known_bottom_cards, 2);
    let counts = count_cards(&lib);
    for nm in ["Drossforge Bridge", "Forest", "Swamp", "Writhing Chrysalis"] {
        assert_eq!(counts[&sess.name_to_card[nm]], 5);
    }

    // Opting out (`belief_redeal: false`) restores legacy alphabetical `known` order.
    let cfg_legacy = ShadowConfig {
        seed: 7,
        belief_redeal: false,
        ..ShadowConfig::default()
    };
    let sess_legacy = cat.build_session_with_config(&gs, &cfg_legacy);
    let mut st_leg = stage::stage_board(&sess_legacy, &req, 42);
    let lib_leg = zone_cards(&mut st_leg, zone::library(0));
    assert_eq!(lib_leg[0], sess_legacy.name_to_card["Drossforge Bridge"]);
    assert!(!st_leg.belief_stats.active);
}

#[test]
fn searching_unpinned_library_cards_bind_without_clumping_at_top() {
    let deck = r#"{"name":"Forest","count":10},{"name":"Mountain","count":10},{"name":"Swamp","count":10}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp, true);
    let cat = custom_cat();
    let sess = cat.build_session(&gs, 0);
    let known = r#"
        {"owner_seat":"p0","zone":"library","card_name":"Forest","object_id":"s1","position_from_top":null,"position_from_bottom":null,"how":"searching"},
        {"owner_seat":"p0","zone":"library","card_name":"Mountain","object_id":"s2","position_from_top":null,"position_from_bottom":null,"how":"searching"},
        {"owner_seat":"p0","zone":"library","card_name":"Swamp","object_id":null,"position_from_top":0,"position_from_bottom":null,"how":"looked_at"}
    "#;
    let req = choose_json(1, (30, 5, 25), "", "", known, "");

    let mut s1_positions = BTreeSet::new();
    for seed in 1..=25u64 {
        let mut st = stage::stage_board(&sess, &req, seed);
        let lib = zone_cards(&mut st, zone::library(0));
        assert_eq!(lib[0], sess.name_to_card["Swamp"]);
        let o1 = st.v2_to_obj.get("s1").copied().expect("s1 bound");
        let o2 = st.v2_to_obj.get("s2").copied().expect("s2 bound");
        let r = st.buf.0.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::library(0));
        let p1 = seg.iter().position(|&sl| sl == o1.slot).expect("s1 in lib");
        let p2 = seg.iter().position(|&sl| sl == o2.slot).expect("s2 in lib");
        assert_ne!(p1, 0);
        assert_ne!(p2, 0);
        s1_positions.insert(p1);
    }
    assert!(
        s1_positions.len() > 5,
        "searching card should scatter across unpinned slots, got {s1_positions:?}"
    );
}

#[test]
fn public_history_bounce_tutor_cast_and_hidden_exit() {
    let deck = r#"{"name":"Snow-Covered Forest","count":10},{"name":"Squadron Hawk","count":4},{"name":"Island","count":16}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp, false);
    let cat = custom_cat();
    let mut sess = cat.build_session(&gs, 0);
    let forest = sess.name_to_card["Snow-Covered Forest"];
    let hawk = sess.name_to_card["Squadron Hawk"];

    // Step 1: opponent bounces Forest to hand + tutors 2 Squadron Hawks (unnamed lib->hand + revealed).
    let h1 = r#"
        {"kind":"zone_move","owner_seat":"p1","card":{"object_id":null,"card_name":"Snow-Covered Forest","owner_seat":"p1"},"from":{"zone":"battlefield"},"to":{"zone":"hand"}},
        {"kind":"zone_move","owner_seat":"p1","card":null,"from":{"zone":"library"},"to":{"zone":"hand"}},
        {"kind":"zone_move","owner_seat":"p1","card":null,"from":{"zone":"library"},"to":{"zone":"hand"}},
        {"kind":"card_revealed","owner_seat":"p1","zone":"hand","card":{"object_id":null,"card_name":"Squadron Hawk","owner_seat":"p1"}},
        {"kind":"card_revealed","owner_seat":"p1","zone":"hand","card":{"object_id":null,"card_name":"Squadron Hawk","owner_seat":"p1"}}
    "#;
    let r1 = choose_json(1, (25, 5, 25), "", "", "", h1);
    sess.observe(&r1);
    // Re-observing the same seat_step is a no-op (idempotent deduplication).
    sess.observe(&r1);
    assert_eq!(sess.belief.take_new_history_events(), 5);
    for seed in 1..=10u64 {
        let mut st = stage::stage_board(&sess, &r1, seed);
        let hc = count_cards(&zone_cards(&mut st, zone::hand(1)));
        assert!(hc.get(&forest).copied().unwrap_or(0) >= 1);
        assert!(hc.get(&hawk).copied().unwrap_or(0) >= 2);
        assert_eq!(st.belief_stats.known_hand_cards, 3);
    }

    // Step 2: opponent plays Forest and casts one Hawk -> 1 Hawk remains known.
    let h2 = r#"
        {"kind":"zone_move","owner_seat":"p1","card":{"object_id":null,"card_name":"Snow-Covered Forest","owner_seat":"p1"},"from":{"zone":"hand"},"to":{"zone":"battlefield"}},
        {"kind":"zone_move","owner_seat":"p1","card":{"object_id":null,"card_name":"Squadron Hawk","owner_seat":"p1"},"from":{"zone":"hand"},"to":{"zone":"stack"}}
    "#;
    let r2 = choose_json(2, (24, 3, 25), "", "", "", h2);
    sess.observe(&r2);
    let mut st2 = stage::stage_board(&sess, &r2, 77);
    assert_eq!(st2.belief_stats.known_hand_cards, 1);
    let hc2 = count_cards(&zone_cards(&mut st2, zone::hand(1)));
    assert!(hc2.get(&hawk).copied().unwrap_or(0) >= 1);

    // Step 3: opponent tucks 1 unidentified card from hand -> library (Brainstorm/mulligan).
    // Spec 6.7 drops 1 copy per distinct known name -> Hawk is no longer pinned.
    let h3 = r#"{"kind":"zone_move","owner_seat":"p1","card":null,"from":{"zone":"hand"},"to":{"zone":"library","position_from_top":0}}"#;
    let r3 = choose_json(3, (24, 2, 26), "", "", "", h3);
    sess.observe(&r3);
    let st3 = stage::stage_board(&sess, &r3, 77);
    assert_eq!(st3.belief_stats.known_hand_cards, 0);
}

#[test]
fn public_history_looked_at_draw_rearrange_and_shuffle() {
    let deck = r#"{"name":"Bolt","count":4},{"name":"Mountain","count":20},{"name":"Goblin","count":6}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp, false);
    let cat = custom_cat();
    let mut sess = cat.build_session(&gs, 0);
    let bolt = sess.name_to_card["Bolt"];
    let mtn = sess.name_to_card["Mountain"];

    // Look at opponent's top 2: [0] = Bolt, [1] = Mountain.
    let h1 = r#"{"kind":"looked_at","owner_seat":"p1","cards":[{"card":{"object_id":null,"card_name":"Bolt","owner_seat":"p1"},"position_from_top":0},{"card":{"object_id":null,"card_name":"Mountain","owner_seat":"p1"},"position_from_top":1}]}"#;
    let r1 = choose_json(1, (25, 4, 26), "", "", "", h1);
    sess.observe(&r1);
    let mut st1 = stage::stage_board(&sess, &r1, 9);
    let l1 = zone_cards(&mut st1, zone::library(1));
    assert_eq!((l1[0], l1[1]), (bolt, mtn));

    // Opponent draws -> Bolt becomes tracked in hand, Mountain shifts to top of library.
    let h2 = r#"{"kind":"draw","seat":"p1","card":null}"#;
    let r2 = choose_json(2, (25, 5, 25), "", "", "", h2);
    sess.observe(&r2);
    let mut st2 = stage::stage_board(&sess, &r2, 9);
    assert!(zone_cards(&mut st2, zone::hand(1)).contains(&bolt));
    assert_eq!(zone_cards(&mut st2, zone::library(1))[0], mtn);
    assert_eq!(st2.belief_stats.known_hand_cards, 1);

    // Opponent scries 1 to bottom -> single known top card (Mountain) moves to bottom.
    let h3 = r#"{"kind":"library_rearranged","owner_seat":"p1","top_count":0,"bottom_count":1}"#;
    let r3 = choose_json(3, (25, 5, 25), "", "", "", h3);
    sess.observe(&r3);
    let mut st3 = stage::stage_board(&sess, &r3, 9);
    let l3 = zone_cards(&mut st3, zone::library(1));
    assert_eq!(*l3.last().unwrap(), mtn);
    assert_eq!(st3.belief_stats.known_bottom_cards, 1);

    // Opponent shuffles -> library knowledge cleared, Bolt still tracked in hand.
    let h4 = r#"{"kind":"library_shuffled","owner_seat":"p1"}"#;
    let r4 = choose_json(4, (25, 5, 25), "", "", "", h4);
    sess.observe(&r4);
    let mut st4 = stage::stage_board(&sess, &r4, 9);
    assert_eq!(st4.belief_stats.known_top_cards, 0);
    assert_eq!(st4.belief_stats.known_bottom_cards, 0);
    assert_eq!(st4.belief_stats.known_hand_cards, 1);
    assert!(zone_cards(&mut st4, zone::hand(1)).contains(&bolt));
}

#[test]
fn no_double_counting_and_token_copy_exclusion() {
    let deck = r#"{"name":"Chain Lightning","count":1},{"name":"Goblin","count":1},{"name":"Mountain","count":18}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp, true);
    let cat = custom_cat();
    let mut sess = cat.build_session(&gs, 0);
    let cl = sess.name_to_card["Chain Lightning"];
    let gob = sess.name_to_card["Goblin"];

    // A Goblin TOKEN on battlefield + a COPY of Chain Lightning on stack must NOT subtract real copies.
    // Meanwhile both `obs.known` and `public_history` report Chain Lightning in opp's hand.
    let p1_bf = r#"{"object_id":"t1","card_name":"Goblin","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","token":true,"characteristics":{"types":["creature"],"power":1,"toughness":1},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    let stack = r#"{"object_id":"st1","card_name":"Chain Lightning","owner_seat":"p1","controller_seat":"p1","stack_kind":"spell","copy":true,"characteristics":{"mana_value":1}}"#;
    let known = r#"{"owner_seat":"p1","zone":"hand","card_name":"Chain Lightning","object_id":null,"position_from_top":null,"position_from_bottom":null,"how":"revealed"}"#;
    let hist = r#"{"kind":"card_revealed","owner_seat":"p1","zone":"hand","card":{"object_id":null,"card_name":"Chain Lightning","owner_seat":"p1"}}"#;
    let req = choose_json(1, (20, 4, 16), p1_bf, stack, known, hist);
    sess.observe(&req);
    let mut st = stage::stage_board(&sess, &req, 123);
    let mut all_hidden = zone_cards(&mut st, zone::hand(1));
    all_hidden.extend(zone_cards(&mut st, zone::library(1)));
    let cnt = count_cards(&all_hidden);
    // Exact 1 Chain Lightning (in hand, not double-counted) and 1 real Goblin (token didn't subtract it).
    assert_eq!(cnt[&cl], 1);
    assert_eq!(cnt[&gob], 1);
    assert_eq!(st.belief_stats.known_hand_cards, 1);
}

#[test]
fn hidden_opponent_decklist_catalog_posterior_and_empirical_fallback() {
    let catalog_json = br#"{
        "catalog": [
            {"catalog_id": "Elves", "decklist": [{"name": "Snow-Covered Forest", "count": 12}, {"name": "Elvish Mystic", "count": 4}, {"name": "Quirion Ranger", "count": 4}]},
            {"catalog_id": "Burn",  "decklist": [{"name": "Mountain", "count": 12}, {"name": "Voldaren Epicure", "count": 4}, {"name": "Guttersnipe", "count": 4}]},
            {"catalog_id": "Rally", "decklist": [{"name": "Mountain", "count": 10}, {"name": "Voldaren Epicure", "count": 4}, {"name": "Great Furnace", "count": 6}]}
        ]
    }"#;
    let decks: Vec<Deck> = parse_deck_catalog_json(catalog_json).unwrap();
    assert_eq!(decks.len(), 3);

    let own = r#"{"name":"Island","count":20}"#;
    let gs = gs_json(own, "null", true);
    let cat = custom_cat();

    // Part A1: observing Snow-Covered Forest + Elvish Mystic collapses posterior 100% to Elves.
    let cfg = ShadowConfig {
        deck_catalog: decks,
        ..ShadowConfig::default()
    };
    let mut sess = cat.build_session_with_config(&gs, &cfg);
    let bf_elves = r#"
        {"object_id":"e1","card_name":"Snow-Covered Forest","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["land"]},"permanent":{"tapped":false}},
        {"object_id":"e2","card_name":"Elvish Mystic","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["creature"],"power":1,"toughness":1},"permanent":{"tapped":false}}
    "#;
    let req_e = choose_json(1, (20, 5, 13), bf_elves, "", "", "");
    sess.observe(&req_e);
    let mut st_e = stage::stage_board(&sess, &req_e, 55);
    assert!(st_e.belief_stats.deck_inferred);
    let opp_all: Vec<u16> = zone_cards(&mut st_e, zone::hand(1))
        .into_iter()
        .chain(zone_cards(&mut st_e, zone::library(1)))
        .collect();
    assert!(!opp_all.contains(&sess.unknown_card));
    let ranger = sess.name_to_card["Quirion Ranger"];
    let gutter = sess.name_to_card["Guttersnipe"];
    assert!(opp_all.contains(&ranger));
    assert!(!opp_all.contains(&gutter));

    // Part A2: observing Mountain + Voldaren Epicure samples BOTH Burn and Rally across seeds, never Elves.
    let mut sess2 = cat.build_session_with_config(&gs, &cfg);
    let bf_red = r#"
        {"object_id":"r1","card_name":"Mountain","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["land"]},"permanent":{"tapped":false}},
        {"object_id":"r2","card_name":"Voldaren Epicure","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["creature"],"power":1,"toughness":1},"permanent":{"tapped":false}}
    "#;
    let req_r = choose_json(1, (20, 5, 13), bf_red, "", "", "");
    sess2.observe(&req_r);
    let (mut saw_burn, mut saw_rally, mut saw_elves) = (false, false, false);
    let furnace = sess2.name_to_card["Great Furnace"];
    let gutter2 = sess2.name_to_card["Guttersnipe"];
    let ranger2 = sess2.name_to_card["Quirion Ranger"];
    for seed in 1..=60u64 {
        let mut st = stage::stage_board(&sess2, &req_r, seed);
        let cards = zone_cards(&mut st, zone::library(1));
        saw_burn |= cards.contains(&gutter2);
        saw_rally |= cards.contains(&furnace);
        saw_elves |= cards.contains(&ranger2);
    }
    assert!(saw_burn && saw_rally && !saw_elves);

    // Part B: empty deck_catalog falls back to empirical observed opponent cards instead of all unknown stubs.
    let cfg_emp = ShadowConfig::default();
    let gs_emp = gs_json(
        r#"{"name":"Forest","count":10},{"name":"Bear","count":10}"#,
        "null",
        true,
    );
    let mut sess_emp = cat.build_session_with_config(&gs_emp, &cfg_emp);
    let bf_emp = r#"
        {"object_id":"o1","card_name":"Forest","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["land"]},"permanent":{"tapped":false}},
        {"object_id":"o2","card_name":"Bear","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["creature"],"power":2,"toughness":2},"permanent":{"tapped":false}}
    "#;
    let req_emp = choose_json(1, (20, 4, 14), bf_emp, "", "", "");
    sess_emp.observe(&req_emp);
    let mut st_emp = stage::stage_board(&sess_emp, &req_emp, 11);
    assert!(st_emp.belief_stats.deck_inferred);
    let hand_emp = zone_cards(&mut st_emp, zone::hand(1));
    assert!(hand_emp.iter().all(|&c| c != sess_emp.unknown_card));

    // ShadowPolicy stats_json reports `belief_deck_inferred`.
    let mut pol = ShadowPolicy::new_hbot(cfg, cat);
    pol.game_start(&gs);
    let _ = pol.choose(&req_e);
    let js = pol.stats_json().expect("stats json");
    let v = parse(js.as_bytes()).expect("valid json");
    assert_eq!(v.get("belief_deck_inferred").and_then(|x| x.uint()), Some(1));
}

#[test]
fn determinism_and_policy_stats_json() {
    let deck = r#"{"name":"Forest","count":10},{"name":"Sprite","count":10}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp, true);
    let cat = custom_cat();
    let cfg = ShadowConfig {
        seed: 99,
        ..ShadowConfig::default()
    };

    let known = r#"
        {"owner_seat":"p0","zone":"library","card_name":"Forest","object_id":null,"position_from_top":0,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Sprite","object_id":null,"position_from_top":19,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p1","zone":"hand","card_name":"Sprite","object_id":null,"position_from_top":null,"position_from_bottom":null,"how":"from_public_zone"}
    "#;
    let hist = r#"{"kind":"turn_began","turn":2,"active_seat":"p0"}"#;
    let req = choose_json(1, (20, 4, 16), "", "", known, hist);

    let mut s1 = cat.build_session_with_config(&gs, &cfg);
    let mut s2 = cat.build_session_with_config(&gs, &cfg);
    s1.observe(&req);
    s2.observe(&req);
    let mut a = stage::stage_board(&s1, &req, 777);
    let mut b = stage::stage_board(&s2, &req, 777);
    assert_eq!(
        zone_cards(&mut a, zone::hand(1)),
        zone_cards(&mut b, zone::hand(1))
    );
    assert_eq!(
        zone_cards(&mut a, zone::library(0)),
        zone_cards(&mut b, zone::library(0))
    );
    assert_eq!(
        zone_cards(&mut a, zone::library(1)),
        zone_cards(&mut b, zone::library(1))
    );

    let mut pol = ShadowPolicy::new_hbot(cfg, cat);
    pol.game_start(&gs);
    let _ = pol.choose(&req);
    let js = pol.stats_json().expect("stats json");
    let v = parse(js.as_bytes()).expect("valid json");
    assert_eq!(v.get("belief_decisions").and_then(|x| x.uint()), Some(1));
    assert_eq!(
        v.get("belief_history_events").and_then(|x| x.uint()),
        Some(1)
    );
    assert_eq!(
        v.get("belief_known_hand_cards").and_then(|x| x.uint()),
        Some(1)
    );
    assert_eq!(
        v.get("belief_known_top_cards").and_then(|x| x.uint()),
        Some(1)
    );
    assert_eq!(
        v.get("belief_known_bottom_cards").and_then(|x| x.uint()),
        Some(1)
    );
}
