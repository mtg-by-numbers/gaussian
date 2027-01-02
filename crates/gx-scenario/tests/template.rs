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
    let yes = with("p3 pass # then p1", "p3 choose yes");
    assert_eq!(refused(&yes, Relation::Pad), Some(Reason::ChooseYesNo));
    assert_eq!(refused(&yes, Relation::Rotate(1)), None);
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

/// One file in 128, by the FNV-1a hash of its name.
fn sampled(path: &std::path::Path) -> bool {
    let name = path.file_name().map_or(&[][..], |n| n.as_encoded_bytes());
    let hash = name.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    hash.is_multiple_of(128)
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
    let mut checked = 0;
    // The sample goes by each file's own name, so a new scenario moves no other in or out.
    for (p, text) in ok.iter().filter(|(p, _)| sampled(p)) {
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

// Templates (docs/hld/16-scenarios.md, "Templates and relations"): cards chosen by the shape of
// their printed record, expected facts worked out from it.

use gx_scenario::template::SPECS;
use gx_scenario::template::assign;
use gx_scenario::template::expand::{self, Bindings};
use gx_scenario::template::face::{Corpus, Face};
use gx_scenario::template::interact;
use gx_scenario::template::layers;
use gx_scenario::template::picks;
use gx_scenario::template::pool;
use std::sync::OnceLock;

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template: no .cards/oracle-grammar; skipped");
    }
    c.as_ref()
}

fn bare(id: &str) -> Face {
    Face { oracle_id: id.to_string(), ..Face::default() }
}

#[test]
fn fill_refuses_an_unknown_or_an_unused_hole() {
    let b: Bindings = [("a", "1".to_string())].into();
    assert_eq!(expand::fill("x {{a}} y {{a}}", &b).as_deref(), Ok("x 1 y 1"));
    assert!(expand::fill("{{a}} {{b}}", &b).unwrap_err().contains("unknown hole"));
    assert!(expand::fill("none", &b).unwrap_err().contains("unused binding"));
    assert!(expand::fill("{{a", &b).is_err());
}

#[test]
fn pick_respects_the_caps_and_is_the_same_twice() {
    let faces: Vec<Face> = (0..60).map(|i| bare(&format!("{i:08}"))).collect();
    let run = |per, cap| {
        let class = |f: &Face| (f.oracle_id.parse::<u32>().unwrap() % 5).to_string();
        let p = expand::pick(faces.iter(), class, |_| true, per, cap);
        p.faces.iter().map(|f| f.oracle_id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(run(3, 500).len(), 15, "five classes of three");
    assert_eq!(run(3, 7).len(), 7);
    assert_eq!(run(3, 500), run(3, 500));
    // A refused card is counted, and the next one of its class takes the place.
    let mut seen = 0;
    let p = expand::pick(faces.iter(), |_| String::new(), |_| { seen += 1; seen % 2 == 0 }, 3, 500);
    assert_eq!((p.faces.len(), p.unsupported), (3, 3));
    for i in 0..12 {
        let (c, s) = expand::seats(i);
        assert!((1..=4).contains(&c) && (1..=4).contains(&s) && c != s, "case {i}");
    }
}

#[test]
fn two_expansions_of_every_template_give_the_same_bytes_shard_a() {
    let names: Vec<&str> = SPECS.iter().map(|s| s.name).collect();
    for want in "block-matrix short-pool sacrifice-cost x-symbols lifelink-once crewed-size flashback-exile untap-lock borrowed-permanent that-player repl-order repl-order-card layer-order layer-order-card pick-bounds damage-assign token-zone token-sac draw-sac tokens-fly life-zone mana-sac haste-grant discard-watch devotion-cost".split(' ') {
        assert!(names.contains(&want), "missing template {want:?} in {names:?}");
    }
    let Some(corpus) = corpus() else { return };
    for spec in SPECS {
        let (a, b) = ((spec.expand)(corpus), (spec.expand)(corpus));
        assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{}", spec.name);
        assert_eq!(a.cases, b.cases, "{}", spec.name);
        assert_eq!(a.unsupported, b.unsupported, "{}", spec.name);
    }
}

#[test]
fn each_template_passes_clean_and_fails_under_its_wrong_engine() {
    let Some(corpus) = corpus() else { return };
    let pin = pin();
    let hybrid: Vec<&str> =
        corpus.faces.iter().filter(|f| pool::hybrid(f)).map(|f| f.oracle_id.as_str()).collect();
    // The interaction templates have their own tests below, `discard-watch` and `devotion-cost` in their own files.
    let own =
        ["repl-order", "repl-order-card", "layer-order", "layer-order-card", "pick-bounds", "damage-assign", "discard-watch", "devotion-cost"];
    for spec in SPECS.iter().filter(|s| !own.contains(&s.name)) {
        let cases = (spec.expand)(corpus).cases;
        let clean = gx_scenario::template::run_cases(&cases[..3], &pin, Mutation::None);
        assert!(clean.iter().all(|v| *v == Verdict::Pass), "{}: {clean:?}", spec.name);
        for &wrong in spec.wrong {
            // The wrong engine may act only on cases that reach what it breaks.
            let reach: Vec<Case> = match wrong {
                Mutation::RealFlexPipsUnread => cases
                    .iter()
                    .filter(|c| hybrid.iter().any(|id| c.text.contains(id)))
                    .cloned()
                    .collect(),
                _ => cases.clone(),
            };
            let verdicts = gx_scenario::template::run_cases(&reach, &pin, wrong);
            let found = verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count();
            assert!(
                found > 0,
                "{} under {wrong:?}: every case still passes ({} run); it may act only on \
                 hand-written cards (docs/agents/do-not.md item 8)",
                spec.name,
                reach.len()
            );
            let misfits = verdicts.iter().filter(|v| matches!(v, Verdict::Misfit(_))).count();
            assert_eq!(misfits, 0, "{} under {wrong:?}: misfits", spec.name);
        }
    }
}

// The `repl-order` family reads no card: these tests run without the card data.

#[test]
fn the_fold_agrees_with_six_hand_worked_values() {
    use gx_scenario::template::interact::{Effect::{Add, Multiply, Prevent}, fold};
    // Worked from CR 616.1f and 614.5 by hand: each effect once, in the picked order.
    assert_eq!(fold(2, &[Multiply(2), Add(1)]), 5, "(2 x 2) + 1");
    assert_eq!(fold(2, &[Add(1), Multiply(2)]), 6, "(2 + 1) x 2");
    assert_eq!(fold(2, &[Prevent(1), Multiply(2)]), 2, "(2 - 1) x 2");
    assert_eq!(fold(2, &[Prevent(2), Add(1)]), 0, "0 is no event: the add never applies");
    assert_eq!(fold(2, &[Add(1), Prevent(2)]), 1, "(2 + 1) - 2");
    assert_eq!(fold(2, &[Multiply(3), Add(2), Prevent(1)]), 7, "((2 x 3) + 2) - 1");
}

#[test]
fn the_repl_order_family_is_the_same_twice_and_within_the_cap() {
    let a = interact::cases();
    assert_eq!(a, interact::cases());
    assert!(a.len() > 450 && a.len() <= expand::CAP, "{} cases", a.len());
    let mut names: Vec<&str> = a.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.len(), "a name is used twice");
}

#[test]
fn every_repl_order_case_passes_on_the_real_engine() {
    let cases = interact::cases();
    let verdicts = gx_scenario::template::run_cases(&cases, &pin(), Mutation::None);
    for (c, v) in cases.iter().zip(&verdicts) {
        assert_eq!(*v, Verdict::Pass, "{}", c.name);
    }
}

#[test]
fn each_repl_order_wrong_engine_fails_an_expected_fact() {
    let spec = SPECS.iter().find(|s| s.name == "repl-order").expect("spec");
    assert_eq!(spec.wrong.len(), 3);
    let cases = interact::cases();
    for &wrong in spec.wrong {
        let verdicts = gx_scenario::template::run_cases(&cases, &pin(), wrong);
        let found = verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count();
        assert!(found > 0, "{wrong:?}: every case still passes");
        // A wrong engine may also ask a pick the case does not expect: that case is a misfit.
    }
}

// The `layer-order` family reads no card either.

#[test]
fn the_layer_evaluator_agrees_with_hand_worked_cases() {
    use layers::{BLUE, CREATURE, ENCHANTMENT, FLYING, PRINTED, Part, RED, VIGILANCE, eval};
    // Worked from CR 613 by hand on a 2/2: layers, then sublayers, then timestamps.
    let pt = |a: &[Part]| eval(PRINTED, a).power * 10 + eval(PRINTED, a).toughness;
    assert_eq!(pt(&[Part::Pump(2, 1), Part::SetPt(1, 3)]), 34, "7b before 7c: 1/3 then +2/+1");
    assert_eq!(pt(&[Part::SetPt(5, 1), Part::SetPt(1, 3)]), 13, "two sets: the later wins");
    assert_eq!(pt(&[Part::SetPt(1, 3), Part::SetPt(5, 1)]), 51, "two sets: the later wins");
    assert_eq!(pt(&[Part::Switch, Part::Pump(2, 1), Part::Counters(2)]), 56, "6/5, switched in 7d");
    assert_eq!(pt(&[Part::Counters(2), Part::SetPt(1, 3)]), 35, "counters after a later set");
    let types = |a: &[Part]| eval(PRINTED, a).types;
    assert_eq!(types(&[Part::AddType(ENCHANTMENT), Part::SetType(CREATURE)]), CREATURE);
    assert_eq!(types(&[Part::SetType(CREATURE), Part::AddType(ENCHANTMENT)]), CREATURE | ENCHANTMENT);
    let kws = |a: &[Part]| eval(PRINTED, a).keywords;
    assert_eq!(kws(&[Part::Grant(FLYING), Part::LoseAll]), 0, "a later loss takes the grant");
    assert_eq!(kws(&[Part::LoseAll, Part::Grant(FLYING)]), FLYING, "a later grant stays");
    assert_eq!(kws(&[Part::Grant(FLYING), Part::Lose(FLYING)]), VIGILANCE, "a later loss of one");
    assert_eq!(kws(&[Part::Lose(FLYING), Part::Grant(FLYING)]), FLYING | VIGILANCE);
    let colours = |a: &[Part]| eval(PRINTED, a).colours;
    assert_eq!(colours(&[Part::AddColour(BLUE), Part::SetColour(RED)]), RED);
    assert_eq!(colours(&[Part::SetColour(RED), Part::AddColour(BLUE)]), RED | BLUE);
}

#[test]
fn the_layer_order_family_is_the_same_twice_and_within_the_cap() {
    let a = layers::cases();
    assert_eq!(a, layers::cases());
    assert!(a.len() > 400 && a.len() <= expand::CAP, "{} cases", a.len());
    let mut names: Vec<&str> = a.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.len(), "a name is used twice");
}

#[test]
fn every_layer_order_case_passes_on_the_real_engine() {
    let cases = layers::cases();
    let verdicts = gx_scenario::template::run_cases(&cases, &pin(), Mutation::None);
    for (c, v) in cases.iter().zip(&verdicts) {
        assert_eq!(*v, Verdict::Pass, "{}", c.name);
    }
}

#[test]
fn each_layer_order_wrong_engine_fails_an_expected_fact_and_misfits_nothing() {
    let spec = SPECS.iter().find(|s| s.name == "layer-order").expect("spec");
    let cases = layers::cases();
    for &wrong in spec.wrong {
        let verdicts = gx_scenario::template::run_cases(&cases, &pin(), wrong);
        let found = verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count();
        assert!(found > 0, "{wrong:?}: every case still passes");
        let misfits = verdicts.iter().filter(|v| matches!(v, Verdict::Misfit(_))).count();
        assert_eq!(misfits, 0, "{wrong:?}: misfits");
    }
}

// The `pick-bounds` family reads no card either.

#[test]
fn the_pick_formula_agrees_with_hand_worked_values() {
    use picks::{ANY, clamp, step};
    // Worked from CR 609.3 and 101.3 by hand: as many as possible, up to the maximum.
    assert_eq!(clamp(2, 2, 1), (1, 1), "exactly two of one: the one");
    assert_eq!(clamp(1, 2, 0), (0, 0), "nothing to pick: nothing asked");
    assert_eq!(clamp(0, ANY, 3), (0, 3), "any number of three: up to three");
    assert_eq!(step(1, 2, 3, 0), Some(false), "one to two of three: no done before a pick");
    assert_eq!(step(1, 2, 3, 1), Some(true), "after one pick: done, or a second");
    assert_eq!(step(1, 2, 3, 2), None, "two picked: the maximum, nothing more asked");
    assert_eq!(step(2, 2, 1, 1), None, "the only candidate picked: nothing left");
    assert_eq!(step(0, 1, 0, 0), None, "no candidate: no pick asked");
}

#[test]
fn the_search_bounds_agree_with_hand_worked_values() {
    use gx_scenario::template::search::bounds;
    use picks::{ANY, clamp, step};
    // Worked from CR 701.23b to 701.23d and 609.3 by hand.
    assert_eq!(bounds(true, 1), (0, 1), "a creature card: may find none");
    assert_eq!(bounds(false, 2), (2, 2), "two cards: must find both");
    assert_eq!(bounds(false, ANY), (0, ANY), "any number of cards: none is a number");
    let (min, max) = bounds(false, 2);
    assert_eq!(clamp(min, max, 1), (1, 1), "two cards of a one-card library: the one");
    assert_eq!(step(min, max, 3, 1), Some(false), "two of three, one found: no done");
    let (min, max) = bounds(true, 2);
    assert_eq!(step(min, max, 2, 0), Some(true), "two creature cards, both there: done at once");
}

#[test]
fn the_pick_bounds_family_is_the_same_twice_and_within_the_cap() {
    let a = all_pick_cases();
    assert_eq!(a, all_pick_cases());
    assert!(a.len() > 450 && a.len() <= expand::CAP, "{} cases", a.len());
    let mut names: Vec<&str> = a.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.len(), "a name is used twice");
}

/// Every `pick-bounds` case: permanent picks, hand discards, each-player picks, library searches
/// and looks.
fn all_pick_cases() -> Vec<Case> {
    picks::all()
}

/// The cases the engine fails on a rule fact: none since a cast skips a target place whose only
/// answer is `done`, as triggers do (#6281). A new finding is listed here with its issue.
const PICK_FINDINGS: &[&str] = &[];

#[test]
fn every_pick_bounds_case_passes_but_the_known_findings() {
    let cases = all_pick_cases();
    let verdicts = gx_scenario::template::run_cases(&cases, &pin(), Mutation::None);
    for (c, v) in cases.iter().zip(&verdicts) {
        if PICK_FINDINGS.contains(&c.name.as_str()) {
            assert!(matches!(v, Verdict::Finding(_)), "{} now passes: drop it from the list", c.name);
        } else {
            assert_eq!(*v, Verdict::Pass, "{}", c.name);
        }
    }
}

#[test]
fn each_pick_bounds_wrong_engine_fails_an_expected_fact() {
    let spec = SPECS.iter().find(|s| s.name == "pick-bounds").expect("spec");
    assert_eq!(spec.wrong.len(), 8);
    let cases: Vec<Case> =
        all_pick_cases().into_iter().filter(|c| !PICK_FINDINGS.contains(&c.name.as_str())).collect();
    for &wrong in spec.wrong {
        let verdicts = gx_scenario::template::run_cases(&cases, &pin(), wrong);
        let found = verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count();
        eprintln!("pick-bounds under {wrong:?}: {found} of {} cases fail a fact", cases.len());
        assert!(found > 0, "{wrong:?}: every case still passes");
    }
}

#[test]
fn the_hand_each_player_and_library_families_are_hit_by_the_wrong_engines() {
    let cases = all_pick_cases();
    let kills = |wrong, tag: &str| {
        let tagged: Vec<Case> = cases.iter().filter(|c| c.name.contains(tag)).cloned().collect();
        let verdicts = gx_scenario::template::run_cases(&tagged, &pin(), wrong);
        verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count()
    };
    // A discard picks as a permanent does: both list-shape wrong engines show on a hand.
    for wrong in [Mutation::PickOfferedAgain, Mutation::PickDoneEarly] {
        assert!(kills(wrong, "-hand-") > 0, "{wrong:?}: no hand case fails");
    }
    for wrong in [Mutation::PickOfferedAgain, Mutation::PickDoneEarly, Mutation::UpToDoneNotOffered] {
        eprintln!("each-player under {wrong:?}: {} cases fail a fact", kills(wrong, "-each-"));
    }
    // A search's and a look's choice is a pick list too; the search points break its bounds.
    for (wrong, tag) in [
        (Mutation::PickOfferedAgain, "-look-"),
        (Mutation::PickDoneEarly, "-look-"),
        (Mutation::PickOfferedAgain, "-search-"),
        (Mutation::SearchMustFind, "-search-quality-"),
        (Mutation::SearchQuantityMayFail, "-search-plain-"),
    ] {
        assert!(kills(wrong, tag) > 0, "{wrong:?}: no {tag} case fails");
    }
}

// The `damage-assign` family reads no card either.

#[test]
fn the_damage_ranges_agree_with_hand_worked_values() {
    use assign::{lethal, range};
    // Worked from CR 510.1c, 702.19b and 702.2c by hand.
    assert_eq!(lethal((3, 2), false), 1, "marked damage counts");
    assert_eq!(lethal((4, 0), true), 1, "deathtouch: 1 is lethal");
    assert_eq!(range(5, 3, false, true), (0, 5), "not last: any amount");
    assert_eq!(range(5, 3, true, false), (5, 5), "last, no trample: the rest");
    assert_eq!(range(5, 3, true, true), (3, 5), "last, trample, others lethal: lethal up");
    assert_eq!(range(2, 3, true, true), (2, 2), "less than lethal left: all of it");
}

#[test]
fn the_damage_assign_family_is_the_same_twice_and_within_the_cap() {
    let a = assign::cases();
    assert_eq!(a, assign::cases());
    assert!(a.len() > 150 && a.len() <= expand::CAP, "{} cases", a.len());
    let mut names: Vec<&str> = a.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.len(), "a name is used twice");
}

/// The cases the engine fails on a rule fact. A new finding is listed here with its issue.
const ASSIGN_FINDINGS: &[&str] = &[];

#[test]
fn every_damage_assign_case_passes_but_the_known_findings() {
    let cases = assign::cases();
    let verdicts = gx_scenario::template::run_cases(&cases, &pin(), Mutation::None);
    for (c, v) in cases.iter().zip(&verdicts) {
        if ASSIGN_FINDINGS.contains(&c.name.as_str()) {
            assert!(matches!(v, Verdict::Finding(_)), "{} now passes: drop it from the list", c.name);
        } else {
            assert_eq!(*v, Verdict::Pass, "{}", c.name);
        }
    }
}

#[test]
fn each_damage_assign_wrong_engine_fails_an_expected_fact() {
    let spec = SPECS.iter().find(|s| s.name == "damage-assign").expect("spec");
    assert_eq!(spec.wrong.len(), 2);
    let cases: Vec<Case> =
        assign::cases().into_iter().filter(|c| !ASSIGN_FINDINGS.contains(&c.name.as_str())).collect();
    for &wrong in spec.wrong {
        let verdicts = gx_scenario::template::run_cases(&cases, &pin(), wrong);
        let found = verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count();
        eprintln!("damage-assign under {wrong:?}: {found} of {} cases fail a fact", cases.len());
        assert!(found > 0, "{wrong:?}: every case still passes");
    }
}

#[test]
fn the_damage_assign_range_line_holds_on_the_real_engine_and_is_read() {
    let with: Vec<Case> = assign::cases().into_iter().filter(|c| c.text.contains("offered amount ")).collect();
    assert!(with.len() > 50, "{} cases state a range", with.len());
    let clean = gx_scenario::template::run_cases(&with, &pin(), Mutation::None);
    assert!(clean.iter().all(|v| *v == Verdict::Pass), "a range line fails on the real engine");
    // The line is read: a range one too wide fails on it (the single-attacker family cannot
    // tell the lethal-marked-only wrong engine apart, which needs a second attacker).
    let wide: Vec<Case> = with
        .iter()
        .take(8)
        .map(|c| {
            let at = c.text.find("offered amount ").expect("a range line") + "offered amount ".len();
            let end = at + c.text[at..].find("..").expect("a range") + 2;
            let hi: String = c.text[end..].chars().take_while(char::is_ascii_digit).collect();
            let bumped = format!("{}", hi.parse::<u32>().expect("number") + 1);
            let mut c = c.clone();
            c.text = format!("{}{}{}", &c.text[..end], bumped, &c.text[end + hi.len()..]);
            c
        })
        .collect();
    let v = gx_scenario::template::run_cases(&wide, &pin(), Mutation::None);
    assert!(v.iter().all(|v| matches!(v, Verdict::Finding(m) if m.contains("amounts"))), "{v:?}");
}

// `repl-order-card` plays real cards: the reader's review runs anywhere, the family needs the data.

fn printed_face(abilities: &[(&str, &str)]) -> Face {
    let ab = |(k, v): &(&str, &str)| gx_scenario::template::face::Ab {
        kind: k.to_string(),
        value: gx_front::json::parse(v.as_bytes()).expect("json"),
    };
    Face { abilities: abilities.iter().map(ab).collect(), ..Face::default() }
}

#[test]
fn the_card_reader_takes_each_number_from_the_printed_record() {
    use gx_scenario::template::interact::Effect;
    use gx_scenario::template::repl_card::{To, printed};
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let gain = format!(
        r#"{{"active":"Battlefield","event":{{"Player":{{"event":"GainLife","players":{you}}}}},"body":{{"instructions":[{{"args":{{"operation":{{"kind":"ModifyEvent","args":{{"change":"Cancel"}}}}}}}},{{"args":{{"operation":{{"kind":"GainLife","args":{{"players":{you},"amount":{{"kind":"Multiply","args":[{{"kind":"Constant","args":3}},{{"kind":"EventAmount"}}]}}}}}}}}}}]}}}}"#
    );
    let p = printed(&printed_face(&[("Replacement", &gain), ("Keyword", "null")])).expect("reads");
    assert_eq!((p.damage, p.effect, p.to), (false, Effect::Multiply(3), To::You));
    // Another ability that could move life refuses the card: it is counted, not guessed.
    assert_eq!(printed(&printed_face(&[("Replacement", &gain), ("Triggered", "null")])), None);
    let dmg = r#"{"active":"Battlefield","event":{"Damage":{"kind":"Any","source_kind":"Any","sources":{"kind":"Any"},"recipients":{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}}},"body":{"instructions":[{"args":{"operation":{"args":{"change":{"PreventDamage":{"UpTo":{"kind":"Constant","args":2}}}}}}}]}}"#;
    let p = printed(&printed_face(&[("Replacement", dmg)])).expect("reads");
    assert_eq!((p.damage, p.effect, p.yours, p.to), (true, Effect::Prevent(2), false, To::Opponents));
    // Combat damage only never meets a spell's damage.
    assert_eq!(printed(&printed_face(&[("Replacement", &dmg.replace(r#""kind":"Any","source"#, r#""kind":"Combat","source"#))])), None);
    let plus = dmg.replace(r#"{"PreventDamage":{"UpTo":{"kind":"Constant","args":2}}}"#, r#"{"SetAmount":{"kind":"Add","args":[{"kind":"EventAmount"},{"kind":"Constant","args":1}]}}"#);
    assert_eq!(printed(&printed_face(&[("Replacement", &plus)])).map(|p| p.effect), Some(Effect::Add(1)));
}

/// Cards whose cases fail a printed fact on the real engine, by the head of the Oracle id. None
/// now; a finding is listed only after a hand-written scenario reproduces it (#6378).
const REPL_CARD_FINDINGS: &[&str] = &[];

fn repl_card_cases() -> Option<Vec<Case>> {
    Some(gx_scenario::template::repl_card::expand_repl_order_card(corpus()?).cases)
}

#[test]
fn the_repl_order_card_family_is_the_same_twice_and_names_cards_by_id_only() {
    let Some(corpus) = corpus() else { return };
    let expand = gx_scenario::template::repl_card::expand_repl_order_card;
    let (a, b) = (expand(corpus), expand(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for kind in ["-gain-life-", "-damage-"] {
        assert!(a.cases.iter().any(|c| c.name.contains(kind)), "no {kind} case");
    }
    let mut names: Vec<&str> = a.cases.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.cases.len(), "a name is used twice");
    for c in &a.cases {
        let defs = c.text.lines().filter(|l| l.starts_with("def "));
        assert!(defs.into_iter().all(|l| l.starts_with("def \"Gen ") && l.contains("\" oracle ")), "{}", c.text);
    }
}

#[test]
fn every_repl_order_card_case_passes_but_the_known_findings() {
    let Some(cases) = repl_card_cases() else { return };
    let verdicts = gx_scenario::template::run_cases(&cases, &pin(), Mutation::None);
    for (c, v) in cases.iter().zip(&verdicts) {
        if REPL_CARD_FINDINGS.iter().any(|id| c.text.contains(&format!(" oracle {id}"))) {
            assert!(matches!(v, Verdict::Finding(_)), "{} now passes: drop its card from the list", c.name);
        } else {
            assert_eq!(*v, Verdict::Pass, "{}", c.name);
        }
    }
}

#[test]
fn each_repl_order_card_wrong_engine_fails_an_expected_fact_shard_a() {
    let Some(cases) = repl_card_cases() else { return };
    let spec = SPECS.iter().find(|s| s.name == "repl-order-card").expect("spec");
    let cases: Vec<Case> = cases
        .into_iter()
        .filter(|c| !REPL_CARD_FINDINGS.iter().any(|id| c.text.contains(&format!(" oracle {id}"))))
        .collect();
    for &wrong in spec.wrong {
        let verdicts = gx_scenario::template::run_cases(&cases, &pin(), wrong);
        let found = verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count();
        assert!(found > 0, "{wrong:?}: every case still passes ({} run)", cases.len());
    }
}

// `layer-order-card` plays real cards: the reader's review runs anywhere, the family needs the data.

#[test]
fn the_layer_card_reader_takes_each_change_from_the_printed_record() {
    use gx_scenario::template::layer_card::{Eff, Reach, printed};
    let you = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let other = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}"#;
    let st = |filter: &str, changes: &str| {
        format!(r#"{{"kind":"Ordinary","affected":{{"Objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{filter}}}}}}},"changes":[{changes}]}}"#)
    };
    let pump = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":-1}}}"#;
    let grant = r#"{"kind":"GrantKeyword","args":{"kind":"DoubleStrike"}}"#;
    let mine = st(&format!(r#"{{"kind":"AllOf","args":[{creature},{you},{other}]}}"#), &format!("{pump},{grant}"));
    let p = printed(&printed_face(&[("Static", &mine), ("Activated", "null")])).expect("reads");
    assert_eq!(p.effs, [Eff::Pump(1, -1), Eff::Grant("double-strike".into())]);
    assert_eq!((p.reach, p.other), (Reach::You, true));
    // Another ability that could act as the card moves refuses the card: counted, not guessed.
    assert_eq!(printed(&printed_face(&[("Static", &mine), ("Triggered", "null")])), None);
    // A filter beyond creatures, whose controller and "other", is refused.
    let goblins = st(&format!(r#"{{"kind":"AllOf","args":[{creature},{{"kind":"Subtype","args":"Goblin"}}]}}"#), pump);
    assert_eq!(printed(&printed_face(&[("Static", &goblins)])), None);
    let all = r#"{"kind":"RemoveAllAbilities"},{"kind":"SetBasePowerToughness","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}},{"kind":"LosesAbility","args":{"kind":"Term","args":{"family":"CheckHasable","form":"Flying","operands":[]}}},{"kind":"Colors","args":{"mode":"Set","colors":["Black"]}}"#;
    let p = printed(&printed_face(&[("Static", &st(creature, all))])).expect("reads");
    assert_eq!(p.effs, [Eff::LoseAll, Eff::SetPt(1, 1), Eff::Lose("flying".into()), Eff::Colour(true, 4)]);
    assert_eq!((p.reach, p.other), (Reach::All, false));
    // A keyword with a parameter, and a number that is not a constant, are refused.
    let ward = r#"{"kind":"GrantKeyword","args":{"kind":"Ward","args":{}}}"#;
    assert_eq!(printed(&printed_face(&[("Static", &st(creature, ward))])), None);
    let count = pump.replace(r#"{"kind":"Constant","args":1}"#, r#"{"kind":"Count","args":1}"#);
    assert_eq!(printed(&printed_face(&[("Static", &st(creature, &count))])), None);
}

/// Cards whose cases fail a printed fact on the real engine, by the head of the Oracle id. None
/// now; a finding is listed only after a hand-written scenario reproduces it (#6378).
const LAYER_CARD_FINDINGS: &[&str] = &[];

fn layer_card_cases() -> Option<&'static [Case]> {
    static C: OnceLock<Vec<Case>> = OnceLock::new();
    let corpus = corpus()?;
    Some(C.get_or_init(|| gx_scenario::template::layer_card::expand_layer_order_card(corpus).cases))
}

#[test]
fn the_layer_order_card_family_is_the_same_twice_and_names_cards_by_id_only() {
    let Some(corpus) = corpus() else { return };
    let expand = gx_scenario::template::layer_card::expand_layer_order_card;
    let (a, b) = (expand(corpus), expand(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    let mut names: Vec<&str> = a.cases.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.cases.len(), "a name is used twice");
    // Some pairs arrive in both orders: a timestamp decides them (CR 613.7).
    let flip = |n: &str| {
        let ids: Vec<&str> = n.rsplitn(3, '-').take(2).collect();
        format!("tpl-layer-order-card-{}-{}", ids[0], ids[1])
    };
    assert!(a.cases.iter().any(|c| names.binary_search(&flip(&c.name).as_str()).is_ok()), "no pair in both orders");
    for c in &a.cases {
        let defs = c.text.lines().filter(|l| l.starts_with("def "));
        assert!(defs.into_iter().all(|l| l.starts_with("def \"Gen ") && l.contains("\" oracle ")), "{}", c.text);
    }
}

#[test]
fn every_layer_order_card_case_passes_but_the_known_findings() {
    let Some(cases) = layer_card_cases() else { return };
    let verdicts = gx_scenario::template::run_cases(cases, &pin(), Mutation::None);
    for (c, v) in cases.iter().zip(&verdicts) {
        if LAYER_CARD_FINDINGS.iter().any(|id| c.text.contains(&format!(" oracle {id}"))) {
            assert!(matches!(v, Verdict::Finding(_)), "{} now passes: drop its card from the list", c.name);
        } else {
            assert_eq!(*v, Verdict::Pass, "{}", c.name);
        }
    }
}

#[test]
fn each_layer_order_card_wrong_engine_fails_an_expected_fact_shard_a() {
    let Some(cases) = layer_card_cases() else { return };
    let spec = SPECS.iter().find(|s| s.name == "layer-order-card").expect("spec");
    let cases: Vec<Case> = cases
        .iter()
        .filter(|c| !LAYER_CARD_FINDINGS.iter().any(|id| c.text.contains(&format!(" oracle {id}"))))
        .cloned()
        .collect();
    for &wrong in spec.wrong {
        let verdicts = gx_scenario::template::run_cases(&cases, &pin(), wrong);
        let found = verdicts.iter().filter(|v| matches!(v, Verdict::Finding(_))).count();
        assert!(found > 0, "{wrong:?}: every case still passes ({} run)", cases.len());
        let misfits = verdicts.iter().filter(|v| matches!(v, Verdict::Misfit(_))).count();
        assert_eq!(misfits, 0, "{wrong:?}: misfits");
    }
}

/// Every eligible scenario with its seats turned by one, not the sample: run once per batch,
/// `cargo test -p gx-scenario --test tests -- --ignored every_eligible_scenario_turned`.
#[test]
#[ignore = "the closing round of a batch"]
fn every_eligible_scenario_turned() {
    let root = ledger::root().expect("repo root");
    let pin = pin();
    let passes = |t: &str| judge(&case(t), &pin, &mut CoreEngine::new()) == Verdict::Pass;
    let failed = run::par_map(&run::files(&root), run::threads(), |p| {
        let text = std::fs::read_to_string(p).expect("read");
        let sc = dsl::parse(&text).ok()?;
        eligible(&sc, &text, Relation::Rotate(1)).ok()?;
        // A scenario that fails as written is the corpus's to report.
        (!passes(&rotate(&text, 1)) && passes(&text)).then(|| p.display().to_string())
    });
    let failed: Vec<String> = failed.into_iter().flatten().collect();
    assert!(failed.is_empty(), "differ with the seats turned: {failed:#?}");
}
