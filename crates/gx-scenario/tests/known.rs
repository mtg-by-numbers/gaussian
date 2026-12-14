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

// ---- a key the runner does not know refuses the case, by name

fn translate(src: &str) -> Result<String, String> {
    known::translate(&gx_front::json::parse(src.as_bytes()).expect("json"))
}

fn refused(src: &str) -> String {
    translate(src).expect_err("a refused case")
}

#[test]
fn an_unknown_key_refuses_the_case_and_names_it() {
    let bad = |at: &str, src: &str| assert_eq!(refused(src), format!("unknown key `zap` in {at}"));
    bad("the case", r#"{"id":"k","zap":1}"#);
    bad("the setup of p0", r#"{"id":"k","setup":{"p0":{"zap":[]}}}"#);
    bad("the setup", r#"{"id":"k","setup":{"zap":{}}}"#);
    bad("a `pass` step", r#"{"id":"k","steps":[{"op":"pass","seat":0,"zap":1}]}"#);
    bad("a `life` expectation", r#"{"id":"k","expect":[{"life":0,"is":20,"zap":1}]}"#);
    assert_eq!(
        refused(r#"{"id":"k","expect":[{"zap":0}]}"#),
        "unknown key `zap` in an expectation"
    );
}

// ---- the words

const DEFS: &str = r#""defs":{"Stand-in Bear":"creature 2/2","Stand-in Token":"creature 1/1"}"#;

fn run_one(body: &str) -> (Verdict, String) {
    let r = known::run_lines(&format!(r#"{{"id":"w",{DEFS},{body}}}"#), 1);
    (r[0].verdict, r[0].note.clone())
}

#[test]
fn tapped_counters_tokens_power_and_toughness_are_set_up_and_read() {
    let (v, note) = run_one(
        r#""setup":{"p0":{"battlefield":["Stand-in Bear"],"tokens":["Stand-in Token"],
"tapped":["Stand-in Bear"],"counters":{"Stand-in Bear":{"+1/+1":2}}}},"steps":[],
"expect":[{"tapped":"Stand-in Bear"},{"untapped":"Stand-in Token"},
{"counter":"Stand-in Bear","kind":"+1/+1","is":2},{"pt":"Stand-in Bear","is":[4,4]},
{"power":"Stand-in Token","is":1},{"toughness":"Stand-in Token","is":1}]"#
            .replace('\n', "")
            .as_str(),
    );
    assert_eq!((v, note.as_str()), (Verdict::Passed, ""));
    let (v, _) = run_one(r#""setup":{"p0":{"battlefield":["Stand-in Bear"]}},"expect":[{"pt":"Stand-in Bear","is":[3,3]}]"#);
    assert_eq!(v, Verdict::Different);
}

#[test]
fn damage_marked_on_a_creature_is_read() {
    let body = |n: u32| format!(r#""setup":{{"p0":{{"battlefield":["Stand-in Bear"]}}}},"expect":[{{"damage":"Stand-in Bear","is":{n}}}]"#);
    assert_eq!(run_one(&body(0)), (Verdict::Passed, String::new()));
    let (v, note) = run_one(&body(2));
    assert_eq!(v, Verdict::Different, "{note}");
    assert!(note.ends_with("engine has damage 0"), "{note}");
}

#[test]
fn a_count_reads_a_zone_and_a_third_seat_exists() {
    let body = r#""seats":3,"setup":{"p2":{"hand":["Stand-in Bear"],"life":7}},"steps":[],
"expect":[{"count":2,"zone":"hand","is":1},{"count":0,"zone":"hand","is":0},{"life":2,"is":7}]"#
        .replace('\n', "");
    assert_eq!(run_one(&body), (Verdict::Passed, String::new()));
    assert_eq!(refused(r#"{"id":"s","seats":9}"#), "`seats` is not 2 to 8");
    assert!(refused(r#"{"id":"s","steps":[{"op":"pass","seat":2}]}"#).contains("not a seat below 2"));
}

#[test]
fn tapped_or_counters_on_a_card_not_on_the_battlefield_are_refused() {
    let e = refused(r#"{"id":"t","setup":{"p0":{"hand":["Stand-in Bear"],"tapped":["Stand-in Bear"]}}}"#);
    assert!(e.contains("not on p0's battlefield"), "{e}");
}

#[test]
fn the_steps_say_play_block_pass_to_and_the_options_of_a_cast() {
    let t = translate(&format!(
        r#"{{"id":"s",{DEFS},"seats":3,"setup":{{"p0":{{"hand":["Stand-in Bear"]}},"p1":{{"battlefield":["Stand-in Bear"]}}}},
"steps":[{{"op":"play","seat":0,"card":"Stand-in Bear"}},
{{"op":"pass-to","seat":0,"active":1,"step":"begin-combat"}},
{{"op":"block","seat":2,"card":"Stand-in Bear#2","blocks":"Stand-in Bear"}},
{{"op":"cast","seat":0,"card":"Stand-in Bear","x":3,"kicks":[0,1],"modes":[1],"targets":["p2","Stand-in Bear"]}},
{{"op":"resolve"}}]}}"#
    ).replace('\n', ""))
    .unwrap();
    for line in [
        "p1 play @c0",
        "p1 pass-to p2 begin-combat",
        "p3 block @c1 @c0",
        "p1 cast @c0 x 3 kick 0 kick 1 mode 1 target p3 target @c0",
        "p3 pass",
    ] {
        assert!(t.lines().any(|l| l == line), "{line} in\n{t}");
    }
}

// ---- the repeated run: two reports compared

#[test]
fn a_case_that_went_from_passed_to_another_verdict_is_a_regression() {
    let line = |id: &str, v: &str| format!("{{\"id\":\"{id}\",\"verdict\":\"{v}\",\"note\":\"n\"}}\n");
    let last = [line("a", "passed"), line("b", "passed"), line("c", "different"), line("d", "passed"),
        "3 of 4 supported passed, 0 unsupported\n".into()].concat();
    let now = [line("a", "passed"), line("b", "different"), line("c", "passed"), line("e", "passed")].concat();
    let rs = known::regressions(&last, &now);
    let got: Vec<(&str, &str)> = rs.iter().map(|r| (r.id.as_str(), r.now.as_str())).collect();
    assert_eq!(got, [("b", "different"), ("d", "missing")]);
    assert!(known::render(&rs).starts_with("passed -> different: b n\n"));
    assert!(known::regressions(&now, &now).is_empty());
}

// ---- a count of cards by name, keywords, types and a card moved by the script (four seats)

const WORDS_DEFS: &str = r#""defs":{"Stand-in Flier":"creature 1/1 keywords flying","Stand-in Relic":"artifact","Stand-in Mourner":"creature 1/1 triggered dies this \"GAIN_LIFE ctx.controller, #3; RET\""}"#;

fn four(body: &str) -> (Verdict, String) {
    let r = known::run_lines(&format!(r#"{{"id":"w","seats":4,{WORDS_DEFS},{body}}}"#), 1);
    (r[0].verdict, r[0].note.clone())
}

#[test]
fn a_count_of_cards_by_name_is_read_per_seat_and_zone() {
    let body = |n: u32, seat: u32| {
        format!(
            r#""setup":{{"p3":{{"graveyard":["Stand-in Relic","Stand-in Relic"],"hand":["Stand-in Relic"]}}}},"steps":[],"expect":[{{"count":{seat},"zone":"graveyard","named":"Stand-in Relic","is":{n}}}]"#
        )
    };
    assert_eq!(four(&body(2, 3)), (Verdict::Passed, String::new()));
    let (v, note) = four(&body(1, 3));
    assert_eq!(v, Verdict::Different);
    assert!(note.ends_with("engine has count 2"), "{note}");
    assert_eq!(four(&body(0, 0)), (Verdict::Passed, String::new()));
}

#[test]
fn a_count_by_a_name_the_case_does_not_have_is_refused_by_name() {
    let (v, note) = four(r#""steps":[],"expect":[{"count":0,"zone":"hand","named":"Stand-in Nobody","is":0}]"#);
    assert_eq!(v, Verdict::NotExpressible);
    assert!(note.contains("`named` `Stand-in Nobody` is no card of the case"), "{note}");
}

#[test]
fn keywords_a_permanent_has_now_are_read() {
    let body = |has: &str, lacks: &str| {
        format!(
            r#""setup":{{"p2":{{"battlefield":["Stand-in Flier"]}}}},"steps":[],"expect":[{{"keywords":"Stand-in Flier","has":[{has}],"lacks":[{lacks}]}}]"#
        )
    };
    assert_eq!(four(&body(r#""flying""#, r#""trample""#)), (Verdict::Passed, String::new()));
    assert_eq!(four(&body(r#""trample""#, "")).0, Verdict::Different);
    assert_eq!(four(&body("", r#""flying""#)).0, Verdict::Different);
    let (v, note) = four(&body(r#""no-such-word""#, ""));
    assert_eq!(v, Verdict::NotExpressible);
    assert!(note.contains("`no-such-word` is not a keyword of this runner"), "{note}");
}

#[test]
fn types_a_permanent_has_now_are_read() {
    let body = |has: &str, lacks: &str| {
        format!(
            r#""setup":{{"p3":{{"battlefield":["Stand-in Relic"]}}}},"steps":[],"expect":[{{"types":"Stand-in Relic","has":[{has}],"lacks":[{lacks}]}}]"#
        )
    };
    assert_eq!(four(&body(r#""artifact""#, r#""creature""#)), (Verdict::Passed, String::new()));
    assert_eq!(four(&body(r#""creature""#, "")).0, Verdict::Different);
    assert_eq!(four(&body("", r#""artifact""#)).0, Verdict::Different);
    let (v, note) = four(&body(r#""sorcerous""#, ""));
    assert_eq!(v, Verdict::NotExpressible);
    assert!(note.contains("`sorcerous` is not a card type of this runner"), "{note}");
    assert!(four(r#""setup":{"p3":{"battlefield":["Stand-in Relic"]}},"steps":[],"expect":[{"types":"Stand-in Relic"}]"#).1.contains("names nothing"));
}

#[test]
fn a_card_moved_by_the_script_is_a_zone_change_with_its_triggers() {
    let body = |life: u32, to: &str| {
        format!(
            r#""setup":{{"p3":{{"battlefield":["Stand-in Mourner"]}}}},"steps":[{{"op":"move","seat":3,"card":"Stand-in Mourner","to":"{to}"}},{{"op":"resolve"}}],"expect":[{{"zone":"Stand-in Mourner","is":"{to}"}},{{"life":3,"is":{life}}}]"#
        )
    };
    assert_eq!(four(&body(23, "graveyard")), (Verdict::Passed, String::new()));
    assert_eq!(four(&body(20, "graveyard")).0, Verdict::Different);
    assert_eq!(four(&body(20, "exile")), (Verdict::Passed, String::new()));
    let (v, note) = four(&body(20, "library"));
    assert_eq!(v, Verdict::NotExpressible);
    assert!(note.contains("a move to Library is not a word of this runner"), "{note}");
}

// ---- the state compared whole

/// Four seats: p3 holds a tapped bear with two counters, a relic and a spare in hand.
fn state_case(state: &str) -> String {
    format!(
        r#"{{"id":"s","seats":4,"defs":{{"Stand-in Bear":"creature 2/2","Stand-in Relic":"artifact"}},
"setup":{{"p3":{{"life":11,"battlefield":["Stand-in Bear","Stand-in Relic"],"hand":["Stand-in Relic"],
"tapped":["Stand-in Bear"],"counters":{{"Stand-in Bear":{{"+1/+1":2}}}}}}}},"steps":[],
"expect":[{{"state":{state}}}]}}"#
    )
    .replace('\n', "")
}

const WHOLE: &str = r#"{"p3":{"life":11,"battlefield":["Stand-in Bear","Stand-in Relic"],"hand":["Stand-in Relic"],
"graveyard":[],"exile":[],"stack":[],"tapped":["Stand-in Bear"],"untapped":["Stand-in Relic"],
"counters":{"Stand-in Bear":{"+1/+1":2}},"pt":{"Stand-in Bear":[4,4]},"damage":{"Stand-in Bear":0}}}"#;

fn state_run(state: &str) -> known::Result {
    known::run_lines(&state_case(&state.replace('\n', "")), 1).remove(0)
}

#[test]
fn a_state_the_engine_holds_passes_on_four_seats() {
    let r = state_run(WHOLE);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
}

#[test]
fn each_kind_of_fact_that_differs_is_a_line_of_its_own() {
    let wrong = r#"{"p3":{"life":12,"battlefield":["Stand-in Bear"],"hand":["Stand-in Relic","Stand-in Relic"],
"tapped":["Stand-in Relic"],"untapped":["Stand-in Bear"],"counters":{"Stand-in Bear":{"+1/+1":3}},
"pt":{"Stand-in Bear":[2,2]},"damage":{"Stand-in Bear":1}}}"#;
    let r = state_run(wrong);
    assert_eq!(r.verdict, Verdict::Different, "{}", r.note);
    let lines: Vec<&str> = r.note.lines().collect();
    for fact in [
        "Life", "Count(Seat(3), Battlefield, 1)", "Count(Seat(3), Hand, 2)", "Tapped", "Untapped",
        "Counter", "Power", "Damage",
    ] {
        assert!(lines.iter().any(|l| l.contains(fact)), "no line for {fact}: {}", r.note);
    }
    // every line names one fact: the card named by count, the pair of P/T that holds, and so on.
    assert!(lines.iter().all(|l| l.starts_with("line ")), "{}", r.note);
    assert!(lines.len() >= 9, "{}", r.note);
}

#[test]
fn a_zone_list_is_the_whole_zone() {
    let r = state_run(r#"{"p3":{"hand":[]}}"#);
    assert_eq!(r.verdict, Verdict::Different, "{}", r.note);
    assert_eq!(r.note.lines().count(), 1, "{}", r.note);
}

#[test]
fn a_fact_the_runner_cannot_read_refuses_the_case_by_name() {
    let r = state_run(r#"{"p3":{"library":["Stand-in Bear"]}}"#);
    assert_eq!(r.verdict, Verdict::NotExpressible);
    assert_eq!(r.note, "unknown key `library` in the state of p3");
    let r = state_run(r#"{"p4":{"life":1}}"#);
    assert_eq!(r.note, "unknown key `p4` in the state");
    let r = state_run(r#"{"p3":{"hand":["Stand-in Nobody"]}}"#);
    assert_eq!(r.note, "`Stand-in Nobody` in `hand` is no card of the case");
    let r = state_run(r#"{"p3":{"tapped":["Stand-in Nobody"]}}"#);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
}

#[test]
fn a_case_that_leaves_facts_out_is_counted() {
    let whole = state_run(WHOLE);
    assert!(whole.unread, "p0 to p2 are not given");
    let seats = |s: &str| format!(r#"{{"p0":{s},"p1":{s},"p2":{s},"p3":{s}}}"#);
    let full = r#"{"life":0,"battlefield":[],"hand":[],"graveyard":[],"exile":[],"stack":[]}"#;
    let all = known::run_lines(&state_case(&seats(full)), 1).remove(0);
    assert!(!all.unread, "{}", all.note);
    let part = known::run_lines(&state_case(r#"{"p3":{"life":11}}"#), 1).remove(0);
    assert_eq!(part.verdict, Verdict::Passed, "{}", part.note);
    assert!(part.unread);
    let report = known::report(&[part, whole]);
    assert!(report.lines().next().unwrap().ends_with(r#""unread":true}"#), "{report}");
    assert!(
        report.trim_end().ends_with(
            "2 of 2 supported passed, 0 unsupported (0 different, 0 not compiled, 0 not expressible), 2 with facts the case does not give (not looked at)"
        ),
        "{report}"
    );
}

// ---- answers to choices: a resolve, a cast or an activation

/// Four seats; the caster's instant makes every seat sacrifice a creature it controls.
fn tithe(steps: &str, expect: &str) -> known::Result {
    let two = r#"["Stand-in Cub","Stand-in Cub"]"#;
    let body = format!(
        r#"{{"id":"t","seats":4,"defs":{{"Stand-in Tithe":"instant cost {{R}} does \"LOAD r1, #255; CHOOSE_OBJ r0, #0, r1; MOVE_SET s0, #3, #2; RET\" filter \"creature\"","Stand-in Cub":"creature 1/1"}},
"setup":{{"p0":{{"hand":["Stand-in Tithe"],"mana":"R","battlefield":{two}}},"p1":{{"battlefield":{two}}},"p2":{{"battlefield":{two}}},"p3":{{"battlefield":{two}}}}},
"steps":[{{"op":"cast","seat":0,"card":"Stand-in Tithe"}},{steps}],"expect":[{expect}]}}"#
    )
    .replace('\n', "");
    known::run_lines(&body, 1).remove(0)
}

const LIFE: &str = r#"{"life":0,"is":20}"#;

// The cubs are, in order, p0: `Stand-in Cub` and `#2`; p1: `#3`, `#4`; p2: `#5`, `#6`; p3: `#7`, `#8`.
const PICKS: &str = r#"{"seat":0,"kind":"choose","pick":["Stand-in Cub"]},{"seat":1,"kind":"choose","pick":["Stand-in Cub#3"]},
{"seat":2,"kind":"choose","pick":["Stand-in Cub#6"]},{"seat":3,"kind":"choose","pick":["Stand-in Cub#8"]}"#;
const KEPT: &str = r#"{"zone":"Stand-in Cub","is":"graveyard"},{"zone":"Stand-in Cub#2","is":"battlefield"},
{"zone":"Stand-in Cub#3","is":"graveyard"},{"zone":"Stand-in Cub#4","is":"battlefield"},
{"zone":"Stand-in Cub#6","is":"graveyard"},{"zone":"Stand-in Cub#5","is":"battlefield"},
{"zone":"Stand-in Cub#8","is":"graveyard"},{"zone":"Stand-in Cub#7","is":"battlefield"}"#;

#[test]
fn answers_at_a_resolve_choose_for_four_seats_and_the_case_passes() {
    let step = format!(r#"{{"op":"resolve","answers":[{}]}}"#, PICKS.replace('\n', ""));
    let r = tithe(&step, &KEPT.replace('\n', ""));
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
}

#[test]
fn an_answer_the_engine_does_not_offer_is_a_difference() {
    // p1's own cub is the only kind it may pick: this answer names a cub of p0's.
    let picks = PICKS.replace(r#""Stand-in Cub#3""#, r#""Stand-in Cub#2""#).replace('\n', "");
    let step = format!(r#"{{"op":"resolve","answers":[{picks}]}}"#);
    let r = tithe(&step, LIFE);
    assert_eq!(r.verdict, Verdict::Different, "{}", r.note);
    assert!(r.note.contains("Choose is not legal at this Choose decision"), "{}", r.note);
}

#[test]
fn a_choice_the_case_does_not_answer_refuses_the_case_by_name() {
    let r = tithe(r#"{"op":"resolve"}"#, LIFE);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert_eq!(r.note, "the case gives no answer to the open p1 choose decision");
    // Another pass over the open choice: the same refusal, never a difference.
    let r = tithe(r#"{"op":"resolve"},{"op":"resolve"}"#, LIFE);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert!(r.note.starts_with("the case gives no answer to the open"), "{}", r.note);
}

#[test]
fn an_answer_with_a_key_or_a_pick_the_runner_cannot_read_is_refused_by_name() {
    let r = tithe(r#"{"op":"resolve","answers":[{"pick":["Stand-in Cub"],"why":1}]}"#, LIFE);
    assert_eq!(r.note, "unknown key `why` in an answer");
    let r = tithe(r#"{"op":"resolve","answers":[{"pick":["Stand-in Cub","Stand-in Cub#2"]}]}"#, LIFE);
    assert_eq!(r.note, "an answer picks other than one item");
    let r = tithe(r#"{"op":"resolve","answers":[{"pick":["Stand-in Nobody!"]}]}"#, LIFE);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::NotExpressible, "no card `Stand-in Nobody!` in the setup"));
}
