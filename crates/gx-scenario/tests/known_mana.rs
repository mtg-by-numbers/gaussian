//! The known-results runner: mana a step gives, on a `cast`, an `activate` or a `mana` step of its
//! own (docs/compliance.md, "Known results").

gx_alloc::install!();

use gx_scenario::known::{self, Verdict};

/// p0 holds an invented instant that takes 3 life from a seat; its setup gives no mana.
fn run(steps: &str, expect: &str) -> known::Result {
    let src = format!(
        r#"{{"id":"m","defs":{{"Stand-in Jab":"instant cost {{R}} target player does \"LOSE_LIFE r0, #3; RET\""}},
"setup":{{"p0":{{"hand":["Stand-in Jab"]}},"p1":{{}}}},"steps":[{steps}],"expect":[{expect}]}}"#
    )
    .replace('\n', "");
    known::run_lines(&src, 1).remove(0)
}

const JAB: &str = r#"{"op":"cast","seat":0,"card":"Stand-in Jab","targets":["p1"]"#;
const LIFE_17: &str = r#"{"life":1,"is":17}"#;

#[test]
fn mana_on_a_cast_pays_it() {
    let r = run(&format!(r#"{JAB},"mana":"R"}},{{"op":"resolve"}}"#), LIFE_17);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
}

#[test]
fn mana_on_a_step_of_its_own_comes_before_the_cast() {
    let r = run(&format!(r#"{{"op":"mana","seat":0,"mana":"R"}},{JAB}}},{{"op":"resolve"}}"#), LIFE_17);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
}

#[test]
fn a_cast_with_no_mana_the_case_gives_is_not_paid() {
    let r = run(&format!(r#"{JAB}}},{{"op":"resolve"}}"#), LIFE_17);
    assert_eq!(r.verdict, Verdict::Different, "{}", r.note);
}

#[test]
fn mana_of_the_wrong_colour_does_not_pay() {
    let r = run(&format!(r#"{JAB},"mana":"G"}},{{"op":"resolve"}}"#), LIFE_17);
    assert_eq!(r.verdict, Verdict::Different, "{}", r.note);
}

#[test]
fn a_mana_word_that_is_no_colour_is_refused_by_name() {
    let r = run(&format!(r#"{JAB},"mana":"RX"}},{{"op":"resolve"}}"#), LIFE_17);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert!(r.note.contains("`X` is not a colour"), "{}", r.note);
    let r = run(r#"{"op":"mana","seat":0,"mana":7}"#, LIFE_17);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
}

#[test]
fn mana_on_a_step_that_takes_none_is_still_refused_by_name() {
    let r = run(r#"{"op":"pass","seat":0,"mana":"R"}"#, LIFE_17);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert!(r.note.contains("unknown key `mana`"), "{}", r.note);
}
