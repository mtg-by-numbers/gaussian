//! `CoreEngine` after the scenario engine's review (docs/hld/16-scenarios.md
//! "The run loop", "gaussian implements
//! `Engine`"; D6 rollback, D20 physical fields).

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::engine::Counts;
use gx_scenario::run::{self, CoreEngine, Outcome};
use gx_state::event::{Event, EventKind};
use gx_state::journal::FullLog;

fn go(setup: &str, body: &str) -> Outcome {
    let text =
        format!("scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\n{setup}\n{body}");
    let sc = dsl::parse(&text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &Pin::parse("119.5\n"), &mut CoreEngine::new())
}

/// F5: a setup refusal fails at its own line, not line 0 (16: "a refused
/// action or setup is a `fail` at its line"). F11: an exiled card has no
/// controller (CR 108.4a), so `controller` there is refused.
#[test]
fn a_setup_refusal_carries_its_line() {
    let o = go(
        "turn p1 main1\ncard p1 exile \"Spare Card\" controller p2",
        "[expect]\nlife p1 20\n",
    );
    let Outcome::Fail(ps) = o else {
        panic!("{o:?}")
    };
    // Lines: scenario, cites, source, seats, [setup], turn, card.
    assert_eq!(ps.first().map(|p| p.line), Some(7), "{ps:?}");
}

/// F11: exile and the command zone count what the seat owns (CR 108.4a).
#[test]
fn exile_counts_by_owner() {
    let o = go(
        "turn p1 main1\ncard p2 battlefield \"Spare Card\" as @s controller p1",
        "[actions]\np1 op MOVE @s exile\n[expect]\ncount p2 exile 1\ncount p1 exile 0\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// F6: rolled-back rows leave the counts (D6; CR 734.1).
#[test]
fn counts_roll_back_to_a_mark() {
    let mut c = Counts::default();
    c.append(&Event::new(EventKind::Draw, 0));
    let m = c.mark();
    c.append(&Event::new(EventKind::Draw, 0));
    c.append(&Event::new(EventKind::GainLife, 0));
    assert_eq!(c.of(EventKind::Draw as u8), 2);
    assert_eq!(c.restore(m), Ok(()));
    assert_eq!(c.of(EventKind::Draw as u8), 1);
    assert_eq!(c.of(EventKind::GainLife as u8), 0);
    let ahead = c.mark();
    assert_eq!(c.restore(m), Ok(()));
    assert!(c.check(ahead).is_ok(), "the same tail checks");
    let mut later = Counts::default();
    later.append(&Event::new(EventKind::Draw, 0));
    assert!(c.check(later.mark()).is_ok());
    later.append(&Event::new(EventKind::Draw, 0));
    assert!(c.check(later.mark()).is_err(), "a mark past the tail");
}

/// F10: two copies of one stub card are told apart by their setup slots.
#[test]
fn two_copies_of_a_stub_are_two_cards() {
    let o = go(
        "turn p1 main1\ncard p1 battlefield \"Stub Gain Plus One\" as @g1\n\
         card p1 battlefield \"Stub Gain Plus One\" as @g2",
        "[actions]\np1 op MOVE @g2 graveyard\n[expect]\nzone @g2 graveyard\nzone @g1 battlefield\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// F12: an empty library shuffles without a tape result (one order only).
#[test]
fn an_empty_library_shuffles_without_a_result() {
    let o = go(
        "turn p1 main1",
        "[actions]\np1 op SHUFFLE p1\n[expect]\ncount p1 library 0\ntape-empty\n",
    );
    assert_eq!(o, Outcome::Pass);
}

/// A `start game` duel: starting life is set once,
/// 20 from the Standard row that `duel` names (CR 103.4, 119.1), not gained;
/// a handle bound at the start still resolves after the deal's shuffle; and
/// an unknown format is refused rather than read as Commander.
#[test]
fn start_game_sets_life_once_and_binds_handles_after_the_deal() {
    let text = "scenario t\ncites 103.4\nsource cr-rule 103.4\nseats 2\nformat duel\nstart game\n\
        [setup]\ncard p1 library \"Moss Plot\" as @m\ncard p1 library \"Moss Plot\" x 7\ncard p2 library \"Tide Shoal\" x 8\n\
        tape seating p1\ntape shuffle p1 1 2 3 4 5 6 7 8\ntape shuffle p2 1 2 3 4 5 6 7 8\n\
        [expect]\nlife p1 20\nlife p2 20\nlive @m\ndecision p1 mulligan\n";
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    let o = run::run(&sc, &Pin::parse("103.4\n"), &mut CoreEngine::new());
    assert_eq!(o, Outcome::Pass);
    let bad = text.replace("format duel", "format nowhere");
    let sc = dsl::parse(&bad).unwrap_or_else(|p| panic!("parse: {p:?}"));
    let o = run::run(&sc, &Pin::parse("103.4\n"), &mut CoreEngine::new());
    assert!(matches!(o, Outcome::Fail(_)), "{o:?}");
}

/// A counter kind that nothing names is a misspelling (#7019): the line fails and
/// says so, for a count of 0 too. A kind the setup names itself is known.
#[test]
fn an_unnamed_counter_kind_fails_its_line() {
    let of = |flag: &str, line: &str| {
        go(
            &format!("turn p1 main1\ncard p1 battlefield \"Spare Card\" as @s{flag}"),
            &format!("[expect]\ncounter @s {line}\n"),
        )
    };
    for n in [0, 1] {
        let o = of("", &format!("p1p1 {n}"));
        let Outcome::Fail(ps) = o else {
            panic!("{o:?}")
        };
        assert!(
            ps.iter().any(|p| p.msg.contains("no counter is named")),
            "{ps:?}"
        );
    }
    assert_eq!(of("", "+1/+1 0"), Outcome::Pass);
    assert_eq!(of(" counter pebble 2", "pebble 2"), Outcome::Pass);
}
