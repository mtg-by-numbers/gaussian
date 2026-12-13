//! The known-results runner (`gx_scenario::known`) over invented cases: each
//! verdict, the report's summary line, and the order of the report.

gx_alloc::install!();

use gx_scenario::known::{self, Verdict};

/// A case with an invented instant that takes 3 life from a seat.
fn case(id: &str, steps: &str, expect: &str) -> String {
    format!(
        r#"{{"id":"{id}","defs":{{"Stand-in Jab":"instant cost {{R}} target player does \"LOSE_LIFE r0, #3; RET\""}},
"setup":{{"p0":{{"hand":["Stand-in Jab"],"mana":"R"}},"p1":{{}}}},
"steps":[{steps}],"expect":[{expect}]}}"#
    )
    .replace('\n', "")
}

const CAST: &str = r#"{"op":"cast","seat":0,"card":"Stand-in Jab","targets":["p1"]},{"op":"resolve"}"#;

fn verdict(steps: &str, expect: &str) -> (Verdict, String) {
    let r = known::run_lines(&case("c", steps, expect), 1);
    (r[0].verdict, r[0].note.clone())
}

#[test]
fn a_case_the_engine_agrees_with_passes() {
    let e = r#"{"life":1,"is":17},{"zone":"Stand-in Jab","is":"graveyard"}"#;
    assert_eq!(verdict(CAST, e), (Verdict::Passed, String::new()));
}

#[test]
fn a_fact_the_engine_does_not_reach_is_different() {
    let (v, note) = verdict(CAST, r#"{"life":1,"is":18}"#);
    assert_eq!(v, Verdict::Different, "{note}");
}

#[test]
fn a_step_with_no_scenario_word_is_not_expressible() {
    let (v, note) = verdict(r#"{"op":"juggle","seat":0}"#, "");
    assert_eq!((v, note.as_str()), (Verdict::NotExpressible, "step `juggle` has no scenario word"));
}

#[test]
fn a_card_that_is_not_in_the_setup_is_not_expressible() {
    let (v, _) = verdict(r#"{"op":"cast","seat":0,"card":"Nobody"}"#, "");
    assert_eq!(v, Verdict::NotExpressible);
}

#[test]
fn a_case_that_is_not_json_is_not_expressible() {
    assert_eq!(known::run_lines("{not json", 1)[0].verdict, Verdict::NotExpressible);
}

#[test]
fn the_report_keeps_the_order_and_counts_supported_and_unsupported() {
    let src = [
        case("a", CAST, r#"{"life":1,"is":17}"#),
        case("b", CAST, r#"{"life":1,"is":18}"#),
        case("c", r#"{"op":"juggle"}"#, ""),
    ]
    .join("\n");
    let report = known::report(&known::run_lines(&src, 3));
    let lines: Vec<&str> = report.lines().collect();
    assert!(lines[0].starts_with(r#"{"id":"a","verdict":"passed""#), "{report}");
    assert!(lines[1].starts_with(r#"{"id":"b","verdict":"different""#), "{report}");
    assert!(lines[2].starts_with(r#"{"id":"c","verdict":"not-expressible""#), "{report}");
    assert_eq!(
        lines[3],
        "1 of 2 supported passed, 1 unsupported (1 different, 0 not compiled, 1 not expressible)"
    );
}

#[test]
fn a_card_the_release_does_not_have_is_not_compiled() {
    let src = r#"{"id":"n","cards":{"Stand-in Ghost":"00000000-0000-4000-8000-000000000000"},"setup":{"p0":{"hand":["Stand-in Ghost"]}},"steps":[],"expect":[{"life":0,"is":20}]}"#;
    let r = &known::run_lines(src, 1)[0];
    assert_eq!(r.verdict, Verdict::NotCompiled, "{}", r.note);
}
