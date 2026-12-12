//! Relations over scenario text and the three outcomes of a case
//! (docs/hld/16-scenarios.md, "Templates and relations").

gx_alloc::install!();

use gx_scenario::run::{self, CoreEngine, engine::Mutation};
use gx_scenario::template::relate::{Reason, Relation, eligible, pad, rotate};
use gx_scenario::template::{Case, Verdict, judge, write_failure};
use gx_scenario::{dsl, ledger};

const SMALL: &str = "\
# p2 in a comment stays
scenario a-small-one
cites 119.1
source cr-rule 119.1
seats 3
format commander
def \"p2 Name\" creature 2/2

[setup]
card p1 hand \"p2 Name\" as @p2
turn p3 main1
priority p3

[actions]
p3 pass # then p1

[expect]
life p1 40
";

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

fn case(text: &str) -> Case {
    Case {
        template: "t".into(),
        name: "c".into(),
        text: text.into(),
    }
}

/// The text with its scenario line dropped, to compare bodies.
fn body(text: &str) -> String {
    text.lines()
        .filter(|l| !l.starts_with("scenario "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn rotating_by_the_seat_count_gives_back_the_same_body() {
    assert_eq!(body(&rotate(SMALL, 3)), body(SMALL));
    assert_eq!(body(&rotate(SMALL, 0)), body(SMALL));
    assert_ne!(body(&rotate(SMALL, 1)), body(SMALL));
}

#[test]
fn rotating_leaves_comments_strings_and_handles_alone() {
    let r = rotate(SMALL, 1);
    assert!(r.starts_with("# p2 in a comment stays\nscenario a-small-one-turned-1\n"));
    assert!(r.contains("card p2 hand \"p2 Name\" as @p2\n"), "{r}");
    assert!(r.contains("turn p1 main1\npriority p1\n"), "{r}");
    assert!(r.contains("p1 pass # then p1\n"), "{r}");
    assert!(r.contains("life p2 40"), "{r}");
    assert!(r.contains("def \"p2 Name\" creature 2/2"), "{r}");
}

#[test]
fn a_relation_gives_the_same_bytes_twice() {
    assert_eq!(rotate(SMALL, 2), rotate(SMALL, 2));
    assert_eq!(pad(SMALL), pad(SMALL));
    let p = pad(SMALL);
    assert!(p.contains("[setup]\ncard p3 exile \"Filler Card\"\ncard p1 hand"), "{p}");
    assert!(p.contains("scenario a-small-one-padded\n"), "{p}");
    assert!(dsl::parse(&p).is_ok());
    assert!(dsl::parse(&rotate(SMALL, 1)).is_ok());
}

fn refused(text: &str, rel: Relation) -> Option<Reason> {
    let sc = dsl::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    eligible(&sc, text, rel).err()
}

#[test]
fn each_refusal_reason_has_a_case() {
    assert_eq!(refused(SMALL, Relation::Rotate(1)), None);
    assert_eq!(refused(SMALL, Relation::Pad), None);
    let with = |from: &str, to: &str| SMALL.replace(from, to);
    let game = with("format commander", "format commander\nstart game");
    assert_eq!(refused(&game, Relation::Pad), Some(Reason::StartGame));
    let choose = with("p3 pass # then p1", "p3 choose 1");
    assert_eq!(refused(&choose, Relation::Pad), Some(Reason::ChooseInteger));
    let code = with(
        "def \"p2 Name\" creature 2/2",
        "def \"Tm\" artifact triggered enters from \"creature\" \"LOSE_LIFE ctx.event_a, #2; RET\"",
    );
    assert_eq!(refused(&code, Relation::Pad), Some(Reason::DefEffectCode));
    assert_eq!(refused(&with("p3 pass # then p1", "p3 op REVEAL @p2"), Relation::Pad), Some(Reason::OpReveal));
    let tape = with("turn p3 main1", "tape seating p2\nturn p3 main1");
    assert_eq!(refused(&tape, Relation::Rotate(1)), Some(Reason::TapeSeating));
    let exile = with("life p1 40", "count p1 exile 0");
    assert_eq!(refused(&exile, Relation::Pad), Some(Reason::CountExile));
    assert_eq!(refused(&exile, Relation::Rotate(1)), None);
    let deck = with("life p1 40", "deck p1 legal");
    assert_eq!(refused(&deck, Relation::Pad), Some(Reason::DeckFact));
    assert_eq!(refused(&deck, Relation::Rotate(1)), None);
}

#[test]
fn a_seat_word_in_a_def_is_refused() {
    // A `def` that names a seat: the word is outside a string.
    let text = SMALL.replace("def \"p2 Name\" creature 2/2", "def \"Name\" creature 2/2 p2");
    let sc = dsl::parse(SMALL).expect("parses");
    assert_eq!(eligible(&sc, &text, Relation::Pad), Err(Reason::DefSeatWord));
}

#[test]
fn judge_returns_a_misfit_for_a_refused_action_not_a_finding() {
    let text = SMALL.replace("p3 pass # then p1", "p3 cast @p2");
    let v = judge(&case(&text), &pin(), &mut CoreEngine::new());
    assert!(matches!(v, Verdict::Misfit(_)), "{v:?}");
    let v = judge(&case("not a scenario"), &pin(), &mut CoreEngine::new());
    assert!(matches!(v, Verdict::Misfit(_)), "{v:?}");
    let wrong = SMALL.replace("life p1 40", "life p1 41");
    let v = judge(&case(&wrong), &pin(), &mut CoreEngine::new());
    assert!(matches!(v, Verdict::Finding(_)), "{v:?}");
}

#[test]
fn a_failing_case_is_written_as_an_ordinary_scenario() {
    // Bazel's scratch directory (its source tree is read-only), else Cargo's.
    let base = std::env::var_os("TEST_TMPDIR")
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(Into::into))
        .expect("TEST_TMPDIR (Bazel) or CARGO_TARGET_TMPDIR (Cargo)");
    let dir = std::path::PathBuf::from(base).join("template-test");
    let path = write_failure(&dir, &case(SMALL)).expect("written");
    assert!(path.ends_with("119/a-small-one.scn"), "{path:?}");
    assert_eq!(std::fs::read_to_string(&path).expect("read"), SMALL);
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn forty_eligible_scenarios_pass_under_rotate_and_pad() {
    let root = ledger::root().expect("repo root");
    let pin = pin();
    let mut ok = Vec::new();
    for p in run::files(&root) {
        let text = std::fs::read_to_string(&p).expect("read");
        let Ok(sc) = dsl::parse(&text) else { continue };
        if eligible(&sc, &text, Relation::Rotate(1)).is_ok()
            && eligible(&sc, &text, Relation::Pad).is_ok()
        {
            ok.push((p, text));
        }
    }
    let step = (ok.len() / 40).max(1);
    let mut checked = 0;
    for (p, text) in ok.iter().step_by(step) {
        if judge(&case(text), &pin, &mut CoreEngine::new()) != Verdict::Pass {
            continue;
        }
        for moved in [rotate(text, 1), pad(text)] {
            let v = judge(&case(&moved), &pin, &mut CoreEngine::new());
            assert_eq!(v, Verdict::Pass, "{}", p.display());
        }
        checked += 1;
    }
    assert!(checked >= 40, "only {checked} scenarios checked");
}

/// CR 111.1: an `await` handle names no object before its token is made. It once
/// read slot 0 as its own, so `zone @tok battlefield` passed on the original.
#[test]
fn an_awaited_handle_names_nothing_before_its_token_is_made() {
    let root = ledger::root().expect("repo root");
    let name = "707/a-token-copy-with-another-name-is-no-duplicate-legend.scn";
    let text = std::fs::read_to_string(root.join("scenarios").join(name)).expect("read");
    let run = |t: &str| judge(&case(t), &pin(), &mut CoreEngine::new());
    assert_eq!(run(&text), Verdict::Pass);
    assert_eq!(run(&pad(&text)), Verdict::Pass, "another card in slot 0");
    let head = text.split("[actions]").next().expect("a setup");
    let before = |fact: &str| run(&format!("{head}[actions]\np1 pass\n\n[expect]\n{fact}\n"));
    assert_eq!(before("zone @orig battlefield"), Verdict::Pass);
    for fact in [
        "zone @tok battlefield",
        "stale @tok",
        "live @tok",
        "untapped @tok",
        "unattached @tok",
        "controller @tok p1",
        "power @tok 3",
        "counter @tok +1/+1 0",
        "damage @tok 0",
        "not-castable @tok",
        "stats @tok 3 3",
        "face-up @tok",
    ] {
        let v = before(fact);
        assert!(matches!(v, Verdict::Finding(_)), "{fact}: {v:?}");
    }
}

#[test]
fn the_relation_can_fail() {
    if !gx_state::mutant::LIVE {
        return;
    }
    let root = ledger::root().expect("repo root");
    let name = "603/an-enters-trigger-names-the-entering-creatures-controller.scn";
    let text = std::fs::read_to_string(root.join("scenarios").join(name)).expect("read");
    let pin = pin();
    let verdict = |by: u8| {
        let moved = Case {
            template: "rotate".into(),
            name: format!("by-{by}"),
            text: rotate(&text, by),
        };
        judge(&moved, &pin, &mut CoreEngine::mutant(Mutation::EventSubjectSeatZeroed))
    };
    assert_eq!(verdict(2), Verdict::Pass, "the wrong engine zeroes the seat a seat-three run names");
    for by in [0, 1, 3] {
        assert!(matches!(verdict(by), Verdict::Finding(_)), "by {by}: {:?}", verdict(by));
    }
}
