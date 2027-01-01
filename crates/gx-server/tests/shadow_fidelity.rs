//! Integration tests for Wave A `gx-server::shadow` fidelity fixes:
//! token/copy/transformed/face-down/phased-out status bits, stack targets/X/copy/modes/triggers,
//! player designations/counters/turn_history, all PT_COUNTERS (`-0/-1` Wall of Roots) & exact steps,
//! and granted mana ability mapping (`Abundant Growth`, dual lands, chosen-color gates).

gx_alloc::install!();

use std::collections::BTreeSet;
use std::sync::Arc;

use gx_core::control::{DecisionKind, resolve::effect_of, step};
use gx_core::legal::operand::{Action, decode};
use gx_encode::view::{Named, Place};
use gx_encode::{Board, SeatView};
use gx_front::json::parse;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw_bits;
use gx_server::sbagent::msg::{Choose, GameStart, parse_choose, parse_game_start};
use gx_server::shadow::{ShadowCatalog, map::CandidateMap, stage};
use gx_state::event::{EmitStore, counter, designation, push_ability, stack_word};
use gx_state::zone::status;
use gx_view::ce::part::NoProgram;
use gx_view::derive::Buffer;
use gx_view::sba_cand::counter as ctr;

fn real_cat() -> Option<ShadowCatalog> {
    match ShadowCatalog::load_real() {
        Ok(cat) => Some(cat),
        Err(e) if std::env::var_os("GX_ORACLE_REQUIRE").is_none() => {
            println!("shadow_fidelity: SKIP: {e}");
            None
        }
        Err(e) => panic!("GX_ORACLE_REQUIRE set but load_real failed: {e}"),
    }
}

fn gs(own: &[&str], opp: &[&str]) -> GameStart {
    let dl = |xs: &[&str]| {
        xs.iter()
            .map(|c| format!(r#"{{"name":"{c}","count":4}}"#))
            .collect::<Vec<_>>()
            .join(",")
    };
    let s = format!(
        r#"{{"game_id":"wf","seat":"p0","agent_seed":17,"own_deck":{{"deck_id":"d0","name":"O","decklist":[{}]}},"opponent_deck":{{"deck_id":"d1","name":"P","decklist":[{}]}}}}"#,
        dl(own),
        dl(opp),
    );
    parse_game_start(&parse(s.as_bytes()).unwrap())
}

fn choose_json(
    (step_no, turn, phase): (u64, u32, &str),
    (p0, p1): (&str, &str),
    (stack, cands): (&str, &str),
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
        r#"{{"game_id":"wf","decision":{{"acting_seat":"p0","seat_step":{step_no},"context":{{"kind":"priority"}},"observation":{{"viewer":"p0","turn":{turn},"phase_step":"{phase}","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{p0},{p1}],"stack":[{stack}],"known":[]}},"candidates":[{cands}]{ext}}}}}"#
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

fn player_json(seat: &str, life: i32, bf: &str, extra: &str) -> String {
    format!(
        r#"{{"seat":"{seat}","life":{life},"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":0,"library_count":20,"hand":[],"battlefield":[{bf}],"graveyard":[],"exile":[]{extra}}}"#
    )
}

#[test]
fn token_copy_transformed_face_down_and_phased_out_status_bits() {
    let Some(cat) = real_cat() else { return };
    let sess = cat.build_session(
        &gs(
            &["The Modern Age // Vector Glider", "Grizzly Bears", "Island"],
            &["Island"],
        ),
        7,
    );
    let bf = [
        r#"{"object_id":"tok","card_name":"Treasure Token","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":true,"copy":false,"face_down":false,"characteristics":{"types":["artifact"],"subtypes":["treasure"],"mana_value":0},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{},"phased_out":false,"statuses":[]}}"#,
        r#"{"object_id":"tok_cp","card_name":"Grizzly Bears","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":true,"copy":true,"face_down":false,"characteristics":{"types":["creature"],"subtypes":["bear"],"mana_value":2,"power":2,"toughness":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{},"phased_out":false,"statuses":[]}}"#,
        r#"{"object_id":"cp_only","card_name":"Grizzly Bears","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":false,"copy":true,"face_down":false,"characteristics":{"types":["creature"],"subtypes":["bear"],"mana_value":2,"power":2,"toughness":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{},"phased_out":false,"statuses":[]}}"#,
        r#"{"object_id":"dfc_full","card_name":"Vector Glider","full_name":"The Modern Age // Vector Glider","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":false,"copy":false,"face_down":false,"characteristics":{"types":["creature"],"subtypes":["spirit"],"colors":["blue"],"mana_value":2,"power":2,"toughness":3,"keywords":["flying"]},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{},"phased_out":false,"statuses":[]}}"#,
        r#"{"object_id":"dfc_back","card_name":"Vector Glider","full_name":null,"owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":false,"copy":false,"face_down":false,"characteristics":{"types":["creature"],"subtypes":["spirit"],"colors":["blue"],"mana_value":2,"power":2,"toughness":3,"keywords":["flying"]},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{},"phased_out":false,"statuses":[]}}"#,
        r#"{"object_id":"fd","card_name":"Grizzly Bears","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":false,"copy":false,"face_down":true,"characteristics":{"types":["creature"],"mana_value":0,"power":2,"toughness":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{},"phased_out":false,"statuses":[]}}"#,
        r#"{"object_id":"po","card_name":"Island","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":false,"copy":false,"face_down":false,"characteristics":{"types":["land"],"subtypes":["island"],"mana_value":0},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{},"phased_out":true,"statuses":[]}}"#,
    ]
    .join(",");
    let req = choose_json(
        (1, 3, "precombat_main"),
        (
            &player_json("p0", 20, &bf, ""),
            &player_json("p1", 20, "", ""),
        ),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        "",
    );
    let staged = stage::stage_observation(&sess, &req, 42).unwrap();
    let slot_of = |id: &str| staged.buf.0.slots[usize::from(staged.v2_to_obj[id].slot)];

    assert_ne!(slot_of("tok").status & status::TOKEN, 0);
    assert_eq!(slot_of("tok").status & status::COPY, 0);
    assert_ne!(slot_of("tok").base, 0);

    assert_ne!(slot_of("tok_cp").status & status::TOKEN, 0);
    assert_ne!(slot_of("tok_cp").status & status::COPY, 0);

    assert_eq!(slot_of("cp_only").status & status::TOKEN, 0);
    assert_ne!(slot_of("cp_only").status & status::COPY, 0);

    for id in ["dfc_full", "dfc_back"] {
        let sl = slot_of(id);
        assert_eq!(sl.face, 1, "{id} should use back face 1");
        let ch = gx_view::chars::get(&staged.buf.1.view(), usize::from(staged.v2_to_obj[id].slot))
            .unwrap();
        assert_ne!(
            u32::from(gx_view::chars::status(&ch)) >> gx_prog::filter::status::TRANSFORMED & 1,
            0,
            "{id} should be transformed"
        );
        assert_eq!((ch.power, ch.toughness), (2, 3), "{id} back face P/T");
    }

    assert_ne!(slot_of("fd").status & status::FACE_DOWN, 0);
    assert_ne!(slot_of("po").status & status::PHASED_OUT, 0);
}

#[test]
fn stack_targets_x_copy_modes_and_compiled_triggers() {
    let Some(cat) = real_cat() else { return };
    let sess = cat.build_session(
        &gs(
            &[
                "Counterspell",
                "Lightning Bolt",
                "Nyxborn Hydra",
                "Abrade",
                "Lembas",
                "Great Furnace",
                "Island",
            ],
            &["Island"],
        ),
        13,
    );
    let bf = [
        r#"{"object_id":"gf","card_name":"Great Furnace","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["artifact","land"],"mana_value":0},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#,
        r#"{"object_id":"lb_bf","card_name":"Lembas","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["artifact"],"subtypes":["food"],"mana_value":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#,
    ]
    .join(",");
    // Top-first stack order: Counterspell copy targets Bolt; Bolt targets p1; Hydra has X=4;
    // Abrade chooses mode 1 targeting Great Furnace; two Lembas triggers (one with live source, one left).
    let stack = [
        r#"{"object_id":"st_cs","card_name":"Counterspell","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell","copy":true,"targets":[{"object":{"object_id":"st_bolt"}}],"modes":[0],"x_value":null}"#,
        r#"{"object_id":"st_bolt","card_name":"Lightning Bolt","owner_seat":"p1","controller_seat":"p1","stack_kind":"spell","copy":false,"targets":[{"player":"p1"}],"modes":[0],"x_value":null}"#,
        r#"{"object_id":"st_hy","card_name":"Nyxborn Hydra","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell","copy":false,"targets":[],"modes":[0],"x_value":4}"#,
        r#"{"object_id":"st_ab","card_name":"Abrade","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell","copy":false,"targets":[{"object":{"object_id":"gf"}}],"modes":[1],"x_value":null}"#,
        r#"{"object_id":"st_lb_etb","card_name":"Lembas","owner_seat":"p0","controller_seat":"p0","stack_kind":"triggered_ability","source":{"object_id":"lb_bf"},"copy":false,"targets":[],"modes":[]}"#,
        r#"{"object_id":"st_lb_ltb","card_name":"Lembas","owner_seat":"p0","controller_seat":"p0","stack_kind":"triggered_ability","source":null,"copy":false,"targets":[],"modes":[]}"#,
    ]
    .join(",");
    let req = choose_json(
        (1, 4, "precombat_main"),
        (
            &player_json("p0", 20, &bf, ""),
            &player_json("p1", 20, "", ""),
        ),
        (&stack, r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        "",
    );
    let mut staged = stage::stage_observation(&sess, &req, 42).unwrap();
    let slot_of =
        |s: &stage::StagedState, id: &str| s.buf.0.slots[usize::from(s.v2_to_obj[id].slot)];

    // Counterspell copy: status::COPY set; non-modal spell does NOT allocate dummy choice_at for modes:[0].
    let sl_cs = slot_of(&staged, "st_cs");
    assert_ne!(sl_cs.status & status::COPY, 0);
    assert_eq!(sl_cs.choice_at, 0);

    // Nyxborn Hydra: cast_x == 4.
    let sl_hy = slot_of(&staged, "st_hy");
    assert_eq!(sl_hy.cast_x, 4);

    // Abrade: modal spell with mode 1 -> choice_at allocated with bit 1 (0b10).
    let sl_ab = slot_of(&staged, "st_ab");
    let (ch_first, _) = stack_word::run(sl_ab.choice_at).expect("Abrade choice_at");
    assert_eq!(staged.buf.0.choices[ch_first], 1 << 1);

    // Triggered abilities: PROGRAM flag set and effect_of resolves; ETB vs LTB disambiguated!
    let sl_etb = slot_of(&staged, "st_lb_etb");
    let sl_ltb = slot_of(&staged, "st_lb_ltb");
    assert_ne!(sl_etb.cast_flags & push_ability::PROGRAM, 0);
    assert_ne!(sl_ltb.cast_flags & push_ability::PROGRAM, 0);
    assert!(effect_of(&staged.prog, &sl_etb).is_some());
    assert!(effect_of(&staged.prog, &sl_ltb).is_some());
    assert_ne!(
        sl_etb.stack_ability, sl_ltb.stack_ability,
        "Lembas ETB (source alive) vs LTB (source null) should pick distinct triggers"
    );

    let bolt_card = slot_of(&staged, "st_bolt").card;
    let gf_card = slot_of(&staged, "gf").card;

    // Verify SeatView::stack_targets reads stack-to-stack, player, and permanent targets!
    let cv = staged.buf.1.view();
    let view = SeatView::new(Board::new(&mut staged.buf.0, Some(cv)), 0);
    let targets: Vec<_> = view.stack_targets().collect();
    let pos = |pl: Place, card: u16| {
        view.objects()
            .find(|o| o.place == pl && o.card == card)
            .unwrap()
            .at
    };
    let cs_at = pos(Place::Stack, sl_cs.card);
    let bolt_at = pos(Place::Stack, bolt_card);
    let ab_at = pos(Place::Stack, sl_ab.card);
    let gf_at = pos(Place::Battlefield, gf_card);
    assert!(
        targets
            .iter()
            .any(|t| t.source == cs_at && t.target == Named::Object(bolt_at))
    );
    assert!(
        targets
            .iter()
            .any(|t| t.source == bolt_at && t.target == Named::Seat(1))
    );
    assert!(
        targets
            .iter()
            .any(|t| t.source == ab_at && t.target == Named::Object(gf_at))
    );
}

#[test]
fn player_designations_counters_and_turn_history() {
    let Some(cat) = real_cat() else { return };
    let mut sess = cat.build_session(
        &gs(&["Grizzly Bears", "Lightning Bolt", "Forest"], &["Forest"]),
        19,
    );

    let p0_d1 = player_json(
        "p0",
        20,
        "",
        r#","poison":5,"counters":{"energy":3,"rad":2,"experience":4},"designations":["monarch","city_blessing"]"#,
    );
    let p1_d1 = player_json(
        "p1",
        20,
        "",
        r#","designations":["initiative"],"progress":{"dungeon":null,"dungeon_room":null,"ring_tempted":0,"speed":2}"#,
    );
    let hist_d1 = [
        r#"{"kind":"turn_began","turn":3,"active_seat":"p0"}"#,
        r#"{"kind":"draw","seat":"p0","card":{"object_id":null,"card_name":"Forest","owner_seat":"p0"}}"#,
        r#"{"kind":"zone_move","owner_seat":"p0","card":{"object_id":null,"card_name":"Lightning Bolt","owner_seat":"p0"},"from":{"zone":"hand"},"to":{"zone":"stack"}}"#,
        r#"{"kind":"zone_move","owner_seat":"p0","card":{"object_id":null,"card_name":"Grizzly Bears","owner_seat":"p0"},"from":{"zone":"stack"},"to":{"zone":"battlefield"}}"#,
    ]
    .join(",");
    let req1 = choose_json(
        (1, 3, "precombat_main"),
        (&p0_d1, &p1_d1),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        &hist_d1,
    );
    // Stateless stage (without prior observe) still populates turn_history from req1.public_history.
    let mut st_stateless = stage::stage_observation(&sess, &req1, 11).unwrap();
    {
        let r = st_stateless.buf.0.regions();
        assert_eq!(r.seats[0].poison, 5);
        assert_eq!(r.seats[0].energy, 3);
        assert_eq!(r.seats[0].rad, 2);
        assert_ne!(r.seats[0].designations & (1 << designation::MONARCH), 0);
        assert_ne!(
            r.seats[0].designations & (1 << designation::CITYS_BLESSING),
            0
        );
        assert_ne!(r.seats[1].designations & (1 << designation::INITIATIVE), 0);
        assert_eq!(r.seats[1].speed, 2);
        assert_eq!(r.seat_facts[0].experience, 4);
    }
    let th_stateless = SeatView::new(Board::new(&mut st_stateless.buf.0, None), 0).turn_history(0);
    assert_eq!(
        (
            th_stateless.draws,
            th_stateless.casts,
            th_stateless.nonland_entered
        ),
        (1, 1, 1)
    );

    // Stateful observe across two decisions in the same turn accumulates deltas + life changes.
    sess.observe(&req1);
    let hist_d2 = [
        r#"{"kind":"zone_move","owner_seat":"p0","card":{"object_id":null,"card_name":"Grizzly Bears","owner_seat":"p0"},"from":{"zone":"battlefield"},"to":{"zone":"graveyard"}}"#,
        r#"{"kind":"token_created","controller_seat":"p0","card":{"object_id":null,"card_name":"Treasure Token","owner_seat":"p0"}}"#,
    ]
    .join(",");
    let req2 = choose_json(
        (2, 3, "precombat_main"),
        (
            &player_json("p0", 23, "", ""),
            &player_json("p1", 17, "", ""),
        ),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        &hist_d2,
    );
    sess.observe(&req2);
    let mut st2 = stage::stage_observation(&sess, &req2, 12).unwrap();
    let v2 = SeatView::new(Board::new(&mut st2.buf.0, None), 0);
    let (h0, h1) = (v2.turn_history(0), v2.turn_history(1));
    assert_eq!(
        (h0.draws, h0.casts, h0.creatures_died, h0.nonland_entered),
        (1, 1, 1, 2)
    );
    assert_eq!((h0.life_gained, h0.life_lost), (3, 0));
    assert_eq!((h1.life_gained, h1.life_lost), (0, 3));

    // Next turn resets turn_history.
    let req3 = choose_json(
        (3, 4, "upkeep"),
        (
            &player_json("p0", 23, "", ""),
            &player_json("p1", 17, "", ""),
        ),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        r#"{"kind":"turn_began","turn":4,"active_seat":"p0"}"#,
    );
    sess.observe(&req3);
    let mut st3 = stage::stage_observation(&sess, &req3, 13).unwrap();
    let h3 = SeatView::new(Board::new(&mut st3.buf.0, None), 0).turn_history(0);
    assert_eq!(
        (h3.draws, h3.casts, h3.creatures_died, h3.life_gained),
        (0, 0, 0, 0)
    );
}

#[test]
fn pt_counters_wall_of_roots_keyword_counters_and_exact_steps() {
    let Some(cat) = real_cat() else { return };
    let sess = cat.build_session(
        &gs(&["Wall of Roots", "Grizzly Bears", "Forest"], &["Forest"]),
        23,
    );

    let bf = [
        r#"{"object_id":"wor","card_name":"Wall of Roots","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["creature"],"subtypes":["plant","wall"],"keywords":["defender"],"mana_value":2,"power":0,"toughness":3},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{"m0m1":2}}}"#,
        r#"{"object_id":"bear","card_name":"Grizzly Bears","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["creature"],"subtypes":["bear"],"mana_value":2,"power":3,"toughness":4},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{"+1/+0":1,"p0p2":1,"flying":1,"deathtouch":1}}}"#,
    ]
    .join(",");

    // 1. combat_damage maps to step::id::DAMAGE (not END_COMBAT), and PT/keyword counters work.
    let req_dmg = choose_json(
        (1, 4, "combat_damage"),
        (
            &player_json("p0", 20, &bf, ""),
            &player_json("p1", 20, "", ""),
        ),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        "",
    );
    let st_dmg = stage::stage_observation(&sess, &req_dmg, 42).unwrap();
    assert_eq!(st_dmg.decision.kind, DecisionKind::Priority);
    assert_eq!(st_dmg.buf.0.turn_plan.cursor, step::id::DAMAGE);

    let wor_si = usize::from(st_dmg.v2_to_obj["wor"].slot);
    let m0m1_id = ctr::PT_COUNTERS
        .iter()
        .find(|&&(n, _, _, _)| n == "-0/-1")
        .unwrap()
        .1;
    assert_eq!(
        ctr::counters_in(
            &st_dmg.buf.0.counter_spill,
            &st_dmg.buf.0.slots[wor_si],
            m0m1_id
        ),
        2
    );
    let wor_ch = gx_view::chars::get(&st_dmg.buf.1.view(), wor_si).unwrap();
    assert_eq!(
        (wor_ch.power, wor_ch.toughness),
        (0, 3),
        "Wall of Roots 0/5 with two -0/-1 counters = 0/3"
    );

    let bear_si = usize::from(st_dmg.v2_to_obj["bear"].slot);
    let bear_ch = gx_view::chars::get(&st_dmg.buf.1.view(), bear_si).unwrap();
    assert_eq!(
        (bear_ch.power, bear_ch.toughness),
        (3, 4),
        "Bear 2/2 + (+1/+0) + (+0/+2) = 3/4"
    );
    let sig = u128::from_le_bytes(bear_ch.signature);
    let kws = (sig >> 80) as u64;
    assert_ne!(kws & kw_bits::FLYING, 0);
    assert_ne!(kws & kw_bits::DEATHTOUCH, 0);
    assert_eq!(
        ctr::counters_in(
            &st_dmg.buf.0.counter_spill,
            &st_dmg.buf.0.slots[bear_si],
            counter::KEYWORD_FROM + kw_bits::FLYING.trailing_zeros() as u8,
        ),
        1
    );

    // 2. cleanup maps to step::id::CLEANUP (not END) and stays in cleanup on the same turn!
    let req_cln = choose_json(
        (2, 4, "cleanup"),
        (
            &player_json("p0", 20, &bf, ""),
            &player_json("p1", 20, "", ""),
        ),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        "",
    );
    let st_cln = stage::stage_observation(&sess, &req_cln, 43).unwrap();
    assert_eq!(st_cln.decision.kind, DecisionKind::Priority);
    assert_eq!(st_cln.buf.0.turn_plan.cursor, step::id::CLEANUP);
    assert_eq!(st_cln.buf.0.turn_plan.turn_no, 4);
    assert_eq!(st_cln.buf.0.turn_plan.active, 0);
}

#[test]
fn granted_mana_abilities_abundant_growth_and_sea_gate_mapping() {
    let Some(cat) = real_cat() else { return };
    let sess = cat.build_session(
        &gs(
            &["Abundant Growth", "Forest", "Drossforge Bridge", "Sea Gate"],
            &["Mountain"],
        ),
        31,
    );
    let bf = [
        r#"{"object_id":"f1","card_name":"Forest","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"supertypes":["basic"],"types":["land"],"subtypes":["forest"],"mana_value":0},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#,
        r#"{"object_id":"ag1","card_name":"Abundant Growth","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["enchantment"],"subtypes":["aura"],"colors":["green"],"mana_value":1},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"attached_to":{"object":{"object_id":"f1"}}}}"#,
        r#"{"object_id":"br1","card_name":"Drossforge Bridge","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["artifact","land"],"mana_value":0},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#,
        r#"{"object_id":"ag2","card_name":"Abundant Growth","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["enchantment"],"subtypes":["aura"],"colors":["green"],"mana_value":1},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"attached_to":{"object":{"object_id":"br1"}}}}"#,
        r#"{"object_id":"sg1","card_name":"Sea Gate","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["land"],"subtypes":["gate"],"mana_value":0},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"chosen":[{"kind":"color","value":"white"}]}}"#,
    ]
    .join(",");
    let cands = [
        r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#,
        // Forest printed G + Abundant Growth granted W/U/B/R/G
        r#"{"candidate_id":1,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"G","source":{"object_id":"f1"}}}"#,
        r#"{"candidate_id":2,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"W","source":{"object_id":"f1"}}}"#,
        r#"{"candidate_id":3,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"U","source":{"object_id":"f1"}}}"#,
        r#"{"candidate_id":4,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"B","source":{"object_id":"f1"}}}"#,
        r#"{"candidate_id":5,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"R","source":{"object_id":"f1"}}}"#,
        r#"{"candidate_id":6,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"G","source":{"object_id":"f1"}}}"#,
        // Drossforge Bridge printed B/R (ab 0 in SB) + Abundant Growth granted W/U/B/R/G (ab 1 in SB)
        r#"{"candidate_id":7,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"B","source":{"object_id":"br1"}}}"#,
        r#"{"candidate_id":8,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"R","source":{"object_id":"br1"}}}"#,
        r#"{"candidate_id":9,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"W","source":{"object_id":"br1"}}}"#,
        r#"{"candidate_id":10,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"U","source":{"object_id":"br1"}}}"#,
        r#"{"candidate_id":11,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"B","source":{"object_id":"br1"}}}"#,
        r#"{"candidate_id":12,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"R","source":{"object_id":"br1"}}}"#,
        r#"{"candidate_id":13,"semantic":{"kind":"activate_mana_ability","ability_index":1,"mana_choice":"G","source":{"object_id":"br1"}}}"#,
        // Sea Gate chosen white: U + W
        r#"{"candidate_id":14,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"U","source":{"object_id":"sg1"}}}"#,
        r#"{"candidate_id":15,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"W","source":{"object_id":"sg1"}}}"#,
    ]
    .join(",");
    let req = choose_json(
        (1, 4, "precombat_main"),
        (
            &player_json("p0", 20, &bf, ""),
            &player_json("p1", 20, "", ""),
        ),
        ("", &cands),
        "",
    );
    let staged = stage::stage_observation(&sess, &req, 42).unwrap();
    let cmap = CandidateMap::build(&staged, &req);
    assert!(
        cmap.unmapped_kinds.is_empty(),
        "expected 0 unmapped candidates, got {:?}",
        cmap.unmapped_kinds
    );
    // Every single legal Action::Mana code in staged.codes must have a reverse mapping to wire!
    for (idx, &code) in staged.codes.iter().enumerate() {
        if let Action::Mana { slot, ability } = decode(code) {
            assert!(
                cmap.to_wire(idx).is_some(),
                "unmapped Action::Mana slot={slot} ability={ability}"
            );
        }
    }
    // Forest's 5 granted colors + printed G map to 6 distinct mana abilities; Bridge's 7 map to 7 distinct!
    let distinct_abs = |cids: std::ops::RangeInclusive<u64>| -> BTreeSet<u8> {
        cids.map(
            |cid| match decode(staged.codes[cmap.to_code(cid).unwrap()]) {
                Action::Mana { ability, .. } => ability,
                other => panic!("expected Action::Mana for cid {cid}, got {other:?}"),
            },
        )
        .collect()
    };
    assert_eq!(distinct_abs(1..=6).len(), 6);
    assert_eq!(distinct_abs(7..=13).len(), 7);
    assert_eq!(distinct_abs(14..=15).len(), 2);
}

#[test]
fn custom_catalog_step_and_counter_sanity_without_card_data() {
    let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
    let sess = cat.build_session(&gs(&["Wall"], &["Wall"]), 5);
    let bf = r#"{"object_id":"w","card_name":"Wall","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":true,"characteristics":{"types":["creature"],"mana_value":0,"power":0,"toughness":5},"permanent":{"tapped":false,"summoning_sick":false,"damage":0,"counters":{"-0/-1":3,"+2/+2":1}}}"#;
    let req = choose_json(
        (1, 2, "combat_damage"),
        (
            &player_json("p0", 20, bf, r#","designations":["monarch"]"#),
            &player_json("p1", 20, "", ""),
        ),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        "",
    );
    let st = stage::stage_observation(&sess, &req, 7).unwrap();
    let si = usize::from(st.v2_to_obj["w"].slot);
    assert_ne!(st.buf.0.slots[si].status & status::TOKEN, 0);
    assert_eq!(st.buf.0.turn_plan.cursor, step::id::DAMAGE);
    assert_ne!(
        st.buf.0.seats[0].designations & (1 << designation::MONARCH),
        0
    );
    let m0m1 = ctr::PT_COUNTERS
        .iter()
        .find(|&&(n, _, _, _)| n == "-0/-1")
        .unwrap()
        .1;
    let p2p2 = ctr::PT_COUNTERS
        .iter()
        .find(|&&(n, _, _, _)| n == "+2/+2")
        .unwrap()
        .1;
    assert_eq!(
        ctr::counters_in(&st.buf.0.counter_spill, &st.buf.0.slots[si], m0m1),
        3
    );
    assert_eq!(
        ctr::counters_in(&st.buf.0.counter_spill, &st.buf.0.slots[si], p2p2),
        1
    );
    let ch = gx_view::chars::get(&st.buf.1.view(), si).unwrap();
    assert_eq!(
        (ch.power, ch.toughness),
        (0, 5),
        "stubbed token counter P/T must match wire P/T without double-counting"
    );
}

#[test]
fn closed_decklist_resolves_opponent_basic_lands_and_keys_stubs() {
    let Some(cat) = real_cat() else { return };
    // Closed-decklist (`opponent_deck: null`, no deck_catalog): own deck is Mono-Blue Island only.
    let raw_gs = r#"{"game_id":"cd1","seat":"p0","agent_seed":29,"own_deck":{"deck_id":"d0","name":"MonoU","decklist":[{"name":"Island","count":20}]},"opponent_deck":null}"#;
    let start = parse_game_start(&parse(raw_gs.as_bytes()).unwrap());
    let mut sess = cat.build_session(&start, 11);
    assert_eq!(
        sess.stubbed_cards, 0,
        "pre-linked basic anchors must not inflate stubbed_cards"
    );

    for basic in [
        "Plains",
        "Island",
        "Swamp",
        "Mountain",
        "Forest",
        "Snow-Covered Mountain",
    ] {
        let cid = sess
            .lookup_card(basic, false)
            .expect("basic land pre-linked");
        assert!(
            cid < sess.prog.stub_base(),
            "{basic} must compile below stub_base"
        );
        assert!(sess.facts.key(cid) > 0, "{basic} must have real card_key");
        assert!(
            sess.facts.get(cid, 0).is_some_and(|f| f.produces != 0),
            "{basic} must produce mana"
        );
    }

    // Opponent plays Mountain + Lightning Bolt (unlinked non-basic in closed-decklist mode).
    let opp_bf = r#"{"object_id":"om1","card_name":"Mountain","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["land"],"supertypes":["basic"],"subtypes":["mountain"],"mana_value":0},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    let opp_gy = r#""graveyard":[{"object_id":"ob1","card_name":"Lightning Bolt","owner_seat":"p1","controller_seat":"p1","zone":"graveyard","characteristics":{"types":["instant"],"colors":["red"],"mana_value":1}}],"hand_count":3,"library_count":15"#;
    let p1 = format!(
        r#"{{"seat":"p1","life":20,"lands_played_this_turn":1,"mana_pool":{{}},"hand":[],"battlefield":[{opp_bf}],{opp_gy},"exile":[]}}"#
    );
    let req = choose_json(
        (1, 2, "precombat_main"),
        (&player_json("p0", 20, "", ""), &p1),
        ("", r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
        "",
    );
    sess.observe(&req);
    let st = stage::stage_observation(&sess, &req, 42).unwrap();
    let mtn_card = st.buf.0.slots[usize::from(st.v2_to_obj["om1"].slot)].card;
    assert!(mtn_card < st.prog.stub_base());
    let bolt_card = st.buf.0.slots[usize::from(st.v2_to_obj["ob1"].slot)].card;
    assert!(
        st.facts.key(bolt_card) > 0,
        "dynamically stubbed real opponent card receives real oracle card_key"
    );
}
