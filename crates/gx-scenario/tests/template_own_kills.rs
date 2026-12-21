//! A template's own wrong engines (docs/hld/16-scenarios.md, "Engine points"; #6485): a variant
//! that only a template's `Spec::wrong` names, with no `ALL` or `SCOPED` row, has no tracked
//! scenario behind it, so this file is what proves it can still be caught: one of that
//! template's cases passes on the real engine and fails under it at an `[expect]` fact, as
//! `gx-template --kills` counts a kill. A refusal (a misfit) is not a kill.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::Corpus;
use gx_scenario::template::{Case, SPECS, Spec, Verdict, run_cases};

/// Each template-only variant beside the template that names it.
fn template_only() -> Vec<(&'static Spec, Mutation)> {
    let registered: Vec<Mutation> = (Mutation::all().map(|(m, _)| m))
        .chain(Mutation::scoped().map(|(m, _, _)| m))
        .collect();
    (SPECS.iter())
        .flat_map(|s| s.wrong.iter().filter(|m| !registered.contains(m)).map(move |&m| (s, m)))
        .collect()
}

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

/// The first case `wrong` kills: it fails at an `[expect]` fact under `wrong` and passes on the
/// real engine. Each case is judged alone, so the search stops at the first kill.
fn first_kill<'a>(cases: &'a [Case], pin: &ledger::Pin, wrong: Mutation) -> Option<&'a Case> {
    cases.iter().find(|c| {
        let one = std::slice::from_ref(*c);
        matches!(run_cases(one, pin, wrong)[..], [Verdict::Finding(_)])
            && run_cases(one, pin, Mutation::None) == [Verdict::Pass]
    })
}

#[test]
fn every_template_only_wrong_engine_is_killed_by_its_template() {
    let own = template_only();
    let Some(corpus) = Corpus::open().expect("release opens") else {
        eprintln!("template_own_kills: no .cards/oracle-grammar; skipped (template-only wrong engines unchecked: {})", own.len());
        return;
    };
    let pin = pin();
    for (spec, wrong) in own {
        let cases = (spec.expand)(&corpus).cases;
        let kill = first_kill(&cases, &pin, wrong);
        assert!(
            kill.is_some(),
            "{wrong}: named only by template {} and killed by none of its {} cases",
            spec.name,
            cases.len()
        );
    }
}

/// The list is the template-only variants, and today it holds the points of `token-zone`, `token-sac`, `draw-sac`, `tokens-fly`, `life-zone`, `mana-sac` and `haste-grant`.
#[test]
fn a_template_only_variant_is_named_by_a_template_and_has_no_ledger_row() {
    let own = template_only();
    for (name, want) in [("token-zone", Mutation::TokenLeavingCeasesAtOnce), ("token-sac", Mutation::CostSacrificedTokenSkipsDying), ("draw-sac", Mutation::ReplacedEmptyDrawEndsDraws), ("tokens-fly", Mutation::TokenFlyingUnreadInBlocks), ("life-zone", Mutation::ZeroLifeWaitsForEmptyStack), ("mana-sac", Mutation::ManaSacrificeDeathUnheard), ("haste-grant", Mutation::TakenHasteUnread)] {
        assert!(own.iter().any(|(s, m)| s.name == name && *m == want), "{name}: {:?}",
            own.iter().map(|(s, m)| (s.name, m.to_string())).collect::<Vec<_>>());
    }
    for (_, m) in &own {
        assert!(Mutation::all().all(|(r, _)| r != *m) && Mutation::scoped().all(|(r, _, _)| r != *m), "{m}");
    }
}
