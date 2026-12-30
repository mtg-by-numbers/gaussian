//! Compiling a Case enchantment's flat abilities onto the to-solve trigger and
//! the solved-only gates (CR 720.3a, 720.3c).

gx_alloc::install!();

use gx_compile::case::{CaseBar, CaseRows, GATE_NONE, GATE_SOLVED, GATE_TO_SOLVE, compile_case};
use gx_compile::filter::Subtypes;
use gx_ir::ability::{Ability, Limits, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::{Cmp, Value};

fn static_pump() -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
        }),
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(0),
        }],
        cond: None,
    })
}

fn gain_body(n: i32) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(n),
        )],
        ..Default::default()
    }
}

fn upkeep_gain(n: i32) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: gain_body(n),
    }
}

fn activated_gain(n: i32) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(ManaCost {
                generic: 1,
                ..ManaCost::default()
            })],
        },
        limits: Limits::default(),
        body: gain_body(n),
    }
}

/// The to-solve trigger the lowering builds: the controller's end step, its
/// body only the intervening condition.
fn to_solve() -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::End,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::Intervening(Cond::Compare(
                Value::Count(Box::new(ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::Type(CardType::Creature),
                })),
                Cmp::Ge,
                Value::Fixed(1),
            ))],
            ..Default::default()
        },
    }
}

fn case_card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Case".into()],
        abilities,
        ..Card::default()
    }
}

#[test]
fn compile_case_gates_the_to_solve_trigger_and_the_solved_abilities() {
    let st = Subtypes::default();
    // Ordinary: a static and a trigger. Then the to-solve trigger. Solved: a
    // static, a trigger and an activated ability.
    let card = case_card(vec![
        static_pump(),
        upkeep_gain(1),
        to_solve(),
        static_pump(),
        upkeep_gain(2),
        activated_gain(3),
    ]);
    let bar = CaseBar {
        to_solve: 2,
        solved_first: 3,
    };
    let (row, case) = compile_case(&card, bar, &st).expect("case compiles");
    assert_eq!(row.statics.len(), 2);
    assert_eq!(row.triggers.len(), 3);
    assert_eq!(row.abilities.len(), 1);
    assert_eq!(
        case,
        CaseRows {
            static_solved: vec![false, true],
            trigger_gate: vec![GATE_NONE, GATE_TO_SOLVE, GATE_SOLVED],
            ability_solved: vec![true],
            rule_solved: Vec::new(),
            repl_solved: Vec::new(),
            solve_trigger: Some(1),
        }
    );
}

#[test]
fn a_solved_keyword_spell_or_cost_change_refuses() {
    let st = Subtypes::default();
    let bar = CaseBar {
        to_solve: 0,
        solved_first: 1,
    };
    for bad in [
        Ability::Keyword(Keyword::Flash),
        Ability::Spell(gain_body(1)),
        Ability::CantBeCountered(None),
        Ability::CostMod(Box::new(gx_ir::costred::CostMod {
            of: gx_ir::costred::Priced::Spells,
            who: gx_ir::costred::Who::You,
            spells: Filter::Type(CardType::Creature),
            pips: vec![(None, 1)],
            increase: false,
            scale: gx_ir::costred::Scale::Fixed,
            coloured_only: false,
            cond: None,
        })),
    ] {
        let card = case_card(vec![to_solve(), bad]);
        assert_eq!(
            compile_case(&card, bar, &st).err().as_deref(),
            Some("engine:case solved ability")
        );
    }
}

#[test]
fn an_ordinary_keyword_is_not_gated() {
    let st = Subtypes::default();
    let card = case_card(vec![
        Ability::Keyword(Keyword::Flash),
        to_solve(),
        upkeep_gain(1),
    ]);
    let bar = CaseBar {
        to_solve: 1,
        solved_first: 2,
    };
    let (_, case) = compile_case(&card, bar, &st).expect("case compiles");
    assert_eq!(case.trigger_gate, vec![GATE_TO_SOLVE, GATE_SOLVED]);
    assert_eq!(case.solve_trigger, Some(0));
}

#[test]
fn a_to_solve_that_is_not_one_trigger_refuses() {
    let st = Subtypes::default();
    let card = case_card(vec![static_pump(), upkeep_gain(1)]);
    let bar = CaseBar {
        to_solve: 0,
        solved_first: 1,
    };
    assert_eq!(
        compile_case(&card, bar, &st).err().as_deref(),
        Some("engine:case to-solve trigger")
    );
    let ranges = CaseBar {
        to_solve: 1,
        solved_first: 1,
    };
    assert_eq!(
        compile_case(&card, ranges, &st).err().as_deref(),
        Some("engine:case ranges")
    );
    assert_eq!(GATE_SOLVED, 1);
}

/// CR 720.3c: a rule about the player of a solved ability says so, beside one that always works.
#[test]
fn a_solved_rule_about_the_player_is_marked() {
    let rule = Ability::Static(StaticAbility {
        scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
        changes: vec![Change::Rule(Box::new(gx_ir::rule::Rule::NoMaxHandSize))],
        cond: None,
    });
    let bar = CaseBar {
        to_solve: 1,
        solved_first: 2,
    };
    let card = case_card(vec![rule.clone(), to_solve(), rule]);
    let (row, gates) = compile_case(&card, bar, &Subtypes::default()).expect("compiles");
    assert_eq!(row.player_rules.len(), 2);
    assert_eq!(gates.rule_solved, [false, true]);
}

/// CR 720.3c: a solved replacement says so, beside one that always works.
#[test]
fn a_solved_replacement_is_marked() {
    use gx_ir::put_counters::{CounterChange, PutCounters, Putter};
    let more = Ability::Replacement(gx_ir::ability::Repl::PutCounters(Box::new(PutCounters {
        kind: None,
        objects: Some(Filter::Type(CardType::Creature)),
        players: None,
        by_effect: false,
        by: Putter::You,
        change: CounterChange::Plus(1),
    })));
    let bar = CaseBar {
        to_solve: 1,
        solved_first: 2,
    };
    let card = case_card(vec![more.clone(), to_solve(), more]);
    let (row, gates) = compile_case(&card, bar, &Subtypes::default()).expect("compiles");
    assert_eq!(row.repl.len(), 2);
    assert_eq!(gates.repl_solved, [false, true]);
}
