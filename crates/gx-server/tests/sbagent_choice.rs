//! Non-priority choice heuristic tests for `gx-server::sbagent::choice`.

gx_alloc::install!();

use gx_front::json::parse;
use gx_server::sbagent::{msg::parse_choose, policy::*};

fn pick(text: &str, life: i32, hand: &str, bf0: &str, bf1: &str, stk: &str, cs: &str) -> u64 {
    let json = format!(
        r#"{{"protocol":"spellbench/v2","request_id":"r-1","request_type":"choose","game_id":"g-1","clock":{{"remaining_ms":60000,"max_decision_ms":2000}},"decision":{{"acting_seat":"p0","seat_step":1,"context":{{"kind":"choose","purpose":null,"text":"{text}"}},"observation":{{"viewer":"p0","turn":4,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"poison":0,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":45,"hand":[{hand}],"battlefield":[{bf0}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":{life},"poison":0,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":4,"library_count":45,"hand":[],"battlefield":[{bf1}],"graveyard":[],"exile":[]}}],"stack":[{stk}],"known":[]}},"candidates":[{cs}]}}}}"#
    );
    Heuristic::default().choose(&parse_choose(&parse(json.as_bytes()).unwrap()))
}
fn cr(id: &str, name: &str, seat: &str, pt: (i32, i32), mv: u32, tok: bool) -> String {
    format!(
        r#"{{"object_id":"{id}","card_name":"{name}","owner_seat":"{seat}","controller_seat":"{seat}","zone":"battlefield","characteristics":{{"types":["creature"],"mana_value":{mv},"power":{},"toughness":{}}},"permanent":{{"tapped":false,"summoning_sick":false,"is_token":{tok}}}}}"#,
        pt.0, pt.1
    )
}
fn grove(id: &str) -> String {
    format!(
        r#"{{"object_id":"{id}","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["land"],"supertypes":["basic"],"mana_value":0}},"permanent":{{"tapped":false}}}}"#
    )
}

#[test]
fn hostile_burn_targets_opp_not_self() {
    let own = cr("o0", "Goblin", "p0", (2, 2), 2, false);
    let opp = cr("o1", "Goblin", "p1", (2, 2), 2, false);
    let cs = r#"{"candidate_id":0,"display_text":"p0","semantic":{"kind":"choose_target","target":{"player":"p0"}}},{"candidate_id":1,"display_text":"o0","semantic":{"kind":"choose_target","target":{"object":{"object_id":"o0"}}}},{"candidate_id":2,"display_text":"o1","semantic":{"kind":"choose_target","target":{"object":{"object_id":"o1"}}}},{"candidate_id":3,"display_text":"p1","semantic":{"kind":"choose_target","target":{"player":"p1"}}}"#;
    let t = "Deal 3 damage to any target.";
    assert_eq!(pick(t, 3, "", &own, &opp, "", cs), 3);
    assert_eq!(pick(t, 15, "", &own, &opp, "", cs), 2);
}

#[test]
fn friendly_pump_targets_own_creature() {
    let own = cr("o0", "Goblin", "p0", (2, 2), 2, false);
    let opp = cr("o1", "Giant", "p1", (4, 4), 4, false);
    let cs = r#"{"candidate_id":0,"display_text":"o1","semantic":{"kind":"choose_target","target":{"object":{"object_id":"o1"}}}},{"candidate_id":1,"display_text":"o0","semantic":{"kind":"choose_target","target":{"object":{"object_id":"o0"}}}}"#;
    let t = "Target creature gets +3/+3.";
    assert_eq!(pick(t, 20, "", &own, &opp, "", cs), 1);
}

#[test]
fn hostile_counter_targets_opp_stack_or_finishes() {
    let stk = r#"{"object_id":"s0","card_name":"Bolt","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell","characteristics":{"mana_value":1}},{"object_id":"s1","card_name":"Flame","owner_seat":"p1","controller_seat":"p1","stack_kind":"spell","characteristics":{"mana_value":3}}"#;
    let both = r#"{"candidate_id":0,"display_text":"s0","semantic":{"kind":"choose_target","target":{"object":{"object_id":"s0"}}}},{"candidate_id":1,"display_text":"s1","semantic":{"kind":"choose_target","target":{"object":{"object_id":"s1"}}}}"#;
    let own = r#"{"candidate_id":0,"display_text":"s0","semantic":{"kind":"choose_target","target":{"object":{"object_id":"s0"}}}},{"candidate_id":1,"display_text":"done","semantic":{"kind":"finish_target_selection"}}"#;
    assert_eq!(pick("Counter target spell.", 20, "", "", "", stk, both), 1);
    assert_eq!(pick("Counter target spell.", 20, "", "", "", stk, own), 1);
}

#[test]
fn sacrifice_picks_token_or_cheap_relic_over_giant() {
    let big = cr("o0", "Giant", "p0", (5, 5), 5, false);
    let tok = cr("o2", "Goblin", "p0", (1, 1), 0, true);
    let rel = r#"{"object_id":"o1","card_name":"Relic","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["artifact"],"mana_value":1},"permanent":{"tapped":false,"is_token":false}}"#;
    let bf = format!("{big},{rel},{tok}");
    let all = r#"{"candidate_id":0,"display_text":"Giant","semantic":{"kind":"choose_cost_target","cost_kind":"sacrifice","target":{"object":{"object_id":"o0"}}}},{"candidate_id":1,"display_text":"Relic","semantic":{"kind":"choose_cost_target","cost_kind":"sacrifice","target":{"object":{"object_id":"o1"}}}},{"candidate_id":2,"display_text":"Goblin","semantic":{"kind":"choose_cost_target","cost_kind":"sacrifice","target":{"object":{"object_id":"o2"}}}}"#;
    let two = r#"{"candidate_id":0,"display_text":"Giant","semantic":{"kind":"choose_cost_target","cost_kind":"sacrifice","target":{"object":{"object_id":"o0"}}}},{"candidate_id":1,"display_text":"Relic","semantic":{"kind":"choose_cost_target","cost_kind":"sacrifice","target":{"object":{"object_id":"o1"}}}}"#;
    assert_eq!(pick("Sacrifice a permanent.", 20, "", &bf, "", "", all), 2);
    assert_eq!(pick("Sacrifice a permanent.", 20, "", &bf, "", "", two), 1);
}

#[test]
fn choose_color_matches_hand_mana_demand() {
    let h = r#"{"object_id":"h1","card_name":"Flame","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["instant"],"mana_cost":"{R}{R}","mana_value":2}}"#;
    let cs = r#"{"candidate_id":0,"display_text":"W","semantic":{"kind":"choose_color","color":"W"}},{"candidate_id":1,"display_text":"U","semantic":{"kind":"choose_color","color":"U"}},{"candidate_id":2,"display_text":"B","semantic":{"kind":"choose_color","color":"B"}},{"candidate_id":3,"display_text":"R","semantic":{"kind":"choose_color","color":"R"}},{"candidate_id":4,"display_text":"G","semantic":{"kind":"choose_color","color":"G"}}"#;
    assert_eq!(pick("Choose a color.", 20, h, "", "", "", cs), 3);
}

#[test]
fn arrange_card_bottoms_excess_land_and_tops_needed_land() {
    let cs = r#"{"candidate_id":0,"display_text":"top Grove","semantic":{"kind":"arrange_card","destination":"top","card":{"object_id":"lt","characteristics":{"types":["land"],"mana_value":0}}}},{"candidate_id":1,"display_text":"bottom Grove","semantic":{"kind":"arrange_card","destination":"bottom","card":{"object_id":"lt","characteristics":{"types":["land"],"mana_value":0}}}}"#;
    let four = [grove("l1"), grove("l2"), grove("l3"), grove("l4")].join(",");
    assert_eq!(pick("Scry 1.", 20, "", &four, "", "", cs), 1);
    assert_eq!(pick("Scry 1.", 20, "", &grove("l1"), "", "", cs), 0);
}

#[test]
fn optional_cast_prefers_true() {
    let cs = r#"{"candidate_id":0,"display_text":"no","semantic":{"kind":"optional_cast","cast_it":false}},{"candidate_id":1,"display_text":"yes","semantic":{"kind":"optional_cast","cast_it":true}}"#;
    assert_eq!(pick("You may cast Bolt.", 20, "", "", "", "", cs), 1);
}
