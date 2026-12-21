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
    assert_eq!(
        zone::segment(r.order, r.zones, r.index, zone::hand(0)).len(),
        1
    );
    assert_eq!(
        zone::segment(r.order, r.zones, r.index, zone::hand(1)).len(),
        7
    );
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
        fn decide_mulligan(
            &mut self,
            sess: &ShadowSession,
            req: &Choose,
            seed: u64,
        ) -> Option<u64> {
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

#[test]
fn search_decider_and_searcher_accept_one_shot_root_prior() {
    use gx_search::sim::{Config as SimConfig, Never, Root, SearchCtx};
    use gx_search::tree::Searcher;
    use gx_server::shadow::{SearchConfig, SearchDecider};

    let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
    let gs = parse_game_start(
        &parse(br#"{"game_id":"hp1","seat":"p0","agent_seed":11,"own_deck":{"deck_id":"d0","name":"S","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]},"opponent_deck":{"deck_id":"d1","name":"O","decklist":[{"name":"Meadow","count":20},{"name":"Golem","count":20}]}}"#).unwrap(),
    );
    let sess = cat.build_session(&gs, 7);
    let req = parse_choose(
        &parse(br#"{"game_id":"hp1","decision":{"acting_seat":"p0","seat_step":1,"context":{"kind":"priority"},"observation":{"viewer":"p0","turn":2,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{"seat":"p0","life":18,"hand_count":1,"library_count":38,"hand":[{"object_id":"h1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}],"battlefield":[{"object_id":"b1","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["creature"],"keywords":["flying"],"mana_value":2,"power":3,"toughness":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"hand_count":6,"library_count":34,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":1,"semantic":{"kind":"play_land","source":{"object_id":"h1"}}}]}}"#).unwrap(),
    );

    let mut staged = stage::stage_observation(&sess, &req, 42).unwrap();
    assert!(staged.codes.len() >= 2);
    let _ = gx_view::chars::pull(
        &staged.buf.0,
        &mut staged.buf.1,
        &staged.prog,
        &mut staged.buf.2,
    );

    // 1. Direct Searcher::set_root_prior seeds root_prior and auto-clears for the next run.
    let mut searcher = Searcher::new(&staged.prog);
    let root = Root::new(
        &staged.buf.0,
        &staged.buf.1,
        &staged.prog,
        staged.decision,
        &staged.codes,
    );
    let mut cfg = SimConfig::DEFAULT;
    cfg.sims = 8;
    cfg.stop_early = false;
    cfg.land_first = false;
    let mut logits = vec![0i32; staged.codes.len()];
    logits[0] = 65_536 * 4;
    searcher.set_root_prior(&logits);
    let out1 = searcher.run(&root, &SearchCtx { seed: 99 }, &cfg, &mut Never);
    assert!(out1.searched);
    let n1 = usize::from(out1.root_n);
    assert!(n1 >= 2);
    let p_code0 = (0..n1)
        .find(|&i| out1.root_codes[i] == 0)
        .map(|i| out1.root_prior[i])
        .unwrap();
    assert!(
        p_code0 > 50_000,
        "expected strong prior on code 0, got {p_code0}"
    );

    // Second run without set_root_prior reverts to the default evaluator prior.
    let out2 = searcher.run(&root, &SearchCtx { seed: 99 }, &cfg, &mut Never);
    let n2 = usize::from(out2.root_n);
    assert_eq!(n2, n1);
    assert_ne!(out2.root_prior[..n2], out1.root_prior[..n1]);

    // 2. SearchDecider::decide_with_root_prior succeeds on a staged priority state.
    let mut decider = SearchDecider::new(SearchConfig {
        sims: 8,
        min_sims: 2,
        stop_early: false,
        ..SearchConfig::default()
    })
    .unwrap();
    let pick = decider.decide_with_root_prior(&mut staged, &req, None, Some(&logits));
    assert!(pick.is_some());

    // 3. SearchDecider::decide_multi_with_root_prior invokes callback once per determinization.
    let mut multi = SearchDecider::new(SearchConfig {
        sims: 16,
        min_sims: 2,
        determinizations: 2,
        stop_early: false,
        ..SearchConfig::default()
    })
    .unwrap();
    let mut st = gx_server::shadow::ShadowStats::default();
    let mut calls = 0u32;
    let mpick = multi
        .decide_multi_with_root_prior((&sess, &req, 77), &mut st, |s, _| {
            calls += 1;
            let mut l = vec![0i32; s.codes.len()];
            if !l.is_empty() {
                l[0] = 65_536 * 4;
            }
            Some(l)
        })
        .unwrap();
    assert!(mpick.is_some());
    assert_eq!(calls, 2);
}

#[test]
fn candidate_map_distinguishes_faces_cast_as_claimed_and_choose_color() {
    use gx_core::control::cast::operand as cast_op;
    use gx_core::control::{Decision, DecisionKind, Topic};
    use gx_core::legal::{
        class, code,
        operand::{Action, decode},
    };
    use gx_prog::subtype_kinds::ty;
    use gx_server::shadow::map::CandidateMap;
    use gx_state::event::emit::cast_as;
    use gx_view::ce::part::{Face, layout};

    struct MultiCastProg;
    impl Program for MultiCastProg {
        fn layout(&self, c: u16) -> u8 {
            match c {
                1 => layout::ADVENTURE,
                2 => layout::SPLIT,
                3 => layout::MODAL,
                _ => layout::NORMAL,
            }
        }
        fn face(&self, c: u16, f: u8) -> Face {
            match (c, f) {
                (1, 0) => Face {
                    types: ty::CREATURE,
                    mana_value: 3,
                    power: 4,
                    toughness: 3,
                    ..Face::default()
                },
                (1, 1) => Face {
                    types: ty::INSTANT,
                    mana_value: 2,
                    ..Face::default()
                },
                (2, 1) => Face {
                    types: ty::INSTANT,
                    mana_value: 2,
                    ..Face::default()
                },
                (2, 2) => Face {
                    types: ty::SORCERY,
                    mana_value: 3,
                    ..Face::default()
                },
                (3, 0) | (3, 1) => Face {
                    types: ty::LAND,
                    ..Face::default()
                },
                _ => Face {
                    types: ty::INSTANT,
                    mana_value: 1,
                    ..Face::default()
                },
            }
        }
    }

    let cat = ShadowCatalog::custom(
        Arc::new(MultiCastProg),
        vec![
            "Giant // Stomp".to_owned(),
            "Fire // Ice".to_owned(),
            "Front Crag // Back Crag".to_owned(),
            "Dart".to_owned(),
        ],
    );
    let gs = parse_game_start(
        &parse(br#"{"game_id":"cm1","seat":"p0","agent_seed":5,"own_deck":{"deck_id":"d0","name":"Own","decklist":[{"name":"Giant // Stomp","count":4},{"name":"Fire // Ice","count":4},{"name":"Front Crag // Back Crag","count":4},{"name":"Dart","count":4}]},"opponent_deck":{"deck_id":"d1","name":"Opp","decklist":[{"name":"Dart","count":20}]}}"#).unwrap(),
    );
    let sess = cat.build_session(&gs, 3);

    // 1. Adventure (normal vs inset), Split (left vs right), MDFC pathway (face 0 vs face 1),
    //    Graveyard Flashback vs Retrace, plus stack Adventure inset (`cast_as::INSET`) and Split right half (`face=2, HALF`).
    let req = parse_choose(
        &parse(br#"{"game_id":"cm1","decision":{"acting_seat":"p0","seat_step":1,"context":{"kind":"priority"},"observation":{"viewer":"p0","turn":4,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{"seat":"p0","life":20,"hand_count":3,"library_count":10,"hand":[{"object_id":"adv","card_name":"Giant // Stomp","full_name":"Giant // Stomp","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{}},{"object_id":"spl","card_name":"Fire // Ice","full_name":"Fire // Ice","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{}},{"object_id":"mdfc","card_name":"Front Crag // Back Crag","full_name":"Front Crag // Back Crag","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{}}],"battlefield":[],"graveyard":[{"object_id":"gy","card_name":"Dart","owner_seat":"p0","controller_seat":"p0","zone":"graveyard","characteristics":{}}],"exile":[]},{"seat":"p1","life":20,"hand_count":0,"library_count":10,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[{"object_id":"st_adv","card_name":"Stomp","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell"},{"object_id":"st_ice","card_name":"Ice","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell"},{"object_id":"st_fire","card_name":"Fire","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell"}],"known":[]},"candidates":[{"candidate_id":10,"semantic":{"kind":"cast_spell","method":"adventure","source":{"object_id":"adv"}}},{"candidate_id":11,"semantic":{"kind":"cast_spell","method":"normal","source":{"object_id":"adv"}}},{"candidate_id":20,"display_text":"Cast Ice","semantic":{"kind":"cast_spell","source":{"object_id":"spl"}}},{"candidate_id":21,"display_text":"Cast Fire","semantic":{"kind":"cast_spell","source":{"object_id":"spl"}}},{"candidate_id":30,"display_text":"Play Back Crag","semantic":{"kind":"play_land","source":{"object_id":"mdfc"}}},{"candidate_id":31,"display_text":"Play Front Crag","semantic":{"kind":"play_land","source":{"object_id":"mdfc"}}},{"candidate_id":40,"semantic":{"kind":"cast_spell","method":"retrace","source":{"object_id":"gy"}}},{"candidate_id":41,"semantic":{"kind":"cast_spell","method":"flashback","source":{"object_id":"gy"}}}]}}"#).unwrap(),
    );

    let mut staged = stage::stage_board(&sess, &req, 77);
    let s_adv = staged.v2_to_obj["adv"].slot;
    let s_spl = staged.v2_to_obj["spl"].slot;
    let s_mdfc = staged.v2_to_obj["mdfc"].slot;
    let s_gy = staged.v2_to_obj["gy"].slot;
    let land_code =
        |slot: u16, face: u8| code(class::SPECIAL, gx_core::control::land::operand(slot, face));
    staged.codes = vec![
        land_code(s_mdfc, 0),
        land_code(s_mdfc, 1),
        code(class::CAST, cast_op(s_adv, 0, cast_as::NORMAL)),
        code(class::CAST, cast_op(s_adv, 1, cast_as::INSET)),
        code(class::CAST, cast_op(s_spl, 1, cast_as::HALF)),
        code(class::CAST, cast_op(s_spl, 2, cast_as::HALF)),
        code(class::CAST, cast_op(s_gy, 0, 8)),
        code(class::CAST, cast_op(s_gy, 1, 9)),
    ];
    let cmap = CandidateMap::build(&staged, &req);
    assert!(
        cmap.unmapped_kinds.is_empty(),
        "unmapped={:?}",
        cmap.unmapped_kinds
    );
    let act = |cid: u64| decode(staged.codes[cmap.to_code(cid).unwrap()]);
    assert_eq!(
        act(10),
        Action::Cast {
            slot: s_adv,
            face: 1,
            mode: cast_as::INSET
        }
    );
    assert_eq!(
        act(11),
        Action::Cast {
            slot: s_adv,
            face: 0,
            mode: cast_as::NORMAL
        }
    );
    assert_eq!(
        act(20),
        Action::Cast {
            slot: s_spl,
            face: 2,
            mode: cast_as::HALF
        }
    );
    assert_eq!(
        act(21),
        Action::Cast {
            slot: s_spl,
            face: 1,
            mode: cast_as::HALF
        }
    );
    assert_eq!(
        act(30),
        Action::PlayLand {
            slot: s_mdfc,
            face: 1
        }
    );
    assert_eq!(
        act(31),
        Action::PlayLand {
            slot: s_mdfc,
            face: 0
        }
    );
    assert_eq!(
        act(40),
        Action::Cast {
            slot: s_gy,
            face: 1,
            mode: 9
        }
    );
    assert_eq!(
        act(41),
        Action::Cast {
            slot: s_gy,
            face: 0,
            mode: 8
        }
    );

    // 2. String `"choose_color"` candidates map cleanly to `Action::Choose { n: 0..=4 }`.
    let col_req = parse_choose(
        &parse(br#"{"game_id":"cm2","decision":{"acting_seat":"p0","seat_step":2,"context":{"kind":"choice"},"observation":{"viewer":"p0","turn":4,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{"seat":"p0","life":20,"hand_count":0,"library_count":10,"hand":[],"battlefield":[],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"hand_count":0,"library_count":10,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":100,"display_text":"White","semantic":{"kind":"choose_color","color":"W"}},{"candidate_id":101,"display_text":"Blue","semantic":{"kind":"choose_color","color":"blue"}},{"candidate_id":102,"display_text":"Black","semantic":{"kind":"choose_color","value":"B"}},{"candidate_id":103,"display_text":"Red","semantic":{"kind":"choose_color"}},{"candidate_id":104,"display_text":"G","semantic":{"kind":"choose_color","color":"green"}}]}}"#).unwrap(),
    );
    let mut col_staged = stage::stage_board(&sess, &col_req, 12);
    col_staged.decision = Decision {
        tag: 0,
        frame: 0,
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic: Topic::Plain,
        count: 5,
    };
    col_staged.codes = (0..5u32).map(|n| code(class::CHOOSE, n)).collect();
    let col_map = CandidateMap::build(&col_staged, &col_req);
    assert!(col_map.unmapped_kinds.is_empty());
    for (cid, want_n) in [(100u64, 0u32), (101, 1), (102, 2), (103, 3), (104, 4)] {
        assert_eq!(
            decode(col_staged.codes[col_map.to_code(cid).unwrap()]),
            Action::Choose { n: want_n }
        );
    }
}
