//! Wire protocol integration tests for `gx-server::sbagent`.

gx_alloc::install!();

use std::io::Cursor;

use gx_front::json::{Value, parse};
use gx_server::json::Out;
use gx_server::sbagent::{Agent, AgentConfig, msg::*, policy::*};

fn run<P: Policy>(ag: &mut Agent<P>, lines: &[&str]) -> Vec<String> {
    let (inp, mut buf) = (lines.join("\n") + "\n", Vec::new());
    ag.serve_lines(Cursor::new(inp), &mut buf).unwrap();
    let s = String::from_utf8(buf).unwrap();
    s.lines().map(str::to_owned).collect()
}
fn j(s: &str) -> Value {
    parse(s.as_bytes()).unwrap()
}
fn at(l: &str, a: &str, b: &str) -> Value {
    j(l).get(a).unwrap().get(b).unwrap().clone()
}
fn ch(id: &str, gid: &str, st: u64, h: &str, cs: &str) -> String {
    format!(
        r#"{{"protocol":"spellbench/v2","request_id":"{id}","request_type":"choose","game_id":"{gid}","clock":{{"remaining_ms":60000,"max_decision_ms":2000}},"decision":{{"acting_seat":"p0","seat_step":{st},"group":{{"group_id":{st},"substep_index":0,"substep_count":1}},"context":{{"kind":"priority","purpose":null,"text":null}},"observation":{{"viewer":"p0","turn":1,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"poison":0,"lands_played_this_turn":0,"mana_pool":{{"W":0,"G":0}},"hand_count":2,"library_count":53,"hand":[{h}],"battlefield":[],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"poison":0,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":7,"library_count":53,"hand":null,"battlefield":[],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{cs}]}}}}"#
    )
}

#[test]
fn full_session_and_canonical_order() {
    let g = r#"{"object_id":"o-1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}"#;
    let h = format!("{g},{g}");
    let hello = r#"{"request_type":"hello","protocol":"spellbench/v2","request_id":"r-1","protocol_minor":0}"#;
    let start = r#"{"request_type":"game_start","protocol":"spellbench/v2","request_id":"r-2","game_id":"g-1","seat":"p0","format":"pauper-bo1","agent_seed":77,"own_deck":{"deck_id":"sha256:00","name":"Test","decklist":[{"name":"Grove","count":20},{"name":"Bear","count":20},{"name":"Bolt","count":20}]},"opponent_deck":null,"rules":{"opponent_decklist":"hidden","starting_seat":"p0"},"engine_profile":{"engine_defaults":{"mana_payment":"engine_autopay"}},"time_control":{"bank_ms":60000,"increment_ms":1000,"max_decision_ms":2000}}"#;
    let m = r#"{"candidate_id":0,"display_text":null,"semantic":{"mulligans_taken":0,"keep":false,"kind":"mulligan","hand_size":7}},{"candidate_id":1,"display_text":null,"semantic":{"mulligans_taken":0,"keep":true,"kind":"mulligan","hand_size":7}}"#;
    let l = r#"{"candidate_id":0,"display_text":null,"semantic":{"kind":"pass"}},{"candidate_id":1,"display_text":null,"semantic":{"source":{"object_id":"o-1"},"kind":"play_land","face":0}}"#;
    let s = r#"{"candidate_id":0,"display_text":null,"semantic":{"kind":"pass"}},{"candidate_id":2,"display_text":null,"semantic":{"source":{"object_id":"o-2"},"kind":"cast_spell","method":"normal"}}"#;
    let a = r#"{"candidate_id":0,"display_text":null,"semantic":{"defender":null,"kind":"declare_attack","attacker":{"object_id":"o-2"}}},{"candidate_id":1,"display_text":null,"semantic":{"defender":{"player":"p1"},"kind":"declare_attack","attacker":{"object_id":"o-2"}}}"#;
    let p = r#"{"candidate_id":0,"display_text":null,"semantic":{"kind":"pass"}}"#;
    let c0 = ch("r-3", "g-1", 0, &h, m);
    let c1 = ch("r-4", "g-1", 1, &h, l);
    let c2 = ch("r-5", "g-1", 2, "", s);
    let c3 = ch("r-6", "g-1", 3, "", a);
    let c4 = ch("r-7", "g-1", 4, "", p);
    let over = r#"{"request_type":"game_over","protocol":"spellbench/v2","request_id":"r-8","game_id":"g-1","terminal":{"outcome":"p0_win","classification":"natural","winner":"p0","reason":"p1_life_zero","seat_step_count":5}}"#;
    let cfg = AgentConfig {
        name: "bot".into(),
        version: "0.1".into(),
        ..Default::default()
    };
    let reqs = [hello, start, &c0, &c1, &c2, &c3, &c4, over];
    let r = run(&mut Agent::new(cfg, Heuristic::default()), &reqs);
    r.iter().for_each(|x| assert_eq!(x, &canonical_json(&j(x))));
    let ok0 = r#"{"bot":{"name":"bot","version":"0.1"},"extensions_accepted":[],"protocol":"spellbench/v2","request_id":"r-1","requires":{"extensions":[],"observation":[]},"response_type":"hello_ok"}"#;
    let ack =
        |id| format!(r#"{{"protocol":"spellbench/v2","request_id":"{id}","response_type":"ack"}}"#);
    assert_eq!(
        (&r[0], &r[1], &r[7]),
        (&ok0.to_owned(), &ack("r-2"), &ack("r-8"))
    );
    let pk = |i: usize| at(&r[i], "selection", "candidate_id").uint().unwrap();
    assert_eq!([pk(2), pk(3), pk(4), pk(5), pk(6)], [1, 1, 2, 1, 0]);
    assert!(r[2].contains(
        r#""semantic_echo":{"hand_size":7,"keep":true,"kind":"mulligan","mulligans_taken":0}"#
    ));
    let mut o = Out::new();
    write_canonical_value(&mut o, &j("{\"\\ufffd\":1,\"\u{1f600}\":2}"));
    assert_eq!(o.as_str(), "{\"😀\":2,\"\u{fffd}\":1}");
}

struct BadPolicy;
impl Policy for BadPolicy {
    fn choose(&mut self, _req: &Choose) -> u64 {
        999_999
    }
}

#[test]
fn errors_recovery_and_random_determinism() {
    let mut ag = Agent::new(AgentConfig::default(), BadPolicy);
    let pass = r#"{"candidate_id":5,"display_text":null,"semantic":{"kind":"pass"}}"#;
    let unk = ch("r-4", "g-unseen", 7, "", pass);
    let p1 = r#"{"protocol":"spellbench/v1","request_id":"r-2","request_type":"hello"}"#;
    let bh = r#"{"protocol":"spellbench/v2","request_id":"r-3","request_type":"hello","protocol_minor":"bad"}"#;
    let r = run(&mut ag, &["{not json", p1, bh, &unk]);
    r.iter().for_each(|x| assert_eq!(x, &canonical_json(&j(x))));
    let ec = |i: usize| at(&r[i], "error", "code").str().unwrap().to_owned();
    let exp = ["malformed_json", "protocol_mismatch", "malformed_request"];
    assert_eq!([ec(0), ec(1), ec(2)], exp);
    assert_eq!(at(&r[3], "selection", "candidate_id").uint(), Some(5));

    let start = r#"{"request_type":"game_start","protocol":"spellbench/v2","request_id":"s-1","game_id":"g-9","seat":"p0","format":"pauper-bo1","agent_seed":123456,"own_deck":{"deck_id":"sha256:00","name":"D","decklist":[]},"opponent_deck":null,"rules":{"opponent_decklist":"hidden","starting_seat":"p0"},"engine_profile":{},"time_control":{"bank_ms":1000,"increment_ms":0,"max_decision_ms":500}}"#;
    let cs = r#"{"candidate_id":0,"display_text":null,"semantic":{"kind":"pass"}},{"candidate_id":1,"display_text":null,"semantic":{"kind":"play_land","source":{"object_id":"o-1"},"face":0}},{"candidate_id":2,"display_text":null,"semantic":{"kind":"cast_spell","source":{"object_id":"o-2"},"method":"normal"}}"#;
    let ls: Vec<_> = (0..6)
        .map(|i| ch(&format!("c-{i}"), "g-9", i, "", cs))
        .collect();
    let mut refs = vec![start];
    refs.extend(ls.iter().map(String::as_str));
    let cfg = AgentConfig {
        echo: false,
        ..Default::default()
    };
    let a = run(&mut Agent::new(cfg.clone(), Random::new(42)), &refs);
    assert_eq!(a, run(&mut Agent::new(cfg.clone(), Random::new(42)), &refs));
    assert_ne!(a, run(&mut Agent::new(cfg, Random::new(99)), &refs));
    assert!(!a[1].contains("semantic_echo"));
}
