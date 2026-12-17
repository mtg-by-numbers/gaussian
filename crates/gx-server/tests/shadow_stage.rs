//! Unit tests for `gx-server::shadow` staging, stubbing and hidden-zone redeal.

gx_alloc::install!();

use std::sync::Arc;

use gx_core::control::DecisionKind;
use gx_front::json::parse;
use gx_server::sbagent::msg::{Choose, parse_choose, parse_game_start};
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{
    Decider, ShadowCatalog, ShadowConfig, ShadowPolicy, ShadowSession, StagedState, stage,
};
use gx_state::event::EmitStore;
use gx_state::zone;
use gx_view::ce::part::{NoProgram, Program};

#[test]
fn stage_stubs_and_hidden_redeal() {
    let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
    let gs = parse_game_start(
        &parse(br#"{"game_id":"s1","seat":"p0","agent_seed":11,"own_deck":{"deck_id":"d0","name":"S","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]},"opponent_deck":{"deck_id":"d1","name":"O","decklist":[{"name":"Meadow","count":20},{"name":"Golem","count":20}]}}"#).unwrap(),
    );
    let sess = cat.build_session(&gs, 7);
    assert_eq!(sess.stubbed_cards, 4);

    let req = parse_choose(
        &parse(br#"{"game_id":"s1","decision":{"acting_seat":"p0","seat_step":1,"context":{"kind":"priority"},"observation":{"viewer":"p0","turn":2,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{"seat":"p0","life":18,"hand_count":1,"library_count":38,"hand":[{"object_id":"h1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}],"battlefield":[{"object_id":"b1","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["creature"],"keywords":["flying"],"mana_value":2,"power":3,"toughness":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"hand_count":6,"library_count":34,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":1,"semantic":{"kind":"play_land","source":{"object_id":"h1"}}}]}}"#).unwrap(),
    );
    let mut a = stage::stage_observation(&sess, &req, 42).unwrap();
    let mut b = stage::stage_observation(&sess, &req, 42).unwrap();
    assert_eq!(a.decision.kind, DecisionKind::Priority);
    let slot = usize::from(a.v2_to_obj["b1"].slot);
    let face = a.prog.face(a.buf.0.regions().slots[slot].card, 0);
    assert_eq!((face.power, face.toughness), (3, 2));
    assert_ne!(face.keywords, 0);
    let (ra, rb) = (a.buf.0.regions(), b.buf.0.regions());
    assert_eq!(ra.seats[0].life, 18);
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::hand(1)).len(),
        6
    );
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::library(0)).len(),
        38
    );
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::library(1)).len(),
        34
    );
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::hand(1)),
        zone::segment(rb.order, rb.zones, rb.index, zone::hand(1)),
    );
}

#[test]
fn stage_board_stages_without_stepping() {
    let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
    let gs = parse_game_start(
        &parse(br#"{"game_id":"s2","seat":"p0","agent_seed":3,"own_deck":{"deck_id":"d0","name":"S","decklist":[{"name":"Sprite","count":40}]},"opponent_deck":{"deck_id":"d1","name":"O","decklist":[{"name":"Golem","count":40}]}}"#).unwrap(),
    );
    let sess = cat.build_session(&gs, 9);
    let req = parse_choose(
        &parse(br#"{"game_id":"s2","decision":{"acting_seat":"p0","seat_step":0,"context":{"kind":"choice"},"observation":{"viewer":"p0","turn":0,"phase_step":"pregame","active_seat":"p0","priority_seat":null,"passed_seats":[],"players":[{"seat":"p0","life":20,"hand_count":1,"library_count":39,"hand":[{"object_id":"h1","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["creature"],"mana_value":1,"power":1,"toughness":1}}],"battlefield":[],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"hand_count":7,"library_count":33,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":10,"semantic":{"kind":"mulligan","keep":true}},{"candidate_id":11,"semantic":{"kind":"mulligan","keep":false}}]}}"#).unwrap(),
    );
    let mut staged = stage::stage_board(&sess, &req, 123);
    assert!(staged.codes.is_empty());
    assert!(staged.v2_to_obj.contains_key("h1"));
    let r = staged.buf.0.regions();
    assert_eq!(zone::segment(r.order, r.zones, r.index, zone::hand(0)).len(), 1);
    assert_eq!(zone::segment(r.order, r.zones, r.index, zone::hand(1)).len(), 7);
}

#[test]
fn shadow_policy_mulligan_hook_overrides_land_heuristic() {
    struct KeepZeroLand {
        override_keep: bool,
        saw_mulligan: u32,
    }
    impl Decider for KeepZeroLand {
        fn decide(&mut self, _: &mut StagedState, _: &Choose) -> Option<usize> {
            Some(0)
        }
        fn decide_mulligan(&mut self, sess: &ShadowSession, req: &Choose, seed: u64) -> Option<u64> {
            self.saw_mulligan += 1;
            let _ = stage::stage_board(sess, req, seed);
            self.override_keep.then(|| {
                req.decision
                    .candidates
                    .iter()
                    .find(|c| c.semantic.keep == Some(true))
                    .unwrap()
                    .candidate_id
            })
        }
    }

    let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
    let gs = parse_game_start(
        &parse(br#"{"game_id":"m1","seat":"p0","agent_seed":5,"own_deck":{"deck_id":"d0","name":"Spy","decklist":[{"name":"Sprite","count":40}]},"opponent_deck":{"deck_id":"d1","name":"O","decklist":[{"name":"Golem","count":40}]}}"#).unwrap(),
    );
    let req = parse_choose(
        &parse(br#"{"game_id":"m1","decision":{"acting_seat":"p0","seat_step":0,"context":{"kind":"mulligan"},"observation":{"viewer":"p0","turn":0,"phase_step":"pregame","active_seat":"p0","priority_seat":null,"passed_seats":[],"players":[{"seat":"p0","life":20,"hand_count":7,"library_count":33,"hand":[{"object_id":"h1","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["creature"],"mana_value":1}}],"battlefield":[],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"hand_count":7,"library_count":33,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":10,"semantic":{"kind":"mulligan","keep":true}},{"candidate_id":11,"semantic":{"kind":"mulligan","keep":false}}]}}"#).unwrap(),
    );

    // Override active: keeps 0-land hand (candidate 10).
    let mut pol_override = ShadowPolicy::new(
        ShadowConfig::default(),
        cat.clone(),
        KeepZeroLand {
            override_keep: true,
            saw_mulligan: 0,
        },
    );
    pol_override.game_start(&gs);
    assert_eq!(pol_override.choose(&req), 10);

    // Default fallback (`None`): legacy 2-5 land heuristic ships 0-land hand (candidate 11).
    let mut pol_fallback = ShadowPolicy::new(
        ShadowConfig::default(),
        cat,
        KeepZeroLand {
            override_keep: false,
            saw_mulligan: 0,
        },
    );
    pol_fallback.game_start(&gs);
    assert_eq!(pol_fallback.choose(&req), 11);
}
