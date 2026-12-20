//! The rule-wide wrong engine `OncePerTurnDropped` (CR 602.5b) drops the same
//! use limits from a real card's compile (its `once-per-turn-dropped` toggle,
//! `gx-compile::layout::abilities`) as from a scenario-language card
//! (`program::words::cost_legs`): once each turn, once ever, and a most uses
//! each turn, a constant or a count (`spell_legs::MAX_PER_COUNT`). Were they to
//! differ, a real-card scenario could not fail under the engine where a
//! scenario-language one does, and could not cite 602.5b. Hand-built IR and
//! def lines, no card data.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::ir::ability::{Ability, ActCond, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_front::ir::value::Value;
use gx_prog::spell::leg;
use gx_prog::spell_legs;
use gx_scenario::dsl;
use gx_scenario::run::engine::{Mutation, ScenarioProgram};
use gx_view::ce::part::Program;
use std::collections::BTreeSet;

/// The use-limit leg kinds (CR 602.5b).
const LIMITS: [u8; 3] = [leg::ONCE_PER_TURN, spell_legs::ONCE_EVER, spell_legs::MAX_PER_TURN];

fn engine() -> Mutation {
    Mutation::by_name("OncePerTurnDropped").expect("the engine is registered")
}

fn limit_kinds<'a>(legs: impl IntoIterator<Item = &'a gx_prog::spell::Leg>) -> BTreeSet<u8> {
    legs.into_iter().map(|l| l.kind).filter(|k| LIMITS.contains(k)).collect()
}

/// The use-limit leg kinds of a scenario-language card with one ability per
/// limit word, as `m` compiles it.
fn scenario_kinds(m: Mutation) -> BTreeSet<u8> {
    let text = "scenario t\ncites 602.5b\nsource cr-rule 602.5b\nseats 2\n\
        def \"Limited\" creature 1/1 \
        activated {0} \"RET\" once-each-turn \
        activated {0} \"RET\" once-ever \
        activated {0} \"RET\" max-per-turn 3\n[setup]\n";
    let sc = dsl::parse(text).expect("the def parses");
    let defs: Vec<_> = sc.defs.iter().map(|s| &s.item).collect();
    let mut prog = ScenarioProgram::new(&defs, m).expect("the program builds");
    prog.bind(1, 0).expect("binds");
    let mut out = BTreeSet::new();
    for i in 0..3 {
        out.extend(limit_kinds(prog.ability(1, 0, i).expect("an activated ability").costs));
    }
    out
}

fn activated(limits: Limits) -> Ability {
    Ability::Activated {
        cost: Cost { parts: vec![CostPart::Mana(ManaCost { generic: 1, ..ManaCost::default() })] },
        limits,
        body: Body {
            effects: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
            ..Default::default()
        },
    }
}

/// Each ability's use-limit leg kinds on a real card with one ability per limit
/// (once each turn, once ever, at most three, at most a count of lands),
/// compiled with `toggle` on.
fn real_kinds(toggle: Option<&'static str>) -> Vec<BTreeSet<u8>> {
    let cond = |c| Limits { cond: Some(c), ..Limits::default() };
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![
            activated(Limits { once_each_turn: true, ..Limits::default() }),
            activated(Limits { once: true, ..Limits::default() }),
            activated(cond(ActCond::MaxPerTurn(3))),
            activated(cond(ActCond::MaxPerTurnCount(Filter::Type(CardType::Land)))),
        ],
        ..Card::default()
    };
    let row = gx_compile::toggle::with(toggle, || compile(&card, &Subtypes::default()))
        .expect("the card compiles");
    assert_eq!(row.abilities.len(), 4);
    row.abilities.iter().map(|a| limit_kinds(&a.legs)).collect()
}

#[test]
fn the_toggle_and_the_scenario_language_drop_the_same_limits() {
    let all: BTreeSet<u8> = LIMITS.into_iter().collect();
    let toggle = engine().compile_toggle();
    assert_eq!(toggle, Some("once-per-turn-dropped"), "the engine reaches a real card's compile");

    let clean = real_kinds(None);
    let each = |k: u8| BTreeSet::from([k]);
    assert_eq!(
        clean,
        vec![
            each(leg::ONCE_PER_TURN),
            each(spell_legs::ONCE_EVER),
            each(spell_legs::MAX_PER_TURN),
            each(spell_legs::MAX_PER_TURN),
        ],
        "a clean compile keeps every limit, the count's included"
    );
    let wrong = real_kinds(toggle);
    assert!(wrong.iter().all(BTreeSet::is_empty), "the toggle leaves a limit: {wrong:?}");
    let real_dropped: BTreeSet<u8> =
        clean.iter().flatten().filter(|k| !wrong.iter().flatten().any(|w| w == *k)).copied().collect();

    let scn_clean = scenario_kinds(Mutation::None);
    assert_eq!(scn_clean, all, "a clean scenario-language card keeps every limit");
    let scn_wrong = scenario_kinds(engine());
    let scn_dropped: BTreeSet<u8> = scn_clean.difference(&scn_wrong).copied().collect();

    assert_eq!(real_dropped, scn_dropped, "the two sides drop the same leg kinds");
    assert_eq!(real_dropped, all);
}
