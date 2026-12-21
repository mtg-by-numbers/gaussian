//! Integration tests for upstreamed SpellBench v2 shadow-bridge fixes:
//! non-autopay mana bridge, stack abilities & top-first order, Undercity
//! Forge/Trap! choice_eval, and stubbed token subtypes (`Of One Mind`).

gx_alloc::install!();

use gx_encode::{
    Board, SeatView,
    view::{Place, StackKind},
};
use gx_front::json::parse;
use gx_server::sbagent::{
    msg::{Choose, GameStart, parse_choose, parse_game_start},
    policy::Policy,
};
use gx_server::shadow::{
    Decider, ShadowCatalog, ShadowConfig, ShadowPolicy, StagedState, choice_eval::evaluate_choice,
    map::CandidateMap, stage,
};
use gx_state::{
    event::{EmitStore, emit::SOURCELESS},
    store::n4,
    zone,
};
use gx_view::derive::Buffer;

fn real_cat() -> Option<ShadowCatalog> {
    match ShadowCatalog::load_real() {
        Ok(cat) => Some(cat),
        Err(e) if std::env::var_os("GX_ORACLE_REQUIRE").is_none() => {
            println!("shadow_bridge_upstream: SKIP: {e}");
            None
        }
        Err(e) => panic!("GX_ORACLE_REQUIRE set but load_real failed: {e}"),
    }
}

fn gs(own: &str, opp: &str) -> GameStart {
    let dl = |s: &str| {
        s.split('|')
            .map(|c| format!(r#"{{"name":"{c}","count":4}}"#))
            .collect::<Vec<_>>()
            .join(",")
    };
    let s = format!(
        r#"{{"game_id":"u","seat":"p0","agent_seed":19,"own_deck":{{"deck_id":"d0","name":"O","decklist":[{}]}},"opponent_deck":{{"deck_id":"d1","name":"P","decklist":[{}]}}}}"#,
        dl(own),
        dl(opp),
    );
    parse_game_start(&parse(s.as_bytes()).unwrap())
}

fn req(
    (ctx, ph, act): (&str, &str, &str),
    (pool, hand, bf, obf): (&str, &str, &str, &str),
    (olife, stk, cs): (i32, &str, &str),
) -> Choose {
    let s = format!(
        r#"{{"game_id":"u","decision":{{"acting_seat":"p0","seat_step":1,"context":{ctx},"observation":{{"viewer":"p0","turn":4,"phase_step":"{ph}","active_seat":"{act}","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played":0,"mana_pool":{pool},"hand_count":2,"library_count":20,"hand":[{hand}],"battlefield":[{bf}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":{olife},"lands_played":0,"mana_pool":{{}},"hand_count":2,"library_count":20,"hand":[],"battlefield":[{obf}],"graveyard":[],"exile":[]}}],"stack":[{stk}],"known":[]}},"candidates":[{cs}]}}}}"#,
    );
    parse_choose(&parse(s.as_bytes()).unwrap())
}

fn prio(pool: &str, hand: &str, bf: &str, cs: &str) -> Choose {
    req(
        (r#"{"kind":"priority"}"#, "precombat_main", "p0"),
        (pool, hand, bf, ""),
        (20, "", cs),
    )
}

fn perm(id: &str, name: &str, ty: &str, tok: bool) -> String {
    format!(
        r#"{{"object_id":"{id}","card_name":"{name}","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":[{ty}],"mana_value":0}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0,"is_token":{tok}}}}}"#,
    )
}

struct FixedWire(u64);
impl Decider for FixedWire {
    fn decide(&mut self, _: &mut StagedState, _: &Choose) -> Option<usize> {
        Some(0)
    }
    fn decide_mapped(
        &mut self,
        _: &mut StagedState,
        _: &Choose,
        c: &CandidateMap,
    ) -> Option<usize> {
        c.to_code(self.0)
    }
}

#[test]
fn upstream_manual_mana_bridge_pre_x_and_pass_dorks() {
    let Some(cat) = real_cat() else { return };
    let start = gs(
        "Priest of Titania|Nyxborn Hydra|Overgrown Battlement|Wall of Roots|Saruli Caretaker|Lotus Petal|Writhing Chrysalis|Cast Down|Lightning Bolt|Forest|Swamp",
        "Lightning Bolt|Mountain",
    );
    let run = |manual: bool, fixed: u64, r: &Choose| -> u64 {
        let cfg = ShadowConfig {
            seed: 7,
            manual_mana_bridge: manual,
            ..ShadowConfig::default()
        };
        let mut p = ShadowPolicy::new(cfg, cat.clone(), FixedWire(fixed));
        p.game_start(&start);
        p.choose(r)
    };
    let f1 = perm("f1", "Forest", r#""land""#, false);
    // 1. Pre-tap Priest of Titania before Nyxborn Hydra (cast_spell & pass), toggleable via config.
    let bf_p = format!(
        r#"{{"object_id":"pr","card_name":"Priest of Titania","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["creature"],"subtypes":["elf","druid"],"colors":["green"],"mana_value":2,"power":1,"toughness":1}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}},{f1}"#,
    );
    let h_hy = r#"{"object_id":"hy","card_name":"Nyxborn Hydra","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["enchantment","creature"],"colors":["green"],"mana_cost":"{X}{G}","mana_value":1}}"#;
    let c_hy = r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":1,"semantic":{"kind":"cast_spell","source":{"object_id":"hy"}}},{"candidate_id":2,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"G","source":{"object_id":"pr"}}}"#;
    let r_hy = prio(r#"{"G":1}"#, h_hy, &bf_p, c_hy);
    assert_eq!(
        [
            run(true, 1, &r_hy),
            run(false, 1, &r_hy),
            run(true, 0, &r_hy),
            run(false, 0, &r_hy)
        ],
        [2, 1, 2, 0]
    );
    // 2. Eldrazi Spawn: pump Chrysalis in main, save vs opp Bolt on stack, accelerate into MV 4.
    let sp = perm("sp", "Eldrazi Spawn Token", r#""creature""#, true);
    let bf_sc = format!(
        "{sp},{}",
        perm("ch", "Writhing Chrysalis", r#""creature""#, false)
    );
    let c_sp = r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":4,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"C","source":{"object_id":"sp"}}}"#;
    let r_pump = prio("{}", "", &bf_sc, c_sp);
    assert_eq!((run(true, 0, &r_pump), run(false, 0, &r_pump)), (4, 0));
    let r_save = req(
        (r#"{"kind":"priority"}"#, "combat_damage", "p1"),
        ("{}", "", &bf_sc, ""),
        (
            20,
            r#"{"object_id":"bs","card_name":"Lightning Bolt","owner_seat":"p1","controller_seat":"p1","stack_kind":"spell"}"#,
            c_sp,
        ),
    );
    assert_eq!(run(true, 0, &r_save), 4);
    let bf_ac = format!(
        "{sp},{f1},{},{}",
        perm("l2", "Forest", r#""land""#, false),
        perm("l3", "Forest", r#""land""#, false)
    );
    let h_ch = r#"{"object_id":"hc","card_name":"Writhing Chrysalis","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["creature"],"colors":["red","green"],"mana_cost":"{2}{R}{G}","mana_value":4}}"#;
    assert_eq!(run(true, 0, &prio("{}", h_ch, &bf_ac, c_sp)), 4);
    // 3. Overgrown Battlement (yield 2) > Wall of Roots (yield 1) on `pass`.
    let bf_w = format!(
        r#"{{"object_id":"ob","card_name":"Overgrown Battlement","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["creature"],"subtypes":["wall"],"keywords":["defender"],"mana_value":2,"power":0,"toughness":4}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}},{{"object_id":"wr","card_name":"Wall of Roots","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["creature"],"subtypes":["plant","wall"],"keywords":["defender"],"mana_value":2,"power":0,"toughness":5}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0}}}},{f1}"#,
    );
    let c_w = r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":5,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"G","source":{"object_id":"ob"}}},{"candidate_id":6,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"G","source":{"object_id":"wr"}}}"#;
    assert_eq!(run(true, 0, &prio("{}", h_ch, &bf_w, c_w)), 5);
    // 4. Saruli Caretaker beats Lotus Petal and picks needed `{B}` pip for Cast Down; Petal alone picks `{B}`.
    let bf_s = format!(
        "{},{},{f1}",
        perm("sc", "Saruli Caretaker", r#""creature""#, false),
        perm("lp", "Lotus Petal", r#""artifact""#, false)
    );
    let h_cd = r#"{"object_id":"cd","card_name":"Cast Down","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["instant"],"colors":["black"],"mana_cost":"{1}{B}","mana_value":2}}"#;
    let c_s = r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":10,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"G","source":{"object_id":"sc"}}},{"candidate_id":11,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"B","source":{"object_id":"sc"}}},{"candidate_id":12,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"B","source":{"object_id":"lp"}}}"#;
    assert_eq!(run(true, 0, &prio("{}", h_cd, &bf_s, c_s)), 11);
    let c_lp = r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":12,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"B","source":{"object_id":"lp"}}},{"candidate_id":13,"semantic":{"kind":"activate_mana_ability","ability_index":0,"mana_choice":"G","source":{"object_id":"lp"}}}"#;
    assert_eq!(run(true, 0, &prio("{}", h_cd, &bf_s, c_lp)), 12);
}

#[test]
fn upstream_stack_abilities_staging_and_top_first_order() {
    let Some(cat) = real_cat() else { return };
    let sess = cat.build_session(
        &gs(
            "Makeshift Munitions|Blood Fountain|Lembas|Lightning Bolt|Mountain",
            "Mountain",
        ),
        53,
    );
    let bf = format!(
        "{},{}",
        perm("mm_bf", "Makeshift Munitions", r#""enchantment""#, false),
        perm("bf_perm", "Blood Fountain", r#""artifact""#, false)
    );
    let stk = [
        r#"{"object_id":"st_mm","card_name":"Makeshift Munitions","owner_seat":"p0","controller_seat":"p0","stack_kind":"activated_ability","source":{"object_id":"mm_bf"}}"#,
        r#"{"object_id":"st_bf","card_name":"Blood Fountain","owner_seat":"p0","controller_seat":"p0","stack_kind":"activated_ability","source":{"object_id":"bf_perm"}}"#,
        r#"{"object_id":"st_lb","card_name":"Lembas","owner_seat":"p0","controller_seat":"p0","stack_kind":"triggered_ability","source":null}"#,
        r#"{"object_id":"st_bt","card_name":"Lightning Bolt","owner_seat":"p1","controller_seat":"p1","stack_kind":"spell","source":null}"#,
    ].join(",");
    let r = req(
        (r#"{"kind":"priority"}"#, "precombat_main", "p0"),
        ("{}", "", &bf, ""),
        (20, &stk, r#"{"candidate_id":0,"semantic":{"kind":"pass"}}"#),
    );
    let mut st = stage::stage_observation(&sess, &r, 42).unwrap();
    let objs = ["st_mm", "st_bf", "st_lb", "st_bt"].map(|k| st.v2_to_obj[k]);
    let bf_cards =
        ["mm_bf", "bf_perm"].map(|k| st.buf.0.slots[usize::from(st.v2_to_obj[k].slot)].card);
    let bolt_card = st.buf.0.slots[usize::from(objs[3].slot)].card;
    {
        let reg = st.buf.0.regions();
        assert_eq!(
            zone::segment(reg.order, reg.zones, reg.index, zone::stack(n4::N)),
            &objs.map(|o| o.slot)
        );
        for o in &objs[..3] {
            assert_eq!(
                reg.slots[usize::from(o.slot)].card,
                0,
                "stack abilities match PushAbility card=0"
            );
        }
        assert_ne!(bolt_card, 0);
        assert_eq!(
            reg.slots[usize::from(objs[2].slot)].stack_source,
            SOURCELESS
        );
        assert_eq!(reg.slots[usize::from(objs[3].slot)].stack_source, 0);
    }
    let cv = st.buf.1.view();
    let v = SeatView::new(Board::new(&mut st.buf.0, Some(cv)), 0);
    let at = |pl, c| {
        v.objects()
            .find(|o| o.place == pl && o.card == c)
            .unwrap()
            .at
    };
    let ats: [u16; 4] = v
        .objects()
        .filter(|o| o.place == Place::Stack)
        .map(|o| o.at)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(
        ats.map(|a| v.stack_index(a)),
        [Some(0), Some(1), Some(2), Some(3)]
    );
    let ex = ats.map(|a| v.object_extra(a).unwrap());
    assert_eq!(
        ex.map(|e| e.stack_kind),
        [
            StackKind::Activated,
            StackKind::Activated,
            StackKind::Triggered,
            StackKind::Spell
        ]
    );
    assert_eq!(
        (ex[0].stack_source, ex[1].stack_source),
        (
            Some(at(Place::Battlefield, bf_cards[0])),
            Some(at(Place::Battlefield, bf_cards[1]))
        )
    );
    assert!(ex.iter().all(|e| e.stack_ability != 0));
}

#[test]
fn upstream_undercity_forge_trap_and_stack_top_choice_eval() {
    let Some(cat) = real_cat() else { return };
    let sess = cat.build_session(
        &gs(
            "Avenging Hunter|Elvish Mystic|Toxin Analysis|Lightning Bolt|Forest",
            "Writhing Chrysalis|Lightning Bolt|Mountain",
        ),
        61,
    );
    let spec = gx_search::eval::Spec::DEFAULT;
    let own = r#"{"object_id":"own_c","card_name":"Elvish Mystic","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["creature"],"subtypes":["elf","druid"],"colors":["green"],"mana_value":1,"power":1,"toughness":1},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    let opp = r#"{"object_id":"opp_c","card_name":"Writhing Chrysalis","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["creature"],"colors":["red","green"],"mana_value":4,"power":4,"toughness":5},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    let ctx = r#"{"kind":"choice","purpose":null,"text":null,"source":{"object_id":"st_ah","card_name":"Avenging Hunter","owner_seat":"p0","controller_seat":"p0","zone":"stack"}}"#;
    let stk = r#"{"object_id":"st_ah","card_name":"Avenging Hunter","owner_seat":"p0","controller_seat":"p0","stack_kind":"triggered_ability","source":null}"#;
    let r_forge = req(
        (ctx, "precombat_main", "p0"),
        ("{}", "", own, opp),
        (
            20,
            stk,
            r#"{"candidate_id":10,"semantic":{"kind":"choose_target","source":{"object_id":"st_ah"},"target":{"object":{"object_id":"own_c"}}}},{"candidate_id":11,"semantic":{"kind":"choose_target","source":{"object_id":"st_ah"},"target":{"object":{"object_id":"opp_c"}}}}"#,
        ),
    );
    let r_trap = req(
        (ctx, "precombat_main", "p0"),
        ("{}", "", own, opp),
        (
            5,
            stk,
            r#"{"candidate_id":20,"semantic":{"kind":"choose_target","source":{"object_id":"st_ah"},"target":{"player":"p0"}}},{"candidate_id":21,"semantic":{"kind":"choose_target","source":{"object_id":"st_ah"},"target":{"player":"p1"}}}"#,
        ),
    );
    let r_top = req(
        (
            r#"{"kind":"choice","purpose":null,"text":null}"#,
            "precombat_main",
            "p0",
        ),
        ("{}", "", own, opp),
        (
            20,
            r#"{"object_id":"st_b","card_name":"Lightning Bolt","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell"},{"object_id":"st_t","card_name":"Toxin Analysis","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell"}"#,
            r#"{"candidate_id":30,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"own_c"}}}},{"candidate_id":31,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"opp_c"}}}}"#,
        ),
    );
    assert_eq!(
        evaluate_choice(&sess, &r_forge, 42, (&spec, false)),
        Some(10)
    );
    assert_eq!(
        evaluate_choice(&sess, &r_trap, 42, (&spec, false)),
        Some(21)
    );
    assert_eq!(evaluate_choice(&sess, &r_top, 42, (&spec, false)), Some(31));
}

#[test]
fn upstream_of_one_mind_and_stubbed_token_subtypes() {
    let Some(cat) = real_cat() else { return };
    let sess = cat.build_session(
        &gs(
            "Of One Mind|Humbling Elder|Moon-Circuit Hacker|Faerie Seer|Island",
            "Faerie Seer|Island",
        ),
        67,
    );
    let hand = r#"{"object_id":"oom","card_name":"Of One Mind","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["sorcery"],"mana_value":3}}"#;
    let cs = r#"{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":1,"semantic":{"kind":"cast_spell","source":{"object_id":"oom"}}}"#;
    let maps = |bf: &str| {
        let r = prio("{}", hand, bf, cs);
        let st = stage::stage_observation(&sess, &r, 42).unwrap();
        CandidateMap::build(&st, &r).to_code(1).is_some()
    };
    let (isl, he, fs, mch) = (
        perm("isl", "Island", r#""land""#, false),
        perm("he", "Humbling Elder", r#""creature""#, false),
        perm("fs", "Faerie Seer", r#""creature""#, false),
        perm(
            "mch",
            "Moon-Circuit Hacker",
            r#""creature","enchantment""#,
            false,
        ),
    );
    let tok_h = r#"{"object_id":"th","card_name":"Soldier Token","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":true,"characteristics":{"types":["creature"],"subtypes":["human","soldier"],"colors":["white"],"mana_value":0,"power":1,"toughness":1},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    let tok_b = r#"{"object_id":"tb","card_name":"Bird Token","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","token":true,"characteristics":{"types":["creature"],"subtypes":["bird"],"colors":["blue"],"mana_value":0,"power":1,"toughness":1},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}"#;
    assert!(maps(&format!("{isl},{he},{fs}")));
    assert!(maps(&format!("{isl},{fs},{tok_h}")));
    assert!(maps(&format!("{isl},{he},{tok_b}")));
    assert!(!maps(&format!("{isl},{he},{mch}")));
}
