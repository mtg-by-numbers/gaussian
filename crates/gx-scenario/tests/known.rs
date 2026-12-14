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

// ---- a resolve until the stack is empty, an activation by its index, a cast that pays nothing

/// Four seats: p2 and p3 each hold a creature that gains its controller 3 life as it dies.
fn two_dying(resolve: &str, expect: &str) -> (Verdict, String) {
    let body = format!(
        r#""setup":{{"p2":{{"battlefield":["Stand-in Mourner"]}},"p3":{{"battlefield":["Stand-in Mourner"]}}}},"steps":[{{"op":"move","seat":2,"card":"Stand-in Mourner","to":"graveyard"}},{{"op":"move","seat":3,"card":"Stand-in Mourner#2","to":"graveyard"}},{resolve}],"expect":[{expect}]"#
    );
    four(&body)
}

#[test]
fn a_resolve_of_all_runs_until_the_stack_is_empty() {
    let both = r#"{"life":2,"is":23},{"life":3,"is":23}"#;
    assert_eq!(two_dying(r#"{"op":"resolve","all":true}"#, both), (Verdict::Passed, String::new()));
    // The plain resolve takes one stack object only: the other trigger is still waiting.
    let (v, note) = two_dying(r#"{"op":"resolve"}"#, both);
    assert_eq!(v, Verdict::Different, "{note}");
    // And the all-resolve does not run on past the empty stack: the case wanting 20 differs.
    let (v, _) = two_dying(r#"{"op":"resolve","all":true}"#, r#"{"life":2,"is":20}"#);
    assert_eq!(v, Verdict::Different);
    let (v, note) = two_dying(r#"{"op":"resolve","all":1}"#, "");
    assert_eq!((v, note.as_str()), (Verdict::NotExpressible, "`all` is not true or false on a `resolve` step"));
}

/// Four seats; p0 holds a stand-in artifact whose first ability adds {C} and whose second adds {R} and costs 1 life.
fn talisman(ability: &str, life: i64) -> (Verdict, String) {
    let defs = r#""defs":{"Stand-in Talisman":"artifact activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {C} activated {T} \"ADD_MANA ctx.controller, k0; LOSE_LIFE ctx.controller, #1; RET\" adds {R}"}"#;
    let body = format!(
        r#"{{"id":"m","seats":4,{defs},"setup":{{"p0":{{"battlefield":["Stand-in Talisman"]}}}},"steps":[{{"op":"activate","seat":0,"card":"Stand-in Talisman","ability":{ability}}}],"expect":[{{"pool":0,"is":1}},{{"life":0,"is":{life}}}]}}"#
    );
    let r = known::run_lines(&body, 1).remove(0);
    (r.verdict, r.note)
}

#[test]
fn a_mana_ability_is_activated_by_its_index_with_all_its_effect() {
    assert_eq!(talisman("1", 19), (Verdict::Passed, String::new()));
    // The first ability costs no life: the same expectation differs.
    let (v, note) = talisman("0", 19);
    assert_eq!(v, Verdict::Different, "{note}");
    assert_eq!(talisman("0", 20), (Verdict::Passed, String::new()));
}

#[test]
fn an_ability_that_is_not_an_index_refuses_the_case_instead_of_running_the_first_one() {
    let (v, note) = talisman(r#""add r""#, 19);
    assert_eq!((v, note.as_str()), (Verdict::NotExpressible, "`ability` is not an index"));
}

/// Four seats; p0 holds a stand-in enchantment that lets its controller cast from hand for nothing, and a creature.
fn free_cast(as_: &str, rule: &str) -> (Verdict, String) {
    let defs = format!(r#""defs":{{"Stand-in Boon":"enchantment {rule}","Stand-in Giant":"creature cost {{4}} 4/4"}}"#);
    let body = format!(
        r#"{{"id":"f","seats":4,{defs},"setup":{{"p0":{{"battlefield":["Stand-in Boon"],"hand":["Stand-in Giant"]}}}},"steps":[{{"op":"cast","seat":0,"card":"Stand-in Giant"{as_}}},{{"op":"resolve","all":true}}],"expect":[{{"zone":"Stand-in Giant","is":"battlefield"}}]}}"#
    );
    let r = known::run_lines(&body, 1).remove(0);
    (r.verdict, r.note)
}

#[test]
fn a_cast_that_pays_nothing_takes_the_free_option() {
    let free = r#","as":"free""#;
    assert_eq!(free_cast(free, r#"player-rule cast-from-hand-free \"\""#), (Verdict::Passed, String::new()));
    // The permission is not there: the free cast is not offered, a difference.
    let (v, note) = free_cast(free, "");
    assert_eq!(v, Verdict::Different, "{note}");
    let (v, note) = free_cast(r#","as":"for-a-song""#, r#"player-rule cast-from-hand-free \"\""#);
    assert_eq!((v, note.as_str()), (Verdict::NotExpressible, "`as` is not a way to cast"));
}

#[test]
fn a_fact_read_after_a_choice_the_case_leaves_open_is_no_difference() {
    // The open choice comes first: the wrong life total after it says nothing about the engine.
    let r = tithe(r#"{"op":"resolve","all":true}"#, r#"{"life":0,"is":3}"#);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert_eq!(r.note, "the case gives no answer to the open p1 choose decision");
    // Answered, the same wrong fact is a difference again.
    let step = format!(r#"{{"op":"resolve","all":true,"answers":[{}]}}"#, PICKS.replace('\n', ""));
    let r = tithe(&step, r#"{"life":0,"is":3}"#);
    assert_eq!(r.verdict, Verdict::Different, "{}", r.note);
}

#[test]
fn a_counter_is_read_on_the_permanent_a_cast_made() {
    let case = |loyalty: u32| {
        let body = format!(
            r#"{{"id":"l","seats":4,"defs":{{"Stand-in Seer":"planeswalker cost {{2}} loyalty 4"}},"setup":{{"p0":{{"hand":["Stand-in Seer"],"mana":"CC"}}}},"steps":[{{"op":"cast","seat":0,"card":"Stand-in Seer"}},{{"op":"resolve","all":true}}],"expect":[{{"counter":"Stand-in Seer","kind":"loyalty","is":{loyalty}}}]}}"#
        );
        known::run_lines(&body, 1).remove(0)
    };
    let r = case(4);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
    assert_eq!(case(5).verdict, Verdict::Different);
}

// ---- expectation words the scenario language already has, and mid-step expect

#[test]
fn castable_and_not_castable_read_printed_and_as_casts() {
    let jab = |mana: &str, exp: &str| {
        let body = format!(
            r#"{{"id":"c","defs":{{"Stand-in Jab":"instant cost {{R}} target player does \"LOSE_LIFE r0, #3; RET\""}},"setup":{{"p0":{{"hand":["Stand-in Jab"],"mana":"{mana}"}},"p1":{{}}}},"steps":[],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(jab("R", r#"{"castable":"Stand-in Jab"}"#), Verdict::Passed);
    assert_eq!(jab("R", r#"{"not-castable":"Stand-in Jab"}"#), Verdict::Different);
    assert_eq!(jab("", r#"{"not-castable":"Stand-in Jab"}"#), Verdict::Passed);
    assert_eq!(jab("", r#"{"castable":"Stand-in Jab"}"#), Verdict::Different);

    let free = |rule: &str, exp: &str| {
        let body = format!(
            r#"{{"id":"f","seats":4,"defs":{{"Stand-in Boon":"enchantment {rule}","Stand-in Giant":"creature cost {{4}} 4/4"}},"setup":{{"p0":{{"battlefield":["Stand-in Boon"],"hand":["Stand-in Giant"]}}}},"steps":[],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(free(r#"player-rule cast-from-hand-free \"\""#, r#"{"castable":"Stand-in Giant","as":"free"}"#), Verdict::Passed);
    assert_eq!(free(r#"player-rule cast-from-hand-free \"\""#, r#"{"not-castable":"Stand-in Giant","as":"free"}"#), Verdict::Different);
    assert_eq!(free("", r#"{"not-castable":"Stand-in Giant","as":"free"}"#), Verdict::Passed);
    assert_eq!(free("", r#"{"castable":"Stand-in Giant","as":"free"}"#), Verdict::Different);
    assert_eq!(
        refused(r#"{"id":"x","setup":{"p0":{"hand":["Stand-in Giant"]}},"expect":[{"castable":"Stand-in Giant","as":"bogus"}]}"#),
        "`as` is not a way to cast"
    );
    for (how, want) in [
        ("flashback", "offered cast @c0 as flashback"),
        ("yard", "castable-yard @c0"),
        ("turn", "castable-turn @c0"),
        ("impulse", "castable-impulse @c0"),
        ("top", "castable-as @c0 top"),
    ] {
        let t = translate(&format!(r#"{{"id":"t","setup":{{"p0":{{"hand":["Stand-in Giant"]}}}},"expect":[{{"castable":"Stand-in Giant","as":"{how}"}}]}}"#)).unwrap();
        assert!(t.lines().any(|l| l == want), "{want} in\n{t}");
    }
}

#[test]
fn offered_and_not_offered_check_actions_and_refuse_unknown_ones() {
    let talisman_off = |tapped: &str, exp: &str| {
        let body = format!(
            r#"{{"id":"o","seats":4,"defs":{{"Stand-in Talisman":"artifact activated {{T}} \"ADD_MANA ctx.controller, k0; RET\" adds {{C}} activated {{T}} \"ADD_MANA ctx.controller, k0; RET\" adds {{R}}"}},"setup":{{"p0":{{"battlefield":["Stand-in Talisman"]{tapped}}}}},"steps":[],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(talisman_off("", r#"{"offered":"activate","card":"Stand-in Talisman","ability":1}"#), Verdict::Passed);
    assert_eq!(talisman_off("", r#"{"not-offered":"activate","card":"Stand-in Talisman","ability":1}"#), Verdict::Different);
    assert_eq!(talisman_off(r#","tapped":["Stand-in Talisman"]"#, r#"{"not-offered":"activate","card":"Stand-in Talisman"}"#), Verdict::Passed);
    assert_eq!(talisman_off(r#","tapped":["Stand-in Talisman"]"#, r#"{"offered":"activate","card":"Stand-in Talisman"}"#), Verdict::Different);

    let play = |steps: &str, exp: &str| {
        let body = format!(
            r#"{{"id":"p","defs":{{"Stand-in Meadow":"land"}},"setup":{{"p0":{{"hand":["Stand-in Meadow","Stand-in Meadow"]}}}},"steps":[{steps}],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(play("", r#"{"offered":"play","card":"Stand-in Meadow"}"#), Verdict::Passed);
    assert_eq!(play("", r#"{"not-offered":"play","card":"Stand-in Meadow"}"#), Verdict::Different);
    assert_eq!(play(r#"{"op":"play","seat":0,"card":"Stand-in Meadow"}"#, r#"{"not-offered":"play","card":"Stand-in Meadow#2"}"#), Verdict::Passed);

    let combat = |atk_exp: &str, blk_exp: &str| {
        let body = format!(
            r#"{{"id":"cb","defs":{{"Stand-in Bear":"creature 2/2","Stand-in Wall":"creature 0/4 keywords defender"}},"setup":{{"p0":{{"battlefield":["Stand-in Bear","Stand-in Wall"]}},"p1":{{"battlefield":["Stand-in Bear","Stand-in Wall"],"tapped":["Stand-in Wall#2"]}}}},"steps":[{{"op":"pass-to","seat":0,"active":0,"step":"begin-combat"}},{{"op":"resolve"}},{{"op":"expect","facts":[{atk_exp}]}},{{"op":"attack","seat":0,"card":"Stand-in Bear","at":1}},{{"op":"resolve"}},{{"op":"expect","facts":[{blk_exp}]}},{{"op":"block","seat":1,"card":"Stand-in Bear#2","blocks":"Stand-in Bear"}},{{"op":"pass-to","seat":0,"active":0,"step":"main2"}}],"expect":[{{"life":1,"is":20}}]}}"#
        );
        known::run_lines(&body, 1).remove(0)
    };
    let atk_ok = r#"{"offered":"attack","card":"Stand-in Bear","at":1},{"not-offered":"attack","card":"Stand-in Wall","at":1}"#;
    let blk_ok = r#"{"offered":"block","card":"Stand-in Bear#2","blocks":"Stand-in Bear"},{"not-offered":"block","card":"Stand-in Wall#2","blocks":"Stand-in Bear"}"#;
    let r = combat(atk_ok, blk_ok);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
    assert_eq!(combat(r#"{"offered":"attack","card":"Stand-in Wall","at":1}"#, blk_ok).verdict, Verdict::Different);
    assert_eq!(combat(atk_ok, r#"{"not-offered":"block","card":"Stand-in Bear#2","blocks":"Stand-in Bear"}"#).verdict, Verdict::Different);

    // Offered target at an open target choice, then answered and resolved.
    let target = |fact: &str| {
        let body = format!(
            r#"{{"id":"tg","defs":{{"Stand-in Smite":"instant cost {{0}} target creature does \"DESTROY r0; RET\"","Stand-in Bear":"creature 2/2","Stand-in Relic":"artifact"}},"setup":{{"p0":{{"hand":["Stand-in Smite"]}},"p1":{{"battlefield":["Stand-in Bear","Stand-in Relic"]}}}},"steps":[{{"op":"cast","seat":0,"card":"Stand-in Smite"}},{{"op":"expect","facts":[{fact}]}},{{"op":"choose","seat":0,"answer":"Stand-in Bear"}},{{"op":"resolve"}}],"expect":[{{"zone":"Stand-in Bear","is":"graveyard"}}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(target(r#"{"offered":"target","card":"Stand-in Bear"},{"not-offered":"target","card":"Stand-in Relic"}"#), Verdict::Passed);
    assert_eq!(target(r#"{"offered":"target","card":"Stand-in Relic"}"#), Verdict::Different);
    assert!(refused(r#"{"id":"x","setup":{"p0":{"battlefield":["Stand-in Bear"]}},"expect":[{"offered":"juggle","card":"Stand-in Bear"}]}"#).contains("offered `juggle`"));
    assert!(refused(r#"{"id":"x","setup":{"p0":{"battlefield":["Stand-in Bear"]}},"expect":[{"offered":"activate","card":"Stand-in Bear","blocks":"Stand-in Bear"}]}"#).contains("unknown key `blocks`"));
}

#[test]
fn attached_unattached_and_controller_are_read() {
    let equip = |steps: &str, exp: &str| {
        let body = format!(
            r#"{{"id":"a","seats":4,"defs":{{"Stand-in Spur":"artifact equipment equip {{1}}","Stand-in Bear":"creature 2/2","Stand-in Cub":"creature 1/1"}},"setup":{{"p0":{{"battlefield":["Stand-in Spur","Stand-in Bear","Stand-in Cub"],"mana":"C"}},"p2":{{"battlefield":["Stand-in Cub"]}}}},"steps":[{steps}],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(equip("", r#"{"attached":"Stand-in Spur","to":null},{"unattached":"Stand-in Spur"},{"controller":"Stand-in Bear","is":0},{"controller":"Stand-in Cub#2","is":2}"#), Verdict::Passed);
    assert_eq!(equip("", r#"{"attached":"Stand-in Spur","to":"Stand-in Bear"}"#), Verdict::Different);
    assert_eq!(equip("", r#"{"controller":"Stand-in Bear","is":2}"#), Verdict::Different);
    let do_equip = r#"{"op":"activate","seat":0,"card":"Stand-in Spur","targets":["Stand-in Bear"]},{"op":"resolve"}"#;
    assert_eq!(equip(do_equip, r#"{"attached":"Stand-in Spur","to":"Stand-in Bear"}"#), Verdict::Passed);
    assert_eq!(equip(do_equip, r#"{"attached":"Stand-in Spur","to":"Stand-in Cub"}"#), Verdict::Different);
    assert_eq!(equip(do_equip, r#"{"unattached":"Stand-in Spur"}"#), Verdict::Different);
    assert!(refused(r#"{"id":"x","setup":{"p0":{"battlefield":["Stand-in Bear"]}},"expect":[{"controller":"Stand-in Bear","is":4}]}"#).contains("not a seat below 2"));
}

#[test]
fn colours_subtypes_and_mana_value_are_read() {
    let props = |exp: &str| {
        let body = format!(
            r#"{{"id":"p","seats":4,"defs":{{"Stand-in Elf":"creature cost {{2}}{{G}}{{U}} 2/2 colour G colour U subtype Elf subtype Druid","Stand-in Relic":"artifact cost {{0}}"}},"setup":{{"p3":{{"battlefield":["Stand-in Elf","Stand-in Relic"]}}}},"steps":[],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0)
    };
    assert_eq!(props(r#"{"colours":"Stand-in Elf","is":["G","U"]},{"colours":"Stand-in Relic","is":[]},{"subtypes":"Stand-in Elf","has":["Elf","Druid"],"lacks":["Goblin"]},{"mana-value":"Stand-in Elf","is":4},{"mana-value":"Stand-in Relic","is":0}"#).verdict, Verdict::Passed);
    assert_eq!(props(r#"{"colours":"Stand-in Elf","is":["G"]}"#).verdict, Verdict::Different);
    assert_eq!(props(r#"{"colours":"Stand-in Relic","is":["W"]}"#).verdict, Verdict::Different);
    assert_eq!(props(r#"{"subtypes":"Stand-in Elf","has":["Goblin"]}"#).verdict, Verdict::Different);
    assert_eq!(props(r#"{"subtypes":"Stand-in Elf","lacks":["Elf"]}"#).verdict, Verdict::Different);
    assert_eq!(props(r#"{"mana-value":"Stand-in Elf","is":3}"#).verdict, Verdict::Different);
    let bad_c = props(r#"{"colours":"Stand-in Elf","is":["Z"]}"#);
    assert_eq!(bad_c.verdict, Verdict::NotExpressible);
    assert!(bad_c.note.contains("`Z` is not a colour"), "{}", bad_c.note);
    let bad_s = props(r#"{"subtypes":"Stand-in Elf","has":["NoSuchType"]}"#);
    assert_eq!(bad_s.verdict, Verdict::NotExpressible);
    assert!(bad_s.note.contains("`NoSuchType` is not a subtype"), "{}", bad_s.note);
    assert_eq!(props(r#"{"subtypes":"Stand-in Elf"}"#).verdict, Verdict::NotExpressible);
}

#[test]
fn stack_count_and_lost_or_won_seats_are_read() {
    let jab = r#""Stand-in Jab":"instant cost {R} target player does \"LOSE_LIFE r0, #3; RET\"""#;
    let multi = |exp_mid: &str, exp_end: &str| {
        let body = format!(
            r#"{{"id":"s","seats":4,"defs":{{{jab}}},"setup":{{"p0":{{"hand":["Stand-in Jab"],"mana":"R"}},"p1":{{"hand":["Stand-in Jab"],"mana":"R","life":3}}}},"steps":[{{"op":"cast","seat":0,"card":"Stand-in Jab","targets":["p1"]}},{{"op":"pass","seat":0}},{{"op":"cast","seat":1,"card":"Stand-in Jab#2","targets":["p0"]}},{{"op":"expect","facts":[{exp_mid}]}},{{"op":"resolve","all":true}}],"expect":[{exp_end}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(multi(r#"{"stack":2}"#, r#"{"stack":0},{"lost":1}"#), Verdict::Passed);
    assert_eq!(multi(r#"{"stack":1}"#, r#"{"stack":0}"#), Verdict::Different);
    assert_eq!(multi(r#"{"stack":2}"#, r#"{"stack":1}"#), Verdict::Different);
    assert_eq!(multi(r#"{"stack":2}"#, r#"{"won":0}"#), Verdict::Different);

    let duel = |exp: &str| {
        let body = format!(
            r#"{{"id":"d","defs":{{{jab}}},"setup":{{"p0":{{"hand":["Stand-in Jab"],"mana":"R"}},"p1":{{"life":3}}}},"steps":[{CAST}],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0).verdict
    };
    assert_eq!(duel(r#"{"lost":1},{"won":0}"#), Verdict::Passed);
    assert_eq!(duel(r#"{"lost":0}"#), Verdict::Different);
    assert_eq!(duel(r#"{"won":1}"#), Verdict::Different);
    assert_eq!(refused(r#"{"id":"x","expect":[{"stack":-1}]}"#), "`stack` is not a count");
}

#[test]
fn an_expect_step_checks_facts_mid_way_and_refuses_bad_ones() {
    let mid = |mid_life: i64| {
        verdict(
            &format!(r#"{{"op":"cast","seat":0,"card":"Stand-in Jab","targets":["p1"]}},{{"op":"expect","facts":[{{"stack":1}},{{"life":1,"is":{mid_life}}},{{"zone":"Stand-in Jab","is":"stack"}}]}},{{"op":"resolve"}}"#),
            r#"{"stack":0},{"life":1,"is":17},{"zone":"Stand-in Jab","is":"graveyard"}"#,
        )
    };
    assert_eq!(mid(20), (Verdict::Passed, String::new()));
    assert_eq!(mid(17).0, Verdict::Different);
    // A case whose only facts sit inside `expect` steps still runs and passes.
    let only_mid = verdict(
        r#"{"op":"cast","seat":0,"card":"Stand-in Jab","targets":["p1"]},{"op":"resolve"},{"op":"expect","facts":[{"life":1,"is":17}]}"#,
        "",
    );
    assert_eq!(only_mid, (Verdict::Passed, String::new()));
    assert_eq!(refused(r#"{"id":"x","steps":[{"op":"expect","facts":[]}]}"#), "an `expect` step names no facts");
    assert_eq!(refused(r#"{"id":"x","steps":[{"op":"expect","facts":1}]}"#), "`facts` is not a list");
    assert_eq!(refused(r#"{"id":"x","steps":[{"op":"expect","facts":[{"life":0,"is":20}],"zap":1}]}"#), "unknown key `zap` in an `expect` step");
    assert_eq!(refused(r#"{"id":"x","steps":[{"op":"expect","facts":[{"zap":1}]}]}"#), "unknown key `zap` in an expectation");
}

// ---- cast attackers blocked, drawn cards named, open choices when another seat acts

#[test]
fn a_creature_that_entered_by_cast_can_be_blocked() {
    let body = r#"{"id":"blk","defs":{"Stand-in Sprinter":"creature cost {R} 2/2 keywords haste","Stand-in Guard":"creature 2/3"},"setup":{"p0":{"hand":["Stand-in Sprinter"],"mana":"R"},"p1":{"battlefield":["Stand-in Guard"]}},"steps":[{"op":"cast","seat":0,"card":"Stand-in Sprinter"},{"op":"resolve","all":true},{"op":"pass-to","seat":0,"active":0,"step":"begin-combat"},{"op":"pass","seat":0},{"op":"pass","seat":1},{"op":"attack","seat":0,"card":"Stand-in Sprinter","at":1},{"op":"pass","seat":0},{"op":"pass","seat":1},{"op":"block","seat":1,"card":"Stand-in Guard","blocks":"Stand-in Sprinter"},{"op":"pass-to","seat":0,"active":0,"step":"main2"}],"expect":[{"life":1,"is":20},{"zone":"Stand-in Sprinter","is":"graveyard"},{"damage":"Stand-in Guard","is":2}]}"#;
    let r = known::run_lines(body, 1).remove(0);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
}

#[test]
fn a_card_drawn_in_the_game_can_be_cast_played_and_activated() {
    // Drawn by an effect, then cast.
    let cast_drawn = r#"{"id":"dc","defs":{"Stand-in Draw":"sorcery cost {0} does \"DRAW ctx.controller, #1; RET\"","Stand-in Bolt":"instant cost {R} target player does \"LOSE_LIFE r0, #3; RET\""},"setup":{"p0":{"hand":["Stand-in Draw"],"library":["Stand-in Bolt"],"mana":"R"},"p1":{}},"steps":[{"op":"cast","seat":0,"card":"Stand-in Draw"},{"op":"resolve","all":true},{"op":"cast","seat":0,"card":"Stand-in Bolt","targets":["p1"]},{"op":"resolve","all":true}],"expect":[{"life":1,"is":17},{"zone":"Stand-in Bolt","is":"graveyard"}]}"#;
    let r = known::run_lines(cast_drawn, 1).remove(0);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
    // Drawn in the draw step, then played as a land.
    let play_drawn = r#"{"id":"dp","defs":{"Stand-in Meadow":"basic land"},"setup":{"p0":{},"p1":{"library":["Stand-in Meadow"]}},"steps":[{"op":"pass-to","seat":0,"active":1,"step":"main1"},{"op":"play","seat":1,"card":"Stand-in Meadow"}],"expect":[{"zone":"Stand-in Meadow","is":"battlefield"}]}"#;
    let r = known::run_lines(play_drawn, 1).remove(0);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
    // Drawn by an effect, then activated from hand (cycling).
    let act_drawn = r#"{"id":"da","defs":{"Stand-in Draw":"sorcery cost {0} does \"DRAW ctx.controller, #1; RET\"","Stand-in Notes":"sorcery cost {3} cycling {1}"},"setup":{"p0":{"hand":["Stand-in Draw"],"library":["Stand-in Notes"],"mana":"C"},"p1":{}},"steps":[{"op":"cast","seat":0,"card":"Stand-in Draw"},{"op":"resolve","all":true},{"op":"activate","seat":0,"card":"Stand-in Notes","ability":0,"answers":[{"pick":["Stand-in Notes"]}]},{"op":"resolve","all":true}],"expect":[{"zone":"Stand-in Notes","is":"graveyard"},{"count":0,"zone":"hand","is":1}]}"#;
    let r = known::run_lines(act_drawn, 1).remove(0);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
}

#[test]
fn another_seat_acting_over_an_open_choice_is_not_expressible_but_priority_and_choose_differ() {
    // p1 has two simultaneous dies triggers (trigger-order open for p2); p0 passes over it.
    let trig = r#"{"id":"to","defs":{"Stand-in Bear":"creature 2/2","Stand-in Watcher":"creature 1/1 triggered dies \"GAIN_LIFE ctx.controller, #1; RET\"","Stand-in Scribe":"creature 1/1 triggered dies \"GAIN_LIFE ctx.controller, #2; RET\""},"setup":{"p0":{"battlefield":["Stand-in Bear"]},"p1":{"battlefield":["Stand-in Watcher","Stand-in Scribe"]}},"steps":[{"op":"move","seat":0,"card":"Stand-in Bear","to":"graveyard"},{"op":"resolve"}],"expect":[{"life":1,"is":23}]}"#;
    let r = known::run_lines(trig, 1).remove(0);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert_eq!(r.note, "the case gives no answer to the open p2 trigger-order decision");
    // p1 has an open choose decision (after p0 answers its own); p0 passes over it.
    let step = r#"{"op":"resolve","answers":[{"seat":0,"kind":"choose","pick":["Stand-in Cub"]}]},{"op":"pass","seat":0}"#;
    let r = tithe(step, LIFE);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert_eq!(r.note, "the case gives no answer to the open p2 choose decision");
    // Priority mismatch (p1 acts while p0 holds priority) stays different.
    let (v, note) = verdict(r#"{"op":"pass","seat":1}"#, LIFE);
    assert_eq!(v, Verdict::Different, "{note}");
    assert!(note.contains("p2 acts but p1 decides"), "{note}");
    // An explicit choose by the wrong seat stays different.
    let wrong_seat = r#"{"op":"resolve","answers":[{"seat":0,"kind":"choose","pick":["Stand-in Cub"]},{"seat":0,"kind":"choose","pick":["Stand-in Cub#3"]}]}"#;
    let r = tithe(wrong_seat, LIFE);
    assert_eq!(r.verdict, Verdict::Different, "{}", r.note);
    assert!(r.note.contains("p1 acts but p2 decides"), "{r:?}");
}
