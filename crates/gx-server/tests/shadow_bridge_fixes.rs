//! Integration tests for SpellBench v2 shadow-bridge ability ordinal mapping,
//! predefined token resolution, and diacritic/DFC card name normalization.

gx_alloc::install!();

use std::collections::BTreeSet;
use std::sync::Arc;

use gx_core::legal::operand::{Action, decode};
use gx_front::json::parse;
use gx_server::sbagent::msg::{parse_choose, parse_game_start};
use gx_server::shadow::{ShadowCatalog, map::CandidateMap, stage};
use gx_view::ce::part::NoProgram;

fn load_real_or_skip() -> Option<ShadowCatalog> {
    match ShadowCatalog::load_real() {
        Ok(cat) => Some(cat),
        Err(e) if std::env::var_os("GX_ORACLE_REQUIRE").is_none() => {
            println!("shadow_bridge_fixes: SKIP: {e}");
            None
        }
        Err(e) => panic!("GX_ORACLE_REQUIRE set but load_real failed: {e}"),
    }
}

fn game_start_with(own: &[&str], opp: &[&str]) -> gx_server::sbagent::msg::GameStart {
    let fmt_list = |cards: &[&str]| {
        cards
            .iter()
            .map(|c| format!(r#"{{"name":"{c}","count":4}}"#))
            .collect::<Vec<_>>()
            .join(",")
    };
    let raw = format!(
        r#"{{"game_id":"sb-fix","seat":"p0","agent_seed":19,"own_deck":{{"deck_id":"d0","name":"Own","decklist":[{}]}},"opponent_deck":{{"deck_id":"d1","name":"Opp","decklist":[{}]}}}}"#,
        fmt_list(own),
        fmt_list(opp),
    );
    parse_game_start(&parse(raw.as_bytes()).unwrap())
}

fn priority_choose(
    mana_pool: &str,
    hand: &str,
    battlefield: &str,
    candidates: &str,
) -> gx_server::sbagent::msg::Choose {
    let raw = format!(
        r#"{{"game_id":"sb-fix","decision":{{"acting_seat":"p0","seat_step":1,"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":4,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played":0,"mana_pool":{mana_pool},"hand_count":2,"library_count":20,"hand":[{hand}],"battlefield":[{battlefield}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"lands_played":0,"mana_pool":{{}},"hand_count":4,"library_count":20,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{candidates}]}}}}"#,
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

fn perm_json(id: &str, name: &str, types: &str, is_token: bool) -> String {
    format!(
        r#"{{"object_id":"{id}","card_name":"{name}","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":[{types}],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0,"is_token":{is_token}}}}}"#,
    )
}

fn hand_json(id: &str, name: &str, types: &str) -> String {
    format!(
        r#"{{"object_id":"{id}","card_name":"{name}","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{{"types":[{types}],"mana_value":0}}}}"#,
    )
}

#[test]
fn bug_a_ability_ordinals_and_mana_choice() {
    let Some(cat) = load_real_or_skip() else {
        return;
    };
    let gs = game_start_with(
        &[
            "Basilisk Gate",
            "Twisted Landscape",
            "Heap Gate",
            "Sea Gate",
            "Masked Meower",
            "Mountain",
            "Island",
        ],
        &["Mountain"],
    );
    let sess = cat.build_session(&gs, 7);
    assert_eq!(sess.stubbed_cards, 0);

    // 1. Basilisk Gate (ab0=mana C, ab1=pump), Heap Gate (ab0=mana C, ab1..=5=any color,
    //    ab6=Treasure), Twisted Landscape on battlefield (ab0=mana C, ab1=fetch) and in hand
    //    (ab2=cycling), plus Masked Meower (ab0=discard+sac draw).
    let bf = [
        perm_json("bg", "Basilisk Gate", r#""land""#, false),
        perm_json("hg", "Heap Gate", r#""land""#, false),
        perm_json("sg", "Sea Gate", r#""land""#, false),
        perm_json("tl_bf", "Twisted Landscape", r#""land""#, false),
        perm_json("mm", "Masked Meower", r#""creature""#, false),
    ]
    .join(",");
    let hand = [
        hand_json("tl_h", "Twisted Landscape", r#""land""#),
        hand_json("m_h", "Mountain", r#""land""#),
    ]
    .join(",");
    let cands = [
        r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#,
        r#"{"candidate_id":1,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"C","source":{"object_id":"bg"}}}"#,
        r#"{"candidate_id":2,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"bg"}}}"#,
        r#"{"candidate_id":3,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"C","source":{"object_id":"tl_bf"}}}"#,
        r#"{"candidate_id":4,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"tl_bf"}}}"#,
        r#"{"candidate_id":5,"semantic":{"kind":"activate_ability","ability_index":1,"source":{"object_id":"tl_h"}}}"#,
        r#"{"candidate_id":6,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"C","source":{"object_id":"hg"}}}"#,
        r#"{"candidate_id":7,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"W","source":{"object_id":"hg"}}}"#,
        r#"{"candidate_id":8,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"U","source":{"object_id":"hg"}}}"#,
        r#"{"candidate_id":9,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"B","source":{"object_id":"hg"}}}"#,
        r#"{"candidate_id":10,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"R","source":{"object_id":"hg"}}}"#,
        r#"{"candidate_id":11,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"G","source":{"object_id":"hg"}}}"#,
        r#"{"candidate_id":12,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"hg"}}}"#,
        r#"{"candidate_id":13,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"mm"}}}"#,
    ]
    .join(",");

    let req = priority_choose(r#"{"B":1,"R":1,"G":1}"#, &hand, &bf, &cands);
    let staged = stage::stage_observation(&sess, &req, 42).unwrap();
    let cmap = CandidateMap::build(&staged, &req);
    assert!(
        cmap.unmapped_kinds.is_empty(),
        "expected 0 unmapped candidates, got {:?}",
        cmap.unmapped_kinds
    );

    let act = |cid: u64| decode(staged.codes[cmap.to_code(cid).expect("mapped")]);
    assert!(matches!(act(1), Action::Mana { ability: 0, .. }));
    assert!(matches!(act(2), Action::Activate { ability: 1, .. }));
    assert!(matches!(act(3), Action::Mana { ability: 0, .. }));
    assert!(matches!(act(4), Action::Activate { ability: 1, .. }));
    assert!(matches!(act(5), Action::Activate { ability: 2, .. }));
    assert!(matches!(act(6), Action::Mana { ability: 0, .. }));
    assert!(matches!(act(12), Action::Activate { ability: 6, .. }));
    assert!(matches!(act(13), Action::Activate { ability: 0, .. }));

    // Heap Gate's 5 any-color mana_choice candidates must map to 5 distinct mana abilities.
    let hg_colors: BTreeSet<u8> = (7..=11)
        .map(|cid| match act(cid) {
            Action::Mana { ability, .. } => ability,
            other => panic!("expected Action::Mana for cid {cid}, got {other:?}"),
        })
        .collect();
    assert_eq!(hg_colors, BTreeSet::from([1, 2, 3, 4, 5]));
}

#[test]
fn bug_b_predefined_tokens_stage_with_real_abilities() {
    let Some(cat) = load_real_or_skip() else {
        return;
    };
    // Neither deck contains any token-making card: predefined tokens must still resolve.
    let gs = game_start_with(&["Mountain", "Island"], &["Mountain"]);
    let sess = cat.build_session(&gs, 11);
    assert_eq!(sess.stubbed_cards, 0);

    let bf = [
        perm_json("clue", "Clue Token", r#""artifact""#, true),
        perm_json("blood", "Blood Token", r#""artifact""#, true),
        perm_json("map", "Map Token", r#""artifact""#, true),
        perm_json("spawn", "Eldrazi Spawn Token", r#""creature""#, true),
        perm_json("treas", "Treasure Token", r#""artifact""#, true),
        perm_json("food", "Food Token", r#""artifact""#, true),
    ]
    .join(",");
    let hand = hand_json("h1", "Mountain", r#""land""#);
    let cands = [
        r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#,
        r#"{"candidate_id":1,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"clue"}}}"#,
        r#"{"candidate_id":2,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"blood"}}}"#,
        r#"{"candidate_id":3,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"map"}}}"#,
        r#"{"candidate_id":4,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"C","source":{"object_id":"spawn"}}}"#,
        r#"{"candidate_id":5,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"W","source":{"object_id":"treas"}}}"#,
        r#"{"candidate_id":6,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"U","source":{"object_id":"treas"}}}"#,
        r#"{"candidate_id":7,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"B","source":{"object_id":"treas"}}}"#,
        r#"{"candidate_id":8,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"R","source":{"object_id":"treas"}}}"#,
        r#"{"candidate_id":9,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"G","source":{"object_id":"treas"}}}"#,
        r#"{"candidate_id":10,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"food"}}}"#,
    ]
    .join(",");

    let req = priority_choose(r#"{"C":3}"#, &hand, &bf, &cands);
    let staged = stage::stage_observation(&sess, &req, 99).unwrap();
    for id in ["clue", "blood", "map", "spawn", "treas", "food"] {
        let slot = usize::from(staged.v2_to_obj[id].slot);
        let card = staged.buf.0.slots[slot].card;
        assert!(
            card < staged.prog.stub_base(),
            "token {id} should resolve to compiled card (< {}), got {card}",
            staged.prog.stub_base()
        );
    }
    let cmap = CandidateMap::build(&staged, &req);
    assert!(
        cmap.unmapped_kinds.is_empty(),
        "expected all predefined token actions to map, unmapped={:?}",
        cmap.unmapped_kinds
    );

    let act = |cid: u64| decode(staged.codes[cmap.to_code(cid).expect("mapped")]);
    assert!(matches!(act(1), Action::Activate { ability: 0, .. }));
    assert!(matches!(act(2), Action::Activate { ability: 0, .. }));
    assert!(matches!(act(3), Action::Activate { ability: 0, .. }));
    assert!(matches!(act(4), Action::Mana { ability: 0, .. }));
    assert!(matches!(act(10), Action::Activate { ability: 0, .. }));
    let treas_colors: BTreeSet<u8> = (5..=9)
        .map(|cid| match act(cid) {
            Action::Mana { ability, .. } => ability,
            other => panic!("expected Action::Mana for Treasure cid {cid}, got {other:?}"),
        })
        .collect();
    assert_eq!(treas_colors, BTreeSet::from([0, 1, 2, 3, 4]));
}

#[test]
fn bug_c_diacritic_and_dfc_name_resolution() {
    // Custom catalog alias check (runs even without card data).
    let custom = ShadowCatalog::custom(
        Arc::new(NoProgram),
        vec![
            "Lórien Revealed".to_owned(),
            "The Modern Age // Vector Glider".to_owned(),
        ],
    );
    let gs_c = game_start_with(
        &["Lorien Revealed", "The Modern Age // Vector Glider"],
        &["The Modern Age"],
    );
    let sess_c = custom.build_session(&gs_c, 3);
    assert_eq!(sess_c.stubbed_cards, 0);
    assert_eq!(
        sess_c.lookup_card("Lorien Revealed", false),
        sess_c.lookup_card("Lórien Revealed", false)
    );
    assert_eq!(
        sess_c.lookup_card("The Modern Age // Vector Glider", false),
        sess_c.lookup_card("The Modern Age", false)
    );

    let Some(cat) = load_real_or_skip() else {
        return;
    };
    let gs = game_start_with(
        &[
            "Lorien Revealed",
            "The Modern Age // Vector Glider",
            "Troll of Khazad-dum",
            "Island",
        ],
        &["Island"],
    );
    let sess = cat.build_session(&gs, 5);
    // Lorien Revealed and The Modern Age // Vector Glider compile cleanly;
    // only Troll of Khazad-dum (currently refused by oracle-grammar as shape:combat group) stubs.
    assert!(sess.stubbed_cards <= 1, "stubbed={}", sess.stubbed_cards);
    let lorien = sess.lookup_card("Lorien Revealed", false).unwrap();
    assert!(lorien < sess.prog.stub_base());
    assert_eq!(sess.lookup_card("Lórien Revealed", false), Some(lorien));
    let modern = sess
        .lookup_card("The Modern Age // Vector Glider", false)
        .unwrap();
    assert!(modern < sess.prog.stub_base());
    assert_eq!(sess.lookup_card("The Modern Age", false), Some(modern));

    // Verify Lorien Revealed (Islandcycling in hand) and The Modern Age (cast) map cleanly.
    let hand = [
        hand_json("lr", "Lorien Revealed", r#""sorcery""#),
        hand_json("ma", "The Modern Age", r#""enchantment""#),
    ]
    .join(",");
    let cands = [
        r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#,
        r#"{"candidate_id":1,"semantic":{"kind":"activate_ability","ability_index":0,"source":{"object_id":"lr"}}}"#,
        r#"{"candidate_id":2,"semantic":{"kind":"cast_spell","source":{"object_id":"ma"}}}"#,
    ]
    .join(",");
    let req = priority_choose(r#"{"U":2}"#, &hand, "", &cands);
    let staged = stage::stage_observation(&sess, &req, 17).unwrap();
    let cmap = CandidateMap::build(&staged, &req);
    assert!(
        cmap.unmapped_kinds.is_empty(),
        "unmapped={:?}",
        cmap.unmapped_kinds
    );
    assert!(matches!(
        decode(staged.codes[cmap.to_code(1).unwrap()]),
        Action::Activate { ability: 0, .. }
    ));
    assert!(matches!(
        decode(staged.codes[cmap.to_code(2).unwrap()]),
        Action::Cast { .. }
    ));
}
