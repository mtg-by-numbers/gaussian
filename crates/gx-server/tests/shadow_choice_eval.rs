// card-data: none (hand-built cards)
//! Integration tests for `gx-server::shadow::choice_eval`: `choose_target`,
//! `choose_cost_target`, `select_object`, `finish_*_selection`, and `TestNoLeak`.

gx_alloc::install!();

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gx_bench::real::RealBook;
use gx_front::ir::{cost::ManaCost, filter::CardType};
use gx_front::{json::parse, lower::Lowered};
use gx_server::sbagent::msg::{Choose, parse_choose, parse_game_start};
use gx_server::sbagent::policy::Policy;
use gx_server::shadow::{
    LeafMode, SearchConfig, SearchDecider, ShadowCatalog, ShadowConfig, ShadowPolicy,
};

fn synth_net(tag: &str) -> PathBuf {
    let s = &gx_encode::rows::ROWS_2;
    let mut out = b"gxnet/2\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\x06\0".to_vec();
    let mut sec = |tag: &[u8; 4], pre: &[u8], t: &str, z: &[u8]| {
        let len = (pre.len() + 4 + t.len() + z.len()) as u32;
        out.extend([&tag[..], &[1, 0], &len.to_le_bytes(), pre].concat());
        if !t.is_empty() || !z.is_empty() {
            out.extend([&(t.len() as u32).to_le_bytes()[..], t.as_bytes(), z].concat());
        }
    };
    sec(b"NAME", &[], "ce", &[]);
    sec(b"ENC ", &[], s.name, &s.hash().to_le_bytes());
    sec(b"VOC ", &[], "", &[0; 8]);
    sec(b"ARCH", &[], "uniform", &[1, 0, 0, 0, 0, 0]);
    sec(b"HEAD", &[1, 0], "value", &[1, 2, 0, 1, 1]);
    out.extend([&b"LAYR"[..], &[1, 0, 2, 0, 0, 0, 0, 0]].concat());
    let data = out.len().div_ceil(64) * 64;
    out[12..16].copy_from_slice(&(data as u32).to_le_bytes());
    out.resize(data, 0);
    let dig = out[24..].iter().fold(0xcbf2_9ce4_8422_2325u64, |a, &x| {
        (a ^ u64::from(x)).wrapping_mul(0x100_0000_01b3)
    });
    out[16..24].copy_from_slice(&dig.to_le_bytes());
    let p = std::env::temp_dir().join(format!("gx_ce_{}_{tag}.gxnet", std::process::id()));
    std::fs::write(&p, &out).unwrap();
    p
}

fn policy(net: &Path, cs: bool) -> ShadowPolicy<SearchDecider> {
    let mk = |id: &str, t: CardType, g: u8, pt| {
        let mut l = Lowered {
            oracle_id: id.into(),
            ..Default::default()
        };
        (l.card.types, l.card.pt) = (vec![t], pt);
        let mc = ManaCost {
            generic: g,
            ..Default::default()
        };
        l.card.cost = (g > 0).then_some(mc);
        l
    };
    let rs = [
        mk("g", CardType::Land, 0, None),
        mk("s", CardType::Creature, 1, Some((2, 2))),
        mk("b", CardType::Creature, 4, Some((4, 4))),
    ];
    let book = RealBook::of(&rs.iter().collect::<Vec<_>>()).unwrap();
    let ns = ["Grove", "Sprite", "Giant"].map(Into::into).to_vec();
    let cat = ShadowCatalog::custom(Arc::new(book), ns);
    let mut cfg = SearchConfig::default();
    (cfg.sims, cfg.decision_ms, cfg.min_sims, cfg.choice_search) = (8, 0, 2, cs);
    (cfg.leaf_mode, cfg.net_path) = (Some(LeafMode::Mix), Some(net.into()));
    let mut p = ShadowPolicy::new_search(ShadowConfig::default(), cat, cfg).unwrap();
    p.game_start(&parse_game_start(&parse(br#"{"game_id":"ce","seat":"p0","agent_seed":11,"own_deck":{"deck_id":"d0","name":"D0","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":10},{"name":"Giant","count":10}]},"opponent_deck":{"deck_id":"d1","name":"D1","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":10},{"name":"Giant","count":10}]}}"#).unwrap()));
    p
}

fn perm(id: &str, nm: &str, s: &str, pt: Option<(i32, i32)>, mv: u32) -> String {
    let ty = ["land", "creature"][usize::from(pt.is_some())];
    let tok = pt.is_some() && mv == 0;
    let ps = pt.map_or(String::new(), |(p, t)| {
        format!(r#","power":{p},"toughness":{t}"#)
    });
    format!(
        r#"{{"object_id":"{id}","card_name":"{nm}","owner_seat":"{s}","controller_seat":"{s}","zone":"battlefield","characteristics":{{"types":["{ty}"],"mana_value":{mv}{ps}}},"permanent":{{"tapped":false,"summoning_sick":false,"damage":0,"is_token":{tok}}}}}"#
    )
}

fn req(text: &str, life: i32, my: (&str, &str), opp: (&str, &str), cs: &str) -> Choose {
    req_f(
        text,
        (20, life, 30),
        [my.0, my.1, "", opp.0, opp.1, ""],
        "",
        cs,
    )
}

fn req_f(t: &str, (ml, ol, lib): (i32, i32, u32), p: [&str; 6], st: &str, cs: &str) -> Choose {
    let raw = format!(
        r#"{{"game_id":"ce","decision":{{"acting_seat":"p0","seat_step":5,"context":{{"kind":"choice","text":"{t}"}},"observation":{{"viewer":"p0","turn":4,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":{ml},"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":{lib},"hand":[{}],"battlefield":[{}],"graveyard":[{}],"exile":[]}},{{"seat":"p1","life":{ol},"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":30,"hand":[{}],"battlefield":[{}],"graveyard":[{}],"exile":[]}}],"stack":[{st}],"known":[]}},"candidates":[{cs}]}}}}"#,
        p[0], p[1], p[2], p[3], p[4], p[5]
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

#[test]
fn shadow_choice_eval_target_sacrifice_finish_and_discard_no_leak() {
    let net = synth_net("a");
    let mut pol = policy(&net, true);
    let my = perm("b1", "Sprite", "p0", Some((2, 2)), 1);
    let opp = perm("o1", "Sprite", "p1", Some((2, 2)), 1);
    let cs = r#"{"candidate_id":10,"semantic":{"kind":"choose_target","target":{"player":"p0"}}},{"candidate_id":11,"semantic":{"kind":"choose_target","target":{"player":"p1"}}},{"candidate_id":12,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"b1"}}}},{"candidate_id":13,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"o1"}}}}"#;
    let r1 = req("deals 3 damage", 3, ("", &my), ("", &opp), cs);
    let r2 = req("deals 3 damage", 20, ("", &my), ("", &opp), cs);
    let sc = r#"{"candidate_id":10,"semantic":{"kind":"choose_target","target":{"player":"p0"}}},{"candidate_id":12,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"b1"}}}},{"candidate_id":14,"semantic":{"kind":"finish_target_selection"}}"#;
    let r3 = req("deals 3 damage", 20, ("", &my), ("", ""), sc);
    let p123 = (pol.choose(&r1), pol.choose(&r2), pol.choose(&r3));
    assert_eq!(p123, (11, 13, 14));
    let g1 = perm("g1", "Giant", "p0", Some((4, 4)), 4);
    let t1 = perm("t1", "Wisp", "p0", Some((1, 1)), 0);
    let bf = format!("{g1},{t1}");
    let scs = r#"{"candidate_id":20,"semantic":{"kind":"choose_cost_target","cost_kind":"sacrifice","object":{"object_id":"g1"}}},{"candidate_id":21,"semantic":{"kind":"choose_cost_target","cost_kind":"sacrifice","object":{"object_id":"t1"}}}"#;
    let rs = req("sacrifice a creature", 20, ("", &bf), ("", ""), scs);
    assert_eq!(pol.choose(&rs), 21);
    let mut off = policy(&net, false);
    assert_eq!((off.choose(&rs), off.stats().choice_eval_ok), (21, 0));
    assert_eq!(off.stats().fallback_reasons["choice:choose_cost_target"], 1);
    let fcs = r#"{"candidate_id":30,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"b1"}}}},{"candidate_id":31,"semantic":{"kind":"finish_target_selection"}}"#;
    let rf = req("destroy target creature", 20, ("", &my), ("", ""), fcs);
    let (f_id, f_ok, f_fb) = (
        pol.choose(&rf),
        pol.stats().choice_eval_ok,
        pol.stats().fallbacks,
    );
    assert_eq!((f_id, f_ok, f_fb), (31, 5, 0));
    let mk_l = |i| perm(&format!("l{i}"), "Grove", "p0", None, 0);
    let lbf = [1, 2, 3, 4].map(mk_l).join(",");
    let mh = r#"{"object_id":"h1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["land"],"mana_value":0}},{"object_id":"h2","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["creature"],"mana_value":1,"power":2,"toughness":2}}"#;
    let oa = r#"{"object_id":"oh1","card_name":"Grove","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["land"],"mana_value":0}},{"object_id":"oh2","card_name":"Grove","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}"#;
    let ob = r#"{"object_id":"oh1","card_name":"Giant","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["creature"],"mana_value":4,"power":4,"toughness":4}},{"object_id":"oh2","card_name":"Giant","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["creature"],"mana_value":4,"power":4,"toughness":4}}"#;
    let dcs = r#"{"candidate_id":40,"semantic":{"kind":"select_object","purpose":"discard","object":{"object_id":"h1"}}},{"candidate_id":41,"semantic":{"kind":"select_object","purpose":"discard","object":{"object_id":"h2"}}}"#;
    let (mut pa, mut pb) = (policy(&net, true), policy(&net, true));
    let a = pa.choose(&req("discard a card", 20, (mh, &lbf), (oa, ""), dcs));
    let b = pb.choose(&req("discard a card", 20, (mh, &lbf), (ob, ""), dcs));
    assert_eq!((a, b, pa.stats().choice_eval_ok), (40, 40, 1));
    let _ = std::fs::remove_file(net);
}

const PCS: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_target","target":{"player":"p0"}}},{"candidate_id":2,"semantic":{"kind":"choose_target","target":{"player":"p1"}}}"#;
const OCS: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"b1"}}}},{"candidate_id":2,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"o1"}}}}"#;
const SCS: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"s0"}}}},{"candidate_id":2,"semantic":{"kind":"choose_target","target":{"object":{"object_id":"s1"}}}}"#;
const TAP: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_cost_target","cost_kind":"tap","object":{"object_id":"g1"}}},{"candidate_id":2,"semantic":{"kind":"choose_cost_target","cost_kind":"tap","object":{"object_id":"b1"}}}"#;
const KP: &str = r#"{"candidate_id":1,"semantic":{"kind":"select_object","purpose":"legend_keep","object":{"object_id":"g1"}}},{"candidate_id":2,"semantic":{"kind":"select_object","purpose":"legend_keep","object":{"object_id":"b1"}}}"#;
const LIB: &str = r#"{"candidate_id":1,"semantic":{"kind":"select_object","card":{"object_id":"x1","card_name":"Grove"}}},{"candidate_id":2,"semantic":{"kind":"select_object","card":{"object_id":"x2","card_name":"Giant"}}}"#;
const ARR: &str = r#"{"candidate_id":1,"semantic":{"kind":"arrange_card","destination":"top","card":{"characteristics":{"types":["land"]}}}},{"candidate_id":2,"semantic":{"kind":"arrange_card","destination":"bottom","card":{"characteristics":{"types":["land"]}}}}"#;
const SRV: &str = r#"{"candidate_id":1,"semantic":{"kind":"arrange_card","destination":"top","card":{"characteristics":{"keywords":["flashback"]}}}},{"candidate_id":2,"semantic":{"kind":"arrange_card","destination":"graveyard","card":{"characteristics":{"keywords":["flashback"]}}}}"#;
const COL: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_color","color":"W"}},{"candidate_id":2,"semantic":{"kind":"choose_color","color":"R"}},{"candidate_id":3,"semantic":{"kind":"choose_color","color":"G"}}"#;
const MD: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_spell_mode","text":"Destroy target artifact."}},{"candidate_id":2,"semantic":{"kind":"choose_spell_mode","text":"Draw a card."}}"#;
const OPT: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_option","text":"Sacrifice a permanent."}},{"candidate_id":2,"semantic":{"kind":"finish_selection"}}"#;
const PAY: &str = r#"{"candidate_id":1,"semantic":{"kind":"optional_cost","pay":false}},{"candidate_id":2,"semantic":{"kind":"optional_cost","pay":true}}"#;
const BC: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_boolean","value":false}},{"candidate_id":2,"semantic":{"kind":"choose_boolean","value":true}}"#;
const OC: &str = r#"{"candidate_id":1,"semantic":{"kind":"optional_cast","cast_it":false}},{"candidate_id":2,"semantic":{"kind":"optional_cast","cast_it":true}}"#;
const CO: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_cost_option","text":"Sacrifice a creature"}},{"candidate_id":2,"semantic":{"kind":"choose_cost_option","text":"Pay mana"}}"#;
const CM: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_cast_method","method":"evoke"}},{"candidate_id":2,"semantic":{"kind":"choose_cast_method","method":"normal"}}"#;
const NM: &str = r#"{"candidate_id":1,"semantic":{"kind":"choose_number","value":0}},{"candidate_id":2,"semantic":{"kind":"choose_number","value":2}},{"candidate_id":3,"semantic":{"kind":"choose_number","value":4}}"#;
const GY: &str = r#"{"object_id":"gy1","card_name":"Giant","owner_seat":"p1","controller_seat":"p1","zone":"graveyard","characteristics":{"types":["creature"],"mana_value":4,"power":4,"toughness":4}}"#;
const STK: &str = r#"{"object_id":"s0","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","stack_kind":"spell","characteristics":{"mana_value":1}},{"object_id":"s1","card_name":"Giant","owner_seat":"p1","controller_seat":"p1","stack_kind":"spell","characteristics":{"mana_value":4}}"#;
const HR: &str = r#"{"object_id":"h1","card_name":"Spark","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["instant"],"mana_cost":"{R}{R}","mana_value":2}}"#;
const OG: &str = r#"{"object_id":"og","card_name":"Giant","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["creature"],"colors":["G"],"mana_value":4,"power":4,"toughness":4},"permanent":{"tapped":false}}"#;
const OA: &str = r#"{"object_id":"oa","card_name":"Relic","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["artifact"],"mana_value":4},"permanent":{"tapped":false}}"#;
#[test]
fn shadow_choice_eval_all_kinds_and_no_leak() {
    let net = synth_net("b");
    let mut pol = policy(&net, true);
    let my = perm("b1", "Sprite", "p0", Some((2, 2)), 1);
    let opp = perm("o1", "Sprite", "p1", Some((2, 2)), 1);
    let g1 = perm("g1", "Giant", "p0", Some((4, 4)), 4);
    let l1 = perm("l1", "Grove", "p0", None, 0);
    let l = |i| perm(&format!("l{i}"), "Grove", "p0", None, 0);
    let l4 = [1, 2, 3, 4].map(l).join(",");
    let bf2 = format!("{g1},{my}");
    let (tb, to) = (my.replace("false", "true"), opp.replace("false", "true"));
    let ind = opp.replace("creature\"]", r#"creature"],"keywords":["indestructible"]"#);
    let ps = ["", &my, "", "", &opp, GY];
    let mut f = |tx, l, p, st, cs, w| assert_eq!(pol.choose(&req_f(tx, l, p, st, cs)), w);
    f("Target player discards.", (20, 20, 30), ps, "", PCS, 2);
    f("Target player sacrifices.", (20, 20, 30), ps, "", PCS, 2);
    f("Target player draws 2.", (20, 20, 30), ps, "", PCS, 1);
    f("Exile target player's gy.", (20, 20, 30), ps, "", PCS, 2);
    f("", (20, 20, 30), [""; 6], STK, SCS, 2);
    f("deals 3 damage", (0, 20, 30), ps, "", OCS, 2);
    f("Pay 2 life to draw.", (2, 20, 30), [""; 6], "", PAY, 1);
    f("You may draw a card.", (20, 20, 0), [""; 6], "", BC, 1);
    f("You may draw a card.", (20, 20, 1), [""; 6], "", BC, 2);
    f("Pay X life, draw X.", (3, 20, 30), [""; 6], "", NM, 2);
    let mut ok =
        |tx, m: (&str, &str), o, cs, w| assert_eq!(pol.choose(&req(tx, 20, m, ("", o), cs)), w);
    ok("Exile target. Gain 2 life.", ("", &my), &opp, OCS, 2);
    ok("Target gets +2/+2 and lifelink.", ("", &my), &opp, OCS, 1);
    ok("Select target creature", ("", &my), &opp, OCS, 2);
    ok("Untap target creature.", ("", &tb), &to, OCS, 1);
    ok("Target creature gets -2/-2.", ("", &my), &ind, OCS, 2);
    ok("Tap an untapped creature.", ("", &bf2), "", TAP, 2);
    ok("Keep one legendary permanent.", ("", &bf2), "", KP, 1);
    ok("Put one into your hand.", ("", &l4), "", LIB, 2);
    ok("Scry 1.", ("", &l4), "", ARR, 2);
    ok("Surveil 1.", ("", &l1), "", SRV, 2);
    ok("Choose a color.", (HR, ""), "", COL, 2);
    ok("Protection from chosen color.", (HR, ""), OG, COL, 3);
    ok("Choose one.", ("", ""), OA, MD, 1);
    ok("Choose an option.", ("", &g1), "", OPT, 2);
    ok("Pay 2 life to draw a card.", ("", ""), "", PAY, 2);
    ok("You may cast Sprite.", ("", ""), "", OC, 2);
    ok("Choose cost.", ("", &g1), "", CO, 2);
    ok("Choose cast method.", ("", ""), "", CM, 2);
    ok("Deal X damage.", ("", ""), "", NM, 3);
    let mut off = policy(&net, false);
    let r = req("Scry 1.", 20, ("", &l4), ("", ""), ARR);
    assert_eq!((off.choose(&r), off.stats().choice_eval_ok), (2, 0));
    let ha = r#"{"object_id":"oh1","card_name":"Grove","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}"#;
    let hb = r#"{"object_id":"oh1","card_name":"Giant","owner_seat":"p1","controller_seat":"p1","zone":"hand","characteristics":{"types":["creature"],"mana_value":4,"power":4,"toughness":4}}"#;
    let (mut pa, mut pb) = (policy(&net, true), policy(&net, true));
    let r1 = |h, cs| req("Choose a color.", 20, (HR, &l4), (h, ""), cs);
    assert_eq!(pa.choose(&r1(ha, COL)), pb.choose(&r1(hb, COL)));
    assert_eq!(pa.choose(&r1(ha, ARR)), pb.choose(&r1(hb, ARR)));
    let fb = pol.stats().fallbacks + pa.stats().fallbacks + pb.stats().fallbacks;
    assert_eq!(fb, 0);
    let _ = std::fs::remove_file(net);
}

#[test]
fn shadow_choice_eval_bug_regressions() {
    let net = synth_net("reg");
    let mut pol = policy(&net, true);
    let my = perm("b1", "Sprite", "p0", Some((2, 2)), 1);
    let opp = perm("o1", "Sprite", "p1", Some((2, 2)), 1);
    let og = perm("og1", "Giant", "p1", Some((4, 4)), 4);
    let mut f = |tx, l, p, cs, w| assert_eq!(pol.choose(&req_f(tx, l, p, "", cs)), w);

    // Prevent damage targets own creature / self; unpreventable damage still hits opponent.
    let ps = ["", &my, "", "", &opp, ""];
    f(
        "Prevent the next 3 damage that would be dealt to target creature.",
        (20, 20, 30),
        ps,
        OCS,
        1,
    );
    f(
        "Prevent the next 3 damage that would be dealt to target player.",
        (20, 3, 30),
        ps,
        PCS,
        1,
    );
    f(
        "Damage can't be prevented this turn. Deals 3 damage to target player.",
        (20, 3, 30),
        ps,
        PCS,
        2,
    );

    // Destroy/Exile target token must not create a token for self; Create a token still does.
    let md_dt = r#"{"candidate_id":1,"semantic":{"kind":"choose_spell_mode","text":"Destroy target token."}},{"candidate_id":2,"semantic":{"kind":"choose_spell_mode","text":"Draw a card."}}"#;
    let md_et = r#"{"candidate_id":1,"semantic":{"kind":"choose_spell_mode","text":"Exile target token."}},{"candidate_id":2,"semantic":{"kind":"choose_spell_mode","text":"Draw a card."}}"#;
    let md_ct = r#"{"candidate_id":1,"semantic":{"kind":"choose_spell_mode","text":"Destroy target artifact."}},{"candidate_id":2,"semantic":{"kind":"choose_spell_mode","text":"Create a 1/1 white Soldier creature token."}}"#;
    f("Choose one.", (20, 20, 30), [""; 6], md_dt, 2);
    f("Choose one.", (20, 20, 30), [""; 6], md_et, 2);
    f("Choose one.", (20, 20, 30), [""; 6], md_ct, 2);

    // Creature-targeted damage (Thraben Charm mode 1) must not subtract opponent life.
    let tc_bite = r#"{"candidate_id":1,"semantic":{"kind":"choose_spell_mode","text":"Target creature you control deals damage equal to twice its power to target creature you don't control."}},{"candidate_id":2,"semantic":{"kind":"choose_spell_mode","text":"Draw a card."}}"#;
    let tc_cnt = r#"{"candidate_id":1,"semantic":{"kind":"choose_spell_mode","text":"Thraben Charm deals damage equal to twice the number of creatures you control to target creature."}},{"candidate_id":2,"semantic":{"kind":"choose_spell_mode","text":"Draw a card."}}"#;
    // Opponent at 2 life with no creatures: mode 1 does nothing, draw wins.
    f("Choose one.", (20, 2, 30), ["", &my, "", "", "", ""], tc_bite, 2);
    // We have 0 creatures, opponent at 2 life with a 2/2: mode 1 deals 0, draw wins.
    f("Choose one.", (20, 2, 30), ["", "", "", "", &opp, ""], tc_cnt, 2);
    // Our 2/2 deals 4 damage (twice power) to kill opponent's 4/4 Giant: mode 1 wins.
    f("Choose one.", (20, 20, 30), ["", &my, "", "", &og, ""], tc_bite, 1);

    // CR 104.3c deck-out boundary is n > lib (not n >= lib).
    f("Draw X cards.", (20, 20, 2), [""; 6], NM, 2);
    f("Draw X cards.", (20, 20, 0), [""; 6], NM, 1);
    f("Target player draws 2 cards.", (20, 20, 1), [""; 6], PCS, 2);
    f("Target player draws 2 cards.", (20, 20, 2), [""; 6], PCS, 1);

    // choose_number must not deal free opponent face damage for creature-only or prevent prompts.
    let pay_cr = "Pay X life to deal X damage to target creature.";
    let pay_prev = "Pay X life to prevent the next X damage.";
    assert_ne!(pol.choose(&req_f(pay_cr, (20, 2, 30), [""; 6], "", NM)), 3);
    assert_ne!(pol.choose(&req_f(pay_prev, (20, 2, 30), [""; 6], "", NM)), 3);

    assert_eq!(pol.stats().fallbacks, 0);
    let _ = std::fs::remove_file(net);
}
