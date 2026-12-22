//! Scenarios that pass the corpus check and yet prove less than they say.
//!
//! Every scenario must pass on the real engine (a `not-impl` run stops early and
//! proves nothing), and something must be checked after its last action, or that
//! action could do anything. The known gaps are [`KNOWN`]; the list only shrinks.

use gx_scenario::{dsl, run};

/// What a scenario leaves unproven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gap {
    /// Its run on the real engine ends as anything but a pass.
    NotPass,
    /// No `[expect]` fact follows its last action.
    NoLastCheck,
}
use Gap::{NoLastCheck, NotPass};

/// The known gaps: the path under `scenarios/`, the gap and its issue. Repair
/// the scenario and delete its line; never add one.
#[rustfmt::skip]
const KNOWN: &[(&str, Gap, u32)] = &[
    ("101/each-player-chooses-in-turn-order-from-the-active-seat-not-the-first-seat.scn", NoLastCheck, 6691),
    ("106/mana-barred-from-spells-pays-an-ability-beside-mana-of-a-chosen-type.scn", NoLastCheck, 6691),
    ("508/a-real-planeswalker-makes-the-targets-creatures-attack-it-next-turn.scn", NoLastCheck, 6691),
    ("509/a-block-restriction-reads-the-attackers-power.scn", NoLastCheck, 6691),
    ("509/a-static-forbids-only-the-blockers-it-names.scn", NoLastCheck, 6691),
    ("509/a-static-over-every-controllers-creatures-forbids-blockers.scn", NoLastCheck, 6691),
    ("509/an-aura-forbids-blockers-of-the-creature-it-enchants.scn", NoLastCheck, 6691),
    ("509/cant-be-blocked-by-more-than-one.scn", NoLastCheck, 6691),
    ("509/cant-be-blocked-by-small-creatures.scn", NoLastCheck, 6691),
    ("602/a-real-graveyard-ability-needs-your-commander-on-the-battlefield.scn", NoLastCheck, 6691),
    ("607/a-choice-on-the-front-face-is-read-by-the-back-face.scn", NoLastCheck, 6691),
    ("607/a-copy-of-a-chosen-ability-has-no-choice-to-read.scn", NoLastCheck, 6691),
    ("702/protection-and-a-prevention-shield-are-ordered-by-the-controller.scn", NotPass, 3482),
    ("702/protection-from-the-chosen-type.scn", NoLastCheck, 6691),
];

/// The most lines [`KNOWN`] may have: lower it with each line deleted.
const MOST: usize = 14;

/// Whether the run stopped for want of the card data: a clean checkout has none, and the
/// gate sets `GX_ORACLE_REQUIRE`, which turns this into a failed run.
fn no_card_data(outcome: &run::Outcome) -> bool {
    matches!(outcome, run::Outcome::NotImpl(ps)
        if ps.iter().any(|p| p.msg.contains("oracle def: no card data")))
}

/// The gaps of one scenario, each with what the reader needs to repair it.
fn gaps(outcome: &run::Outcome, sc: &dsl::Scenario) -> Vec<(Gap, String)> {
    let mut out = Vec::new();
    if *outcome != run::Outcome::Pass && !no_card_data(outcome) {
        out.push((NotPass, format!("{outcome:?}")));
    }
    let last = sc
        .steps
        .iter()
        .rev()
        .find(|s| !matches!(s.item, dsl::Step::Tape(_)));
    if let Some(s) = last
        && matches!(s.item, dsl::Step::Act(_))
    {
        out.push((
            NoLastCheck,
            format!("line {}: nothing is checked after this action", s.line),
        ));
    }
    out
}

/// Gaps not in `known`, and lines of `known` whose gap is gone.
fn problems(found: &[(String, Gap, String)], known: &[(&str, Gap, u32)]) -> Vec<String> {
    let new = found
        .iter()
        .filter(|(p, g, _)| !known.iter().any(|(k, h, _)| k == p && h == g))
        .map(|(p, g, why)| format!("scenarios/{p}: {g:?}: {why}"));
    let gone = known
        .iter()
        .filter(|(k, h, _)| !found.iter().any(|(p, g, _)| k == p && h == g))
        .map(|(k, h, i)| {
            format!("scenarios/{k}: {h:?} (#{i}) no longer happens; delete its line, lower MOST")
        });
    new.chain(gone).collect()
}

#[test]
fn every_scenario_passes_and_checks_its_last_action() {
    let (root, _, raw) = super::clean_corpus();
    let mut found = Vec::new();
    for r in raw {
        let text = std::fs::read_to_string(root.join(&r.path)).expect("read scenario");
        let sc = dsl::parse(&text).expect("parses");
        let path = r.path.strip_prefix("scenarios/").unwrap_or(&r.path);
        found.extend(
            gaps(&r.outcome, &sc)
                .into_iter()
                .map(|(g, why)| (path.to_string(), g, why)),
        );
    }
    if raw.iter().any(|r| no_card_data(&r.outcome)) {
        eprintln!("proves: no card data; the scenarios with real cards are not judged");
    }
    let p = problems(&found, KNOWN);
    assert!(
        p.is_empty(),
        "scenarios that prove less than they say:\n{}",
        p.join("\n")
    );
    assert_eq!(
        KNOWN.len(),
        MOST,
        "KNOWN only shrinks: repair the scenario instead"
    );
}

fn scn(body: &str) -> dsl::Scenario {
    dsl::parse(&format!(
        "scenario t\ncites 603.2\nsource cr-rule 603.2\nseats 2\n[setup]\nturn p1 main1\npriority p1\n\n{body}\n"
    ))
    .expect("parses")
}

#[test]
fn a_new_gap_fails_and_a_repaired_one_leaves_the_list() {
    let open = scn("[expect]\nlife p1 20\n[actions]\np1 pass");
    let shut = scn("[actions]\np1 pass\n[expect]\nlife p1 20");
    let stopped = run::Outcome::NotImpl(vec![dsl::Problem {
        line: 9,
        msg: "stopped".into(),
    }]);
    let kinds = |o: &run::Outcome, s| gaps(o, s).into_iter().map(|g| g.0).collect::<Vec<_>>();
    assert_eq!(kinds(&run::Outcome::Pass, &shut), []);
    assert_eq!(kinds(&run::Outcome::Pass, &open), [NoLastCheck]);
    assert_eq!(kinds(&run::Outcome::Dry, &shut), [NotPass]);
    assert_eq!(kinds(&stopped, &open), [NotPass, NoLastCheck]);
    let bare = run::Outcome::NotImpl(vec![dsl::Problem {
        line: 0,
        msg: "oracle def: no card data (.cards/oracle-grammar)".into(),
    }]);
    assert_eq!(kinds(&bare, &shut), []);

    let found = [("603/t.scn".to_string(), NotPass, String::new())];
    assert_eq!(problems(&found, &[]).len(), 1);
    assert!(problems(&found, &[("603/t.scn", NotPass, 1)]).is_empty());
    assert_eq!(problems(&found, &[("603/t.scn", NoLastCheck, 1)]).len(), 2);
    assert_eq!(problems(&[], &[("603/t.scn", NotPass, 1)]).len(), 1);
}
