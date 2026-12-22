//! #2918: a pick the session names only by topic (`library`, `replacement`,
//! `state_based`) gets its own prompt, never "choose one"; a cast's `kick`,
//! `x` and `share` asks (CR 601.2b, 601.2d) read as what they answer.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::ask::{self, Cx};
use gx_web::board::Names;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {s}"))
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

fn opt(v: &Value, i: usize) -> &Value {
    v.get("options")
        .and_then(Value::arr)
        .and_then(|o| o.get(i))
        .unwrap_or_else(|| panic!("no option {i} in {v:?}"))
}

/// The reference message for decision line `line`, asked of seat 0 on turn 3.
fn asked(line: &str) -> Value {
    let defs = BTreeMap::new();
    let seats = vec!["You".to_owned(), "Seat 1".to_owned()];
    let cx = Cx {
        names: Names {
            defs: &defs,
            moves: &[],
        },
        seats: &seats,
        attackers: &[],
        pool: &[],
    };
    parse(&ask::pending(&parse(line), &cx, 1, 3).json)
}

fn choose(topic: &str, ask: &str, extra: &str, ns: &[i64]) -> String {
    let opts: Vec<String> = ns
        .iter()
        .enumerate()
        .map(|(i, n)| {
            format!(
                r#"{{"id": {}, "act": "choose", "n": {n}}}"#,
                1_879_048_192 + i
            )
        })
        .collect();
    format!(
        r#"{{"kind": "choose", "topic": "{topic}", "answerer": 0, "tag": 9 {ask} {extra},
            "options": [{}]}}"#,
        opts.join(",")
    )
}

#[test]
fn library_replacement_and_state_based_picks_have_their_own_prompt() {
    let mut seen = Vec::new();
    for topic in ["library", "replacement", "state_based"] {
        let v = asked(&choose(topic, "", "", &[0, 1]));
        assert_eq!(text(&v, "kind"), "choose");
        let prompt = text(&v, "prompt").to_owned();
        assert!(!prompt.contains("choose one"), "{topic}: {prompt:?}");
        assert!(!seen.contains(&prompt), "{topic} repeats {prompt:?}");
        seen.push(prompt);
    }
    assert!(seen[0].contains("library"), "{:?}", seen[0]);
    assert!(seen[1].contains("replacement"), "{:?}", seen[1]);
    assert!(seen[2].contains("state-based"), "{:?}", seen[2]);
}

#[test]
fn a_plain_choice_still_reads_choose_one() {
    let v = asked(&choose("plain", "", "", &[0, 1]));
    assert!(text(&v, "prompt").contains("choose one"));
}

#[test]
fn x_is_announced_and_each_option_reads_its_value() {
    let v = asked(&choose("announce", r#", "ask": "x""#, "", &[0, 1, 2]));
    assert!(text(&v, "prompt").contains("announce X"));
    assert_eq!(text(opt(&v, 2), "label"), "X = 2");
    assert_eq!(text(opt(&v, 2), "kind"), "x");
    assert_eq!(opt(&v, 2).get("amount").and_then(Value::int), Some(2));
}

#[test]
fn a_division_is_asked_and_each_option_reads_its_amount() {
    let v = asked(&choose("announce", r#", "ask": "share""#, "", &[0, 3]));
    assert!(text(&v, "prompt").contains("divide"));
    assert_eq!(text(opt(&v, 1), "label"), "3");
    assert_eq!(opt(&v, 1).get("amount").and_then(Value::int), Some(3));
}

#[test]
fn kicker_reads_its_cost_and_multikicker_its_count() {
    let one = asked(&choose(
        "announce",
        r#", "ask": "kick""#,
        r#", "cost": [0,0,0,0,1,0,0,1]"#,
        &[0, 1],
    ));
    assert!(text(&one, "prompt").contains("pay kicker?"));
    assert_eq!(text(opt(&one, 0), "label"), "Do not pay");
    assert!(text(opt(&one, 1), "label").starts_with("Pay kicker"));
    let many = asked(&choose(
        "announce",
        r#", "ask": "kick", "multi": true"#,
        r#", "cost": [0,0,0,0,1,0,0,0]"#,
        &[0, 1, 2],
    ));
    assert!(text(&many, "prompt").contains("multikicker"));
    assert!(
        text(opt(&many, 2), "label").ends_with("x 2"),
        "{:?}",
        text(opt(&many, 2), "label")
    );
}

/// The object that asks is the decision's `source`, by the id the board gives
/// it; a decision no object asks has none.
#[test]
fn a_decision_names_the_object_that_asks() {
    let src = r#", "source": {"o": 20, "own": 0, "ctl": 0, "st": 0}"#;
    let v = asked(&choose("target", src, "", &[0, 1]));
    assert_eq!(v.get("source").and_then(Value::int), Some(21));
    let v = asked(&choose("target", "", "", &[0, 1]));
    assert!(v.get("source").is_none());
}
