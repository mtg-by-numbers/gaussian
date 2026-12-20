//! Regression tests for `gx-server::shadow::stage` slot `known` bitmasks:
//! publicly known opponent hand cards (`p.hand`, `obs.known`, `x_public_history_v1`)
//! and pinned top/bottom library cards (own and opponent) must set `1 << viewer`
//! so `gx_view::seat_view::hidden` returns `false` and `gx_search::determinise::Redeal`
//! preserves them across determinized worlds while shuffling genuinely unknown slots.

gx_alloc::install!();

use std::collections::BTreeSet;
use std::sync::Arc;

use gx_front::json::parse;
use gx_search::determinise::{Dv, Redeal, St, world_seed};
use gx_server::sbagent::msg::{Choose, GameStart, parse_choose, parse_game_start};
use gx_server::shadow::{ShadowCatalog, stage};
use gx_state::event::EmitStore;
use gx_state::zone;
use gx_view::ce::part::NoProgram;
use gx_view::seat_view;

fn custom_cat() -> ShadowCatalog {
    ShadowCatalog::custom(Arc::new(NoProgram), Vec::new())
}

fn zone_slots(g: &mut St, z: u8, viewer: u8) -> Vec<(u16, u8, bool)> {
    let r = g.regions();
    let n = r.n;
    zone::segment(r.order, r.zones, r.index, z)
        .iter()
        .map(|&si| {
            let sl = &r.slots[usize::from(si)];
            (sl.card, sl.known, seat_view::hidden(sl, viewer, n))
        })
        .collect()
}

fn gs_for(seat: &str, deck: &str, known_cards: bool) -> GameStart {
    let raw = format!(
        r#"{{"game_id":"sk1","seat":"{seat}","agent_seed":17,"own_deck":{{"deck_id":"d0","name":"Own","decklist":[{deck}]}},"opponent_deck":{{"deck_id":"d1","name":"Opp","decklist":[{deck}]}},"rules":{{"opponent_decklist":"visible"}},"engine_profile":{{"observation":{{"known_cards":{known_cards}}}}}}}"#
    );
    parse_game_start(&parse(raw.as_bytes()).unwrap())
}

fn choose_obs(
    viewer: &str,
    step: u64,
    (p0_hc, p0_lc, p0_hand): (u32, u32, &str),
    (p1_hc, p1_lc, p1_hand): (u32, u32, &str),
    (known, hist): (&str, &str),
) -> Choose {
    let ext = if hist.is_empty() {
        String::new()
    } else {
        format!(
            r#","extensions":{{"x_public_history_v1":{{"schema":"x_public_history_v1","events":[{hist}]}}}}"#
        )
    };
    let raw = format!(
        r#"{{"game_id":"sk1","decision":{{"acting_seat":"{viewer}","seat_step":{step},"context":{{"kind":"priority"}},"observation":{{"viewer":"{viewer}","turn":2,"phase_step":"precombat_main","active_seat":"{viewer}","priority_seat":"{viewer}","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played_this_turn":0,"hand_count":{p0_hc},"library_count":{p0_lc},"hand":[{p0_hand}],"battlefield":[],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"lands_played_this_turn":0,"hand_count":{p1_hc},"library_count":{p1_lc},"hand":[{p1_hand}],"battlefield":[],"graveyard":[],"exile":[]}}],"stack":[],"known":[{known}]}},"candidates":[{{"candidate_id":0,"semantic":{{"kind":"pass"}}}}]{ext}}}}}"#
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

#[test]
fn staged_obs_known_sets_viewer_bit_and_survives_redeal() {
    let deck = r#"{"name":"Lightning Bolt","count":4},{"name":"Counterspell","count":4},{"name":"Brainstorm","count":4},{"name":"Ponder","count":4},{"name":"Preordain","count":4},{"name":"Delver","count":4},{"name":"Island","count":6},{"name":"Mountain","count":6}"#;
    let gs = gs_for("p0", deck, true);
    let mut sess = custom_cat().build_session(&gs, 11);

    let bolt = sess.name_to_card["Lightning Bolt"];
    let cs = sess.name_to_card["Counterspell"];
    let bs = sess.name_to_card["Brainstorm"];
    let ponder = sess.name_to_card["Ponder"];
    let delver = sess.name_to_card["Delver"];

    // p0 (viewer) knows:
    // - p1's hand has Counterspell (1 known + 3 unknown = 4 cards)
    // - p1's library top[0] = Lightning Bolt, bottom[0] = Delver (2 pinned + 14 unknown = 16 cards)
    // - p0's own library top[0] = Brainstorm, bottom[0] = Ponder, plus unpinned `searching` Preordain
    let known = r#"
        {"owner_seat":"p1","zone":"hand","card_name":"Counterspell","object_id":null,"position_from_top":null,"position_from_bottom":null,"how":"revealed"},
        {"owner_seat":"p1","zone":"library","card_name":"Lightning Bolt","object_id":null,"position_from_top":0,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p1","zone":"library","card_name":"Delver","object_id":null,"position_from_top":null,"position_from_bottom":0,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Brainstorm","object_id":null,"position_from_top":0,"position_from_bottom":null,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Ponder","object_id":null,"position_from_top":null,"position_from_bottom":0,"how":"looked_at"},
        {"owner_seat":"p0","zone":"library","card_name":"Preordain","object_id":"srch1","position_from_top":null,"position_from_bottom":null,"how":"searching"}
    "#;
    let req = choose_obs("p0", 1, (0, 16, ""), (4, 16, ""), (known, ""));
    sess.observe(&req);
    let mut st = stage::stage_board(&sess, &req, 42);

    // Check staged `known` bitmasks and `seat_view::hidden` for viewer p0 (bit 0).
    let opp_hand = zone_slots(&mut st.buf.0, zone::hand(1), 0);
    assert_eq!(opp_hand.len(), 4);
    assert_eq!(opp_hand[0], (cs, 0b11, false));
    for &(.., known_mask, hidden) in &opp_hand[1..] {
        assert_eq!(known_mask, 0b10);
        assert!(hidden);
    }

    let opp_lib = zone_slots(&mut st.buf.0, zone::library(1), 0);
    assert_eq!(opp_lib.len(), 16);
    assert_eq!(opp_lib[0], (bolt, 0b01, false));
    assert_eq!(opp_lib[15], (delver, 0b01, false));
    for &(.., known_mask, hidden) in &opp_lib[1..15] {
        assert_eq!(known_mask, 0);
        assert!(hidden);
    }

    let own_lib = zone_slots(&mut st.buf.0, zone::library(0), 0);
    assert_eq!(own_lib.len(), 16);
    assert_eq!(own_lib[0], (bs, 0b01, false));
    assert_eq!(own_lib[15], (ponder, 0b01, false));
    for &(.., known_mask, hidden) in &own_lib[1..15] {
        // Unpinned `searching` cards and unknown library cards remain hidden so Redeal shuffles them.
        assert_eq!(known_mask, 0);
        assert!(hidden);
    }

    // Run `gx_search::determinise::Redeal` across 16 worlds from viewer p0's perspective:
    // known hand & pinned top/bottom library cards stay fixed, while unknown slots shuffle.
    let mut redeal = Redeal::new();
    let (mut wg, mut wd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut opp_unk_hands = BTreeSet::new();
    let mut opp_unk_libs = BTreeSet::new();
    let mut own_unk_libs = BTreeSet::new();

    for w in 0..16u32 {
        redeal
            .world(&st.buf.0, &st.buf.1, &mut wg, &mut wd, 0, world_seed(999, w))
            .expect("redeal world succeeds");
        let wh = zone_slots(&mut wg, zone::hand(1), 0);
        assert_eq!(wh[0], (cs, 0b11, false));
        opp_unk_hands.insert(wh[1..].iter().map(|&(c, ..)| c).collect::<Vec<_>>());

        let wl1 = zone_slots(&mut wg, zone::library(1), 0);
        assert_eq!(wl1[0], (bolt, 0b01, false));
        assert_eq!(wl1[15], (delver, 0b01, false));
        opp_unk_libs.insert(wl1[1..15].iter().map(|&(c, ..)| c).collect::<Vec<_>>());

        let wl0 = zone_slots(&mut wg, zone::library(0), 0);
        assert_eq!(wl0[0], (bs, 0b01, false));
        assert_eq!(wl0[15], (ponder, 0b01, false));
        own_unk_libs.insert(wl0[1..15].iter().map(|&(c, ..)| c).collect::<Vec<_>>());
    }

    assert!(
        opp_unk_hands.len() > 1,
        "unknown opponent hand cards must shuffle across worlds"
    );
    assert!(
        opp_unk_libs.len() > 1,
        "unknown opponent library cards must shuffle across worlds"
    );
    assert!(
        own_unk_libs.len() > 1,
        "unknown own library cards must shuffle across worlds"
    );
}

#[test]
fn staged_history_and_explicit_opp_hand_set_viewer_bit_and_survive_redeal() {
    let deck = r#"{"name":"Lightning Bolt","count":4},{"name":"Counterspell","count":4},{"name":"Delver","count":4},{"name":"Island","count":8},{"name":"Mountain","count":8}"#;

    // Part A: `x_public_history_v1` with viewer = p1 (seat 1) tracking opponent p0's hand + top/bottom library.
    let gs1 = gs_for("p1", deck, false);
    let mut sess1 = custom_cat().build_session(&gs1, 5);
    let bolt = sess1.name_to_card["Lightning Bolt"];
    let cs = sess1.name_to_card["Counterspell"];
    let delver = sess1.name_to_card["Delver"];

    // Step 1: p0 reveals Counterspell in hand and p1 looks at p0's top card (Delver).
    let h1 = r#"
        {"kind":"card_revealed","owner_seat":"p0","zone":"hand","card":{"object_id":null,"card_name":"Counterspell","owner_seat":"p0"}},
        {"kind":"looked_at","owner_seat":"p0","cards":[{"card":{"object_id":null,"card_name":"Delver","owner_seat":"p0"},"position_from_top":0}]}
    "#;
    let r1 = choose_obs("p1", 1, (4, 14, ""), (0, 14, ""), ("", h1));
    sess1.observe(&r1);

    // Step 2: p0 scries that single known top card (Delver) to bottom, then p1 sees new top card (Lightning Bolt).
    let h2 = r#"
        {"kind":"library_rearranged","owner_seat":"p0","top_count":0,"bottom_count":1},
        {"kind":"looked_at","owner_seat":"p0","cards":[{"card":{"object_id":null,"card_name":"Lightning Bolt","owner_seat":"p0"},"position_from_top":0}]}
    "#;
    let r2 = choose_obs("p1", 2, (4, 14, ""), (0, 14, ""), ("", h2));
    sess1.observe(&r2);

    let mut st1 = stage::stage_board(&sess1, &r2, 77);
    let p0_hand = zone_slots(&mut st1.buf.0, zone::hand(0), 1);
    assert_eq!(p0_hand.len(), 4);
    assert_eq!(p0_hand[0], (cs, 0b11, false));
    for &(.., known_mask, hidden) in &p0_hand[1..] {
        assert_eq!(known_mask, 0b01);
        assert!(hidden);
    }

    let p0_lib = zone_slots(&mut st1.buf.0, zone::library(0), 1);
    assert_eq!(p0_lib.len(), 14);
    assert_eq!(p0_lib[0], (bolt, 0b10, false));
    assert_eq!(p0_lib[13], (delver, 0b10, false));
    for &(.., known_mask, hidden) in &p0_lib[1..13] {
        assert_eq!(known_mask, 0);
        assert!(hidden);
    }

    let mut redeal = Redeal::new();
    let (mut wg, mut wd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut unk_hands = BTreeSet::new();
    let mut unk_libs = BTreeSet::new();
    for w in 0..16u32 {
        redeal
            .world(
                &st1.buf.0,
                &st1.buf.1,
                &mut wg,
                &mut wd,
                1,
                world_seed(555, w),
            )
            .expect("redeal world for seat 1 succeeds");
        let wh = zone_slots(&mut wg, zone::hand(0), 1);
        assert_eq!(wh[0], (cs, 0b11, false));
        unk_hands.insert(wh[1..].iter().map(|&(c, ..)| c).collect::<Vec<_>>());

        let wl = zone_slots(&mut wg, zone::library(0), 1);
        assert_eq!(wl[0], (bolt, 0b10, false));
        assert_eq!(wl[13], (delver, 0b10, false));
        unk_libs.insert(wl[1..13].iter().map(|&(c, ..)| c).collect::<Vec<_>>());
    }
    assert!(unk_hands.len() > 1);
    assert!(unk_libs.len() > 1);

    // Part B: explicit opponent `p.hand` entry with a card name sets viewer bit;
    // an unnamed placeholder entry stays hidden.
    let gs0 = gs_for("p0", deck, true);
    let sess0 = custom_cat().build_session(&gs0, 9);
    let cs0 = sess0.name_to_card["Counterspell"];
    let opp_hand_json = r#"
        {"object_id":"oh-vis","card_name":"Counterspell","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["instant"],"mana_value":2}},
        {"object_id":"oh-unk","card_name":null,"owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{}}
    "#;
    let r_exp = choose_obs("p0", 1, (0, 12, ""), (2, 12, opp_hand_json), ("", ""));
    let mut st_exp = stage::stage_board(&sess0, &r_exp, 33);
    let eh = zone_slots(&mut st_exp.buf.0, zone::hand(1), 0);
    assert_eq!(eh.len(), 2);
    assert_eq!(eh[0], (cs0, 0b11, false));
    assert_eq!(eh[1].1, 0b10);
    assert!(eh[1].2);

    for w in 0..8u32 {
        redeal
            .world(
                &st_exp.buf.0,
                &st_exp.buf.1,
                &mut wg,
                &mut wd,
                0,
                world_seed(777, w),
            )
            .expect("redeal world succeeds");
        let wh = zone_slots(&mut wg, zone::hand(1), 0);
        assert_eq!(wh[0], (cs0, 0b11, false));
    }
}
