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
            solve_trigger: Some(1),
        }
    );
}

#[test]
fn a_solved_keyword_spell_casting_or_replacement_refuses() {
    let st = Subtypes::default();
    let bar = CaseBar {
        to_solve: 0,
        solved_first: 1,
    };
    for bad in [
        Ability::Keyword(Keyword::Flash),
        Ability::Spell(gain_body(1)),
        Ability::CantBeCountered,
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

/// CR 720.3c: a rule about the player works for the whole face, so a solved one would work while the Case
/// is unsolved. In an ability above it, it may.
#[test]
fn a_solved_rule_about_the_player_refuses() {
    let rule = Ability::Static(StaticAbility {
        scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
        changes: vec![Change::Rule(Box::new(gx_ir::rule::Rule::NoMaxHandSize))],
        cond: None,
    });
    let st = Subtypes::default();
    let bar = |to_solve, solved_first| CaseBar {
        to_solve,
        solved_first,
    };
    let err = compile_case(&case_card(vec![to_solve(), rule.clone()]), bar(0, 1), &st).unwrap_err();
    assert_eq!(err, "engine:case solved ability");
    let (row, _) = compile_case(&case_card(vec![rule, to_solve()]), bar(1, 2), &st).expect("compiles");
    assert_eq!(row.player_rules.len(), 1);
}
