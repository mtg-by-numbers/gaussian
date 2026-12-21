//! The `first-upkeep` template (docs/hld/16-scenarios.md, "Interaction templates"; #6647):
//! the model of a first upkeep it expects from, and its cases on the real engine and on each
//! of its wrong engines.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::Corpus;
use gx_scenario::template::first_upkeep::{self as fu, Place, Play};
use gx_scenario::template::{Case, Verdict, expand, run_cases};
use std::sync::OnceLock;

#[test]
fn only_the_first_turn_a_player_begins_has_their_first_upkeep_and_only_in_the_command_zone() {
    let play = |owner, start, begun, place| Play { owner, start, begun, place };
    // The seat after the one whose turn is ending begins a turn next; the same seat, last.
    assert_eq!(play(2, 1, 0, Place::Command).turns_away(), 1);
    assert_eq!(play(1, 2, 0, Place::Command).turns_away(), 3);
    assert_eq!(play(3, 3, 0, Place::Command).turns_away(), 4);
    for p in fu::plays() {
        assert_eq!(p.fires(), p.place == Place::Command && p.begun == 0, "{p:?}");
        // The seat whose turn is ending has begun it: it is never an owner with no turn.
        assert!(p.owner != p.start || p.begun > 0, "{p:?}");
        // With the turns of every seat together no upkeep here is the first of the game.
        assert!(!p.fires_by_game_turn(), "{p:?}");
    }
    assert_eq!(fu::plays().count(), 4 * 4 * 3 * 2 - 4 * 2);
    for way in [Place::Command, Place::Field] {
        for owner in 1..=4 {
            let first = fu::plays().filter(|p| p.owner == owner && p.place == way && p.begun == 0);
            assert_eq!(first.count(), 3, "seat {owner} {way:?}: a first upkeep from each other seat's turn");
        }
    }
}

/// The template reads no card data, but its expander is handed the release like every
/// other: `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_first_upkeep: no .cards/oracle-grammar; skipped");
    }
    c.as_ref()
}

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

fn cases() -> Vec<Case> {
    fu::expand_first_upkeep(corpus().expect("card data")).cases
}

/// The subjects' plays with their case names, in case order.
fn named() -> Vec<(String, Play)> {
    let subjects = fu::SUBJECTS.iter();
    subjects
        .flat_map(|(label, _)| fu::plays().map(move |p| (format!("tpl-first-upkeep-{label}-{}", p.form()), p)))
        .collect()
}

#[test]
fn the_family_is_the_same_twice_covers_every_play_and_passes() {
    let Some(corpus) = corpus() else { return };
    let (a, b) = (fu::expand_first_upkeep(corpus), fu::expand_first_upkeep(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    // Every subject is played by every owner, from every start, with every count of turns
    // begun, in both places.
    let want: Vec<String> = named().into_iter().map(|(n, _)| n).collect();
    let got: Vec<String> = a.cases.iter().map(|c| c.name.clone()).collect();
    assert_eq!(got, want);
    let verdicts = run_cases(&a.cases, &pin(), Mutation::None);
    for (c, v) in a.cases.iter().zip(&verdicts) {
        assert_eq!(*v, Verdict::Pass, "{}", c.name);
    }
}

/// The names of the cases `wrong` fails at an `[expect]` fact; any other verdict but a pass
/// (an error, a misfit) fails the test.
fn found(wrong: Mutation) -> Vec<String> {
    let cases = cases();
    let verdicts = run_cases(&cases, &pin(), wrong);
    let mut out = Vec::new();
    for (c, v) in cases.iter().zip(&verdicts) {
        match v {
            Verdict::Pass => {}
            Verdict::Finding(_) => out.push(c.name.clone()),
            other => panic!("{wrong:?} on {}: {other:?}", c.name),
        }
    }
    out
}

#[test]
fn each_wrong_engine_fails_exactly_the_cases_of_its_mistake() {
    if corpus().is_none() {
        return;
    }
    let names = |want: &dyn Fn(Play) -> bool| -> Vec<String> {
        named().into_iter().filter(|(_, p)| want(*p)).map(|(n, _)| n).collect()
    };
    // No test on the row: a first upkeep triggers again at the next, and a later upkeep
    // triggers as a first one. Every case with the card in the command zone.
    let every = names(&|p| p.place == Place::Command);
    assert!(!every.is_empty());
    assert_eq!(found(Mutation::FirstUpkeepIsEveryUpkeep), every);
    // The turns of all the seats together: the seat whose turn is ending has begun one, so
    // every first upkeep is missed.
    let game_turn = names(&|p| p.fires() != p.fires_by_game_turn());
    assert!(!game_turn.is_empty());
    assert_eq!(found(Mutation::FirstUpkeepReadsTheGameTurn), game_turn);
}
