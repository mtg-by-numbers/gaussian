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

fn synth_net() -> PathBuf {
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
    let p = std::env::temp_dir().join(format!("gx_ce_{}.gxnet", std::process::id()));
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
    let raw = format!(
        r#"{{"game_id":"ce","decision":{{"acting_seat":"p0","seat_step":5,"context":{{"kind":"choice","text":"{text}"}},"observation":{{"viewer":"p0","turn":4,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":30,"hand":[{}],"battlefield":[{}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":{life},"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":2,"library_count":30,"hand":[{}],"battlefield":[{}],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{cs}]}}}}"#,
        my.0, my.1, opp.0, opp.1
    );
    parse_choose(&parse(raw.as_bytes()).unwrap())
}

#[test]
fn shadow_choice_eval_target_sacrifice_finish_and_discard_no_leak() {
    let net = synth_net();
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
