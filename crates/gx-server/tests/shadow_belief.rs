//! Integration tests for `gx-server::shadow::redeal`: exact positional library
//! placement, unpinned searching scatter, token/spell-copy exclusion,
//! determinism and stats accounting.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gx_front::json::parse;
use gx_server::sbagent::msg::{Choose, GameStart, parse_choose, parse_game_start};
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{ShadowCatalog, ShadowConfig, ShadowPolicy, stage};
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

fn gs_json(own_list: &str, opp_deck: &str) -> GameStart {
    let raw = format!(
        r#"{{"game_id":"b1","seat":"p0","agent_seed":19,"own_deck":{{"deck_id":"d0","name":"Own","decklist":[{own_list}]}},"opponent_deck":{opp_deck},"rules":{{"opponent_decklist":"visible"}}}}"#
    );
    parse_game_start(&parse(raw.as_bytes()).unwrap())
}

fn choose_json(
    p0_lib: u32,
    p1_hand: u32,
    p1_lib: u32,
    p1_bf: &str,
    stack: &str,
    known: &str,
) -> Choose {
    let raw = format!(
        r#"{{"game_id":"b1","decision":{{"acting_seat":"p0","seat_step":1,"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":2,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played_this_turn":0,"hand_count":0,"library_count":{p0_lib},"hand":[],"battlefield":[],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"lands_played_this_turn":0,"hand_count":{p1_hand},"library_count":{p1_lib},"hand":[],"battlefield":[{p1_bf}],"graveyard":[],"exile":[]}}],"stack":[{stack}],"known":[{known}]}},"candidates":[{{"candidate_id":0,"semantic":{{"kind":"pass"}}}},{{"candidate_id":1,"semantic":{{"kind":"pass"}}}}]}}}}"#
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

#[test]
fn exact_library_positions_top_and_bottom() {
    let deck = r#"{"name":"Drossforge Bridge","count":5},{"name":"Forest","count":5},{"name":"Swamp","count":5},{"name":"Writhing Chrysalis","count":5}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp);
    let cat = custom_cat();

    // Alphabetical `known` order places bottomed Bridge first and top Chrysalis last.
    let known = r#"
        {"owner_seat":"p0","zone":"library","card_name":"Drossforge Bridge","object_id":null,"position_from_top":19,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Forest","object_id":null,"position_from_top":null,"position_from_bottom":1,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Swamp","object_id":null,"position_from_top":1,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Writhing Chrysalis","object_id":null,"position_from_top":0,"position_from_bottom":null,"how":"looked_at"}
    "#;
    let req = choose_json(20, 4, 16, "", "", known);

    // Default `ShadowConfig` enables belief redeal out of the box.
    let sess = cat.build_session(&gs, 7);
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
    let gs = gs_json(deck, &opp);
    let cat = custom_cat();
    let sess = cat.build_session(&gs, 0);
    let known = r#"
        {"owner_seat":"p0","zone":"library","card_name":"Forest","object_id":"s1","position_from_top":null,"position_from_bottom":null,"how":"searching"},
        {"owner_seat":"p0","zone":"library","card_name":"Mountain","object_id":"s2","position_from_top":null,"position_from_bottom":null,"how":"searching"},
        {"owner_seat":"p0","zone":"library","card_name":"Swamp","object_id":null,"position_from_top":0,"position_from_bottom":null,"how":"looked_at"}
    "#;
    let req = choose_json(30, 5, 25, "", "", known);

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
fn token_and_spell_copy_excluded_from_deck_subtraction() {
    let deck = r#"{"name":"Chain Lightning","count":1},{"name":"Goblin","count":1},{"name":"Mountain","count":18}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp);
    let cat = custom_cat();
    let sess = cat.build_session(&gs, 0);
    let cl = sess.name_to_card["Chain Lightning"];
    let gob = sess.name_to_card["Goblin"];

    // A Goblin TOKEN on battlefield + a COPY of Chain Lightning on stack must NOT subtract real copies.
    let p1_bf = r#"{"object_id":"t1","card_name":"Goblin","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","token":true,"characteristics":{"types":["creature"],"power":1,"toughness":1},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    let stack = r#"{"object_id":"st1","card_name":"Chain Lightning","owner_seat":"p1","controller_seat":"p1","stack_kind":"spell","copy":true,"characteristics":{"mana_value":1}}"#;
    let known = r#"{"owner_seat":"p1","zone":"hand","card_name":"Chain Lightning","object_id":null,"position_from_top":null,"position_from_bottom":null,"how":"revealed"}"#;
    let req = choose_json(20, 4, 16, p1_bf, stack, known);
    let mut st = stage::stage_board(&sess, &req, 123);
    let mut all_hidden = zone_cards(&mut st, zone::hand(1));
    all_hidden.extend(zone_cards(&mut st, zone::library(1)));
    let cnt = count_cards(&all_hidden);
    assert_eq!(cnt[&cl], 1);
    assert_eq!(cnt[&gob], 1);
    assert_eq!(st.belief_stats.known_hand_cards, 1);
}

#[test]
fn determinism_and_policy_stats_json() {
    let deck = r#"{"name":"Forest","count":10},{"name":"Sprite","count":10}"#;
    let opp = format!(r#"{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}}"#);
    let gs = gs_json(deck, &opp);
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
    let req = choose_json(20, 4, 16, "", "", known);

    let s1 = cat.build_session_with_config(&gs, &cfg);
    let s2 = cat.build_session_with_config(&gs, &cfg);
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
