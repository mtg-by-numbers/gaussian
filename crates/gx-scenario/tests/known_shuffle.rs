//! The known-results runner: a library effect that shuffles (a tape the case
//! gives, or a result it does not read), and a library that is exactly what
//! the case lists (docs/compliance.md, "Known results").

gx_alloc::install!();

use gx_scenario::known::{self, Verdict};

/// p0 holds a sorcery that shuffles its library and draws one card; the library is three named cards.
fn shuffler(extra: &str, expect: &str) -> known::Result {
    let src = format!(
        r#"{{"id":"sh","defs":{{"Stand-in Mix":"sorcery cost {{0}} does \"SHUFFLE ctx.controller; DRAW ctx.controller, #1; RET\"","Stand-in A":"sorcery","Stand-in B":"sorcery","Stand-in C":"sorcery"}},
"setup":{{"p0":{{"hand":["Stand-in Mix"],"library":["Stand-in A","Stand-in B","Stand-in C"],"library_exact":true}},"p1":{{}}}}{extra},
"steps":[{{"op":"cast","seat":0,"card":"Stand-in Mix"}},{{"op":"resolve"}}],"expect":[{expect}]}}"#
    )
    .replace('\n', "");
    known::run_lines(&src, 1).remove(0)
}

const A_IN_HAND: &str = r#"{"zone":"Stand-in A","is":"hand"}"#;
const C_IN_HAND: &str = r#"{"zone":"Stand-in C","is":"hand"}"#;

#[test]
fn a_shuffle_with_no_result_in_the_case_is_refused_by_name() {
    let r = shuffler("", A_IN_HAND);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
    assert!(r.note.contains("shuffle") && r.note.contains("`shuffles`"), "{}", r.note);
}

#[test]
fn a_shuffle_takes_the_order_the_case_says() {
    let keep = shuffler(r#","shuffles":[{"seat":0,"order":[1,2,3]}]"#, A_IN_HAND);
    assert_eq!((keep.verdict, keep.note.as_str()), (Verdict::Passed, ""));
    let turn = shuffler(r#","shuffles":[{"seat":0,"order":[3,1,2]}]"#, C_IN_HAND);
    assert_eq!((turn.verdict, turn.note.as_str()), (Verdict::Passed, ""));
    let wrong = shuffler(r#","shuffles":[{"seat":0,"order":[3,1,2]}]"#, A_IN_HAND);
    assert_eq!(wrong.verdict, Verdict::Different, "{}", wrong.note);
}

#[test]
fn a_shuffle_the_case_does_not_read_runs_and_reads_nothing_of_the_order() {
    let r = shuffler(r#","shuffles":"unread""#, r#"{"count":0,"zone":"hand","is":1}"#);
    assert_eq!((r.verdict, r.note.as_str()), (Verdict::Passed, ""));
}

#[test]
fn a_shuffle_entry_the_runner_cannot_say_is_refused_by_name() {
    for (extra, want) in [
        (r#","shuffles":[{"seat":0,"order":[1,1,2]}]"#, "permutation"),
        (r#","shuffles":[{"seat":0,"order":[1,2,3],"why":1}]"#, "unknown key `why`"),
        (r#","shuffles":[{"order":[1,2,3]}]"#, "seat"),
        (r#","shuffles":"random""#, "`shuffles`"),
    ] {
        let r = shuffler(extra, A_IN_HAND);
        assert_eq!(r.verdict, Verdict::NotExpressible, "{extra}: {}", r.note);
        assert!(r.note.contains(want), "{extra}: {}", r.note);
    }
}

#[test]
fn a_library_is_padded_unless_the_case_says_it_is_exact() {
    let run = |exact: &str, n: u32| {
        let src = format!(
            r#"{{"id":"lib","defs":{{"Stand-in A":"sorcery"}},"setup":{{"p0":{{"library":["Stand-in A"]{exact}}},"p1":{{}}}},"steps":[],"expect":[{{"count":0,"zone":"library","is":{n}}}]}}"#
        );
        known::run_lines(&src, 1).remove(0)
    };
    assert_eq!(run(r#","library_exact":true"#, 1).verdict, Verdict::Passed);
    assert_eq!(run("", 6).verdict, Verdict::Passed);
    assert_eq!(run("", 1).verdict, Verdict::Different);
    let r = run(r#","library_exact":"yes""#, 1);
    assert_eq!(r.verdict, Verdict::NotExpressible, "{}", r.note);
}

/// A permanent that entered during the case (played from hand) is named by a
/// later `offered` / `not-offered activate`, as it is by a setup permanent.
#[test]
fn offered_activate_names_a_permanent_that_entered_during_the_game() {
    let run = |exp: &str| {
        let body = format!(
            r#"{{"id":"oa","defs":{{"Stand-in Spring":"land activated {{T}} \"ADD_MANA ctx.controller, k0; RET\" adds {{C}}"}},"setup":{{"p0":{{"hand":["Stand-in Spring"]}}}},"steps":[{{"op":"play","seat":0,"card":"Stand-in Spring"}}],"expect":[{exp}]}}"#
        );
        known::run_lines(&body, 1).remove(0)
    };
    let yes = run(r#"{"offered":"activate","card":"Stand-in Spring","ability":0}"#);
    assert_eq!((yes.verdict, yes.note.as_str()), (Verdict::Passed, ""));
    let no = run(r#"{"not-offered":"activate","card":"Stand-in Spring","ability":0}"#);
    assert_eq!(no.verdict, Verdict::Different, "{}", no.note);
}
