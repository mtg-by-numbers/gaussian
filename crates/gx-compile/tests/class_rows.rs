//! Compiling a Class enchantment's flat abilities and level ranges onto
//! per-ability minimum levels and sorcery-speed level-up bars (CR 717.2a,
//! 717.3; colour identity CR 903.4).

gx_alloc::install!();

use gx_compile::class::{ClassBar, ClassRows, compile_class};
use gx_compile::filter::Subtypes;
use gx_compile::layout::{MAX_ABILITIES, compile, types};
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Limits, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::change::{Amount, Change};
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::costred::{CostMod, Scale, Who};
use gx_ir::effect::{Body, Effect};
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::Value;
use gx_prog::spell::{self, leg};

fn mana(generic: u8, pips: [u8; 6]) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

fn static_pump(power: i16, toughness: i16) -> Ability {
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
            power: Amount::Fixed(power),
            toughness: Amount::Fixed(toughness),
        }],
        cond: None,
    })
}

fn upkeep_gain_life(n: i32) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(n),
            )],
            ..Default::default()
        },
    }
}

fn activated_gain_life(generic: u8, life: i32) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(mana(generic, [0; 6]))],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(life),
            )],
            ..Default::default()
        },
    }
}

/// Invented three-level Class card:
/// - level 1 (0..1): static (+1/+0 to creatures you control)
/// - level 2 (1..2): trigger (your upkeep: gain 1 life), bar `{1}{R}`
/// - level 3 (2..3): activated (`{1}`: gain 2 life), bar `{2}{R}`
fn stub_class_card() -> (Card, Vec<ClassBar>) {
    let card = Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Class".into()],
        cost: Some(mana(0, [0, 0, 0, 1, 0, 0])), // {R}
        abilities: vec![
            static_pump(1, 0),
            upkeep_gain_life(1),
            activated_gain_life(1, 2),
        ],
        ..Card::default()
    };
    let bars = vec![
        ClassBar {
            cost: mana(1, [0, 0, 0, 1, 0, 0]), // {1}{R} -> level 2
            first: 1,
        },
        ClassBar {
            cost: mana(2, [0, 0, 0, 1, 0, 0]), // {2}{R} -> level 3
            first: 2,
        },
    ];
    (card, bars)
}

#[test]
fn compile_class_maps_levels_and_appends_sorcery_bars() {
    let st = Subtypes::default();
    let (card, bars) = stub_class_card();
    let row = compile_class(&card, &bars, &st).expect("class card compiles");
    let ret = assemble_text("RET").expect("RET assembles");

    assert_eq!(row.types, types::ENCHANTMENT);
    assert_eq!(row.statics.len(), 1);
    assert_eq!(row.triggers.len(), 1);
    // One level-3 activated ability plus two level-up bar rows.
    assert_eq!(row.abilities.len(), 3);
    assert_eq!(row.tokens.abilities.len(), row.abilities.len());
    assert_eq!(row.effects.abilities.len(), row.abilities.len());

    assert_eq!(
        row.class,
        Some(ClassRows {
            static_min: vec![1],
            trigger_min: vec![2],
            ability_req: vec![(3, 0), (0, 2), (0, 3)],
            rule_min: Vec::new(),
            repl_min: Vec::new(),
            cost_min: Vec::new(),
        })
    );

    // Level-3 activated ability stays non-sorcery with its own cost and effect.
    assert!(!row.abilities[0].sorcery);
    assert_eq!(row.abilities[0].cost, [0, 0, 0, 0, 0, 0, 0, 1]);

    // Level 2 bar: `{1}{R}`, sorcery speed, no effect ops beyond `RET` (CR 717.2a).
    let bar2 = &row.abilities[1];
    assert_eq!(bar2.cost, [0, 0, 0, 1, 0, 0, 0, 1]);
    assert!(bar2.sorcery);
    assert!(!bar2.tap);
    assert!(!bar2.mana);
    assert!(bar2.targets.is_empty());
    assert!(bar2.legs.is_empty());
    assert_eq!(bar2.ops, ret);
    assert_eq!(bar2.regs, 1);
    assert_eq!(bar2.zone, 0);

    // Level 3 bar: `{2}{R}`, sorcery speed, no effect ops beyond `RET` (CR 717.2a).
    let bar3 = &row.abilities[2];
    assert_eq!(bar3.cost, [0, 0, 0, 1, 0, 0, 0, 2]);
    assert!(bar3.sorcery);
    assert!(!bar3.tap);
    assert!(!bar3.mana);
    assert!(bar3.targets.is_empty());
    assert!(bar3.legs.is_empty());
    assert_eq!(bar3.ops, ret);
    assert_eq!(bar3.regs, 1);
    assert_eq!(bar3.zone, 0);
}

#[test]
fn compile_normal_card_has_no_class_rows() {
    let st = Subtypes::default();
    let card = Card {
        types: vec![CardType::Enchantment],
        cost: Some(mana(1, [0, 0, 0, 1, 0, 0])),
        abilities: vec![static_pump(1, 1)],
        ..Card::default()
    };
    let row = compile(&card, &st).expect("normal enchantment compiles");
    assert_eq!(row.class, None);
}

#[test]
fn compile_class_refuses_backwards_or_out_of_bounds_ranges() {
    let st = Subtypes::default();
    let (card, _) = stub_class_card();

    let backwards = vec![
        ClassBar {
            cost: mana(1, [0; 6]),
            first: 2,
        },
        ClassBar {
            cost: mana(2, [0; 6]),
            first: 1,
        },
    ];
    assert_eq!(
        compile_class(&card, &backwards, &st).unwrap_err(),
        "engine:class ranges"
    );

    let past_end = vec![ClassBar {
        cost: mana(1, [0; 6]),
        first: 4,
    }];
    assert_eq!(
        compile_class(&card, &past_end, &st).unwrap_err(),
        "engine:class ranges"
    );

    let second_past_end = vec![
        ClassBar {
            cost: mana(1, [0; 6]),
            first: 1,
        },
        ClassBar {
            cost: mana(2, [0; 6]),
            first: 4,
        },
    ];
    assert_eq!(
        compile_class(&card, &second_past_end, &st).unwrap_err(),
        "engine:class ranges"
    );
}

#[test]
fn compile_class_refuses_more_than_three_levels_or_no_bars() {
    let st = Subtypes::default();
    let (card, _) = stub_class_card();

    // Four levels (3 bars) exceeds the three-level limit.
    let four_levels = vec![
        ClassBar {
            cost: mana(1, [0; 6]),
            first: 1,
        },
        ClassBar {
            cost: mana(2, [0; 6]),
            first: 2,
        },
        ClassBar {
            cost: mana(3, [0; 6]),
            first: 3,
        },
    ];
    assert_eq!(
        compile_class(&card, &four_levels, &st).unwrap_err(),
        "engine:class levels"
    );

    // Zero bars is not a multi-level Class.
    assert_eq!(
        compile_class(&card, &[], &st).unwrap_err(),
        "engine:class levels"
    );
}

#[test]
fn compile_class_handles_empty_level_and_bar_colour_identity() {
    let st = Subtypes::default();
    let card = Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Class".into()],
        cost: Some(mana(0, [0, 0, 0, 0, 1, 0])), // {G}
        abilities: vec![static_pump(1, 0), static_pump(0, 2)],
        ..Card::default()
    };
    // Level 1: 0..1, Level 2: 1..1 (empty), Level 3: 1..2.
    let bars = vec![
        ClassBar {
            cost: mana(1, [0, 0, 0, 1, 0, 0]), // {1}{R}
            first: 1,
        },
        ClassBar {
            cost: mana(2, [0, 1, 0, 0, 0, 0]), // {2}{U}
            first: 1,
        },
    ];
    let row = compile_class(&card, &bars, &st).expect("empty middle level compiles");
    assert_eq!(
        row.class,
        Some(ClassRows {
            static_min: vec![1, 3],
            trigger_min: Vec::new(),
            ability_req: vec![(0, 2), (0, 3)],
            rule_min: Vec::new(),
            repl_min: Vec::new(),
            cost_min: Vec::new(),
        })
    );
    // Commander colour identity includes mana symbols in level-up bars (CR 903.4).
    assert_eq!(row.identity, (1 << 4) | (1 << 3) | (1 << 1));
}

#[test]
fn compile_class_refuses_ability_overflow_and_x_bar_cost() {
    let st = Subtypes::default();
    let mut card = Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Class".into()],
        cost: Some(mana(1, [0; 6])),
        abilities: Vec::new(),
        ..Card::default()
    };
    for _ in 0..(MAX_ABILITIES - 1) {
        card.abilities.push(activated_gain_life(1, 1));
    }
    let bars = vec![
        ClassBar {
            cost: mana(1, [0; 6]),
            first: 1,
        },
        ClassBar {
            cost: mana(2, [0; 6]),
            first: 2,
        },
    ];
    assert_eq!(
        compile_class(&card, &bars, &st).unwrap_err(),
        "engine:ability count"
    );

    let (base_card, _) = stub_class_card();
    let x_bar = vec![ClassBar {
        cost: ManaCost {
            x: 1,
            ..ManaCost::default()
        },
        first: 1,
    }];
    assert_eq!(
        compile_class(&base_card, &x_bar, &st).unwrap_err(),
        "engine:activated X"
    );
}

/// CR 107.4e, 107.4f, 602.2b, 717.2a: a level bar's hybrid or Phyrexian
/// symbols are announced as any ability's: `FLEX_PIP` legs in printed order
/// beside the fixed pips, and the colours join the identity (CR 903.4). On
/// main this refused `engine:flex pip in ability cost`.
#[test]
fn compile_class_bar_flex_pips_become_announced_legs() {
    let (card, mut bars) = stub_class_card();
    let mut cost = mana(1, [0; 6]);
    assert!(cost.flex.push(FlexPip::Hybrid(Colour::W, Colour::U)));
    assert!(cost.flex.push(FlexPip::Phyrexian(Colour::B)));
    bars[0].cost = cost;
    let row = compile_class(&card, &bars, &Subtypes::default()).expect("flex bar compiles");
    let bar = &row.abilities[row.abilities.len() - 2];
    assert_eq!(bar.cost, [0, 0, 0, 0, 0, 0, 0, 1]);
    assert!(bar.sorcery);
    let flex: Vec<_> = bar
        .legs
        .iter()
        .filter(|l| l.kind == leg::FLEX_PIP)
        .map(|l| spell::FlexPip::unpack(l.n))
        .collect();
    assert_eq!(
        flex,
        vec![spell::FlexPip::hybrid(0, 1), spell::FlexPip::phyrexian(2)]
    );
    // The other bar has no symbols and no legs.
    assert!(row.abilities.last().is_some_and(|b| b.legs.is_empty()));
    // W, U, B from the bar join the face's {R} identity.
    assert_eq!(row.identity & 0b0_0111, 0b0_0111);
}

/// Mutant check for #1071b: shifting one level bar's `first` index by one must
/// change the compiled minimum levels so the assertions against the unmutated
/// layout go red.
#[test]
fn mutant_shifted_first_index_changes_min_levels() {
    let st = Subtypes::default();
    let (card, bars) = stub_class_card();
    let expected = compile_class(&card, &bars, &st)
        .expect("unmutated class compiles")
        .class
        .expect("class rows present");

    // Mutant A: shift level 2's `first` up by 1 (1 -> 2), moving the trigger
    // from level 2 down into level 1.
    let mut mutant_up = bars.clone();
    mutant_up[0].first += 1;
    let got_up = compile_class(&card, &mutant_up, &st)
        .expect("shifted-up mutant compiles")
        .class
        .expect("class rows present");
    assert_ne!(got_up, expected);
    assert_eq!(got_up.trigger_min, vec![1]);

    // Mutant B: shift level 3's `first` down by 1 (2 -> 1), moving the trigger
    // from level 2 up into level 3.
    let mut mutant_down = bars;
    mutant_down[1].first -= 1;
    let got_down = compile_class(&card, &mutant_down, &st)
        .expect("shifted-down mutant compiles")
        .class
        .expect("class rows present");
    assert_ne!(got_down, expected);
    assert_eq!(got_down.trigger_min, vec![3]);
}

/// Helper: two-level Class card with `level1` at level 1 and `level2` at level 2.
fn class_with_level2(
    level1: Vec<Ability>,
    level2: Ability,
    extra_subtypes: &[&str],
) -> (Card, Vec<ClassBar>) {
    let first = u16::try_from(level1.len()).expect("fits u16");
    let mut abilities = level1;
    abilities.push(level2);
    let mut subtypes = vec!["Class".to_owned()];
    subtypes.extend(extra_subtypes.iter().map(|s| (*s).to_owned()));
    let card = Card {
        types: vec![CardType::Enchantment],
        subtypes,
        cost: Some(mana(0, [0, 0, 0, 1, 0, 0])),
        abilities,
        ..Card::default()
    };
    let bars = vec![ClassBar {
        cost: mana(1, [0, 0, 0, 1, 0, 0]),
        first,
    }];
    (card, bars)
}

/// CR 717.2a: level-2 and level-3 abilities that write outside the level-gated
/// tables (`Row::{statics, triggers, abilities}`) must refuse instead of being
/// installed ungated at level 1.
#[test]
fn compile_class_refuses_ungated_abilities_at_level_2_and_3() {
    let st = Subtypes::default();
    let cases: Vec<(&str, Ability, &[&str])> = vec![
        (
            "Casting",
            Ability::Casting(Box::new(Casting::ReduceSelf(vec![(None, 1)]))),
            &[],
        ),
        (
            "Enter",
            Ability::Enter(Box::new(Entry {
                tapped: true,
                ..Entry::default()
            })),
            &[],
        ),
        ("Keyword(Flying)", Ability::Keyword(Keyword::Flying), &[]),
        ("Keyword(Devoid)", Ability::Keyword(Keyword::Devoid), &[]),
        (
            "Keyword(Protection)",
            Ability::Keyword(Keyword::Protection(1)),
            &[],
        ),
        (
            "Keyword(Equip)",
            Ability::Keyword(Keyword::Equip(mana(1, [0; 6]))),
            &["Equipment"],
        ),
        (
            "Spell",
            Ability::Spell(Body {
                targets: Vec::new(),
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            }),
            &[],
        ),
        (
            "Scoped",
            Ability::Scoped(Box::new(Scoped {
                zone: ScopeZone::Hand,
                cycling: true,
                reinforce: false,
                ability: activated_gain_life(1, 1),
            })),
            &[],
        ),
        (
            "Prototype",
            Ability::Prototype {
                cost: mana(1, [0; 6]),
                power: 1,
                toughness: 1,
            },
            &[],
        ),
        (
            "Static(Ascend)",
            Ability::Static(StaticAbility {
                scope: Scope::This,
                changes: Vec::new(),
                cond: Some(StaticCond::TenPermanents),
            }),
            &[],
        ),
    ];

    for (label, ab, extra) in cases {
        let (card, bars) = class_with_level2(vec![static_pump(1, 0)], ab.clone(), extra);
        let err = compile_class(&card, &bars, &st)
            .expect_err(&format!("level-2 {label} must be refused"));
        assert!(
            err.starts_with("engine:"),
            "level-2 {label} refusal must be engine:, got {err}"
        );
        assert_eq!(err, "engine:class level-gated ability", "level-2 {label}");

        // Same ability at level 3 must also be refused.
        let mut subtypes = vec!["Class".to_owned()];
        subtypes.extend(extra.iter().map(|s| (*s).to_owned()));
        let card3 = Card {
            types: vec![CardType::Enchantment],
            subtypes,
            cost: Some(mana(0, [0, 0, 0, 1, 0, 0])),
            abilities: vec![static_pump(1, 0), upkeep_gain_life(1), ab],
            ..Card::default()
        };
        let bars3 = vec![
            ClassBar {
                cost: mana(1, [0, 0, 0, 1, 0, 0]),
                first: 1,
            },
            ClassBar {
                cost: mana(2, [0, 0, 0, 1, 0, 0]),
                first: 2,
            },
        ];
        let err3 = compile_class(&card3, &bars3, &st)
            .expect_err(&format!("level-3 {label} must be refused"));
        assert_eq!(err3, "engine:class level-gated ability", "level-3 {label}");
    }
}

/// Level-1 abilities are always active from entry, so face-wide variants
/// (`Keyword`, `Enter`, `CostMod`, Ascend) still compile at level 1.
#[test]
fn compile_class_allows_face_wide_abilities_at_level_1() {
    let st = Subtypes::default();
    let level1 = vec![
        Ability::Keyword(Keyword::Flying),
        Ability::Enter(Box::new(Entry {
            tapped: true,
            ..Entry::default()
        })),
        Ability::CostMod(Box::new(CostMod {
            of: gx_ir::costred::Priced::Spells,
            who: Who::You,
            spells: Filter::Type(CardType::Creature),
            pips: vec![(None, 1)],
            increase: false,
            scale: Scale::Fixed,
            coloured_only: false,
            cond: None,
        })),
        Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: Vec::new(),
            cond: Some(StaticCond::TenPermanents),
        }),
    ];
    let (card, bars) = class_with_level2(level1, upkeep_gain_life(1), &[]);
    let row = compile_class(&card, &bars, &st).expect("level-1 face-wide abilities compile");
    assert!(row.enter.tapped);
    assert_eq!(row.cost_mods.mods.len(), 1);
    assert!(row.ascend);
    assert_eq!(
        row.class,
        Some(ClassRows {
            static_min: vec![1],
            trigger_min: vec![2],
            ability_req: vec![(0, 2)],
            rule_min: Vec::new(),
            repl_min: Vec::new(),
            cost_min: vec![1],
        })
    );
}

/// CR 717.2a: a rule about the player of level 2 says so, beside one of level 1.
#[test]
fn a_rule_about_the_player_has_its_level() {
    let rule = |r| {
        Ability::Static(StaticAbility {
            scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
            changes: vec![Change::Rule(Box::new(r))],
            cond: None,
        })
    };
    let (one, two) = (gx_ir::rule::Rule::NoMaxHandSize, gx_ir::rule::Rule::ExtraLands(1));
    let (card, bars) = class_with_level2(vec![rule(one)], rule(two), &[]);
    let row = compile_class(&card, &bars, &Subtypes::default()).expect("compiles");
    assert_eq!(row.player_rules.len(), 2);
    assert_eq!(row.class.expect("a Class").rule_min, [1, 2]);
}

/// CR 717.2a: a replacement of level 2 says so, beside one of level 1.
#[test]
fn a_replacement_has_its_level() {
    use gx_ir::put_counters::{CounterChange, PutCounters, Putter};
    let more = |n| {
        Ability::Replacement(gx_ir::ability::Repl::PutCounters(Box::new(PutCounters {
            kind: None,
            objects: Some(Filter::Type(CardType::Creature)),
            players: None,
            by_effect: false,
            by: Putter::You,
            change: CounterChange::Plus(n),
        })))
    };
    let (card, bars) = class_with_level2(vec![more(1)], more(2), &[]);
    let row = compile_class(&card, &bars, &Subtypes::default()).expect("compiles");
    assert_eq!(row.repl.len(), 2);
    assert_eq!(row.class.expect("a Class").repl_min, [1, 2]);
}

/// CR 717.2a: a cost change of level 2 says so, beside one of level 1.
#[test]
fn a_cost_change_has_its_level() {
    let less = |ty| {
        Ability::CostMod(Box::new(CostMod {
            of: gx_ir::costred::Priced::Spells,
            who: Who::You,
            spells: Filter::Type(ty),
            pips: vec![(None, 1)],
            increase: false,
            scale: Scale::Fixed,
            coloured_only: false,
            cond: None,
        }))
    };
    let (card, bars) = class_with_level2(
        vec![less(CardType::Creature)],
        less(CardType::Artifact),
        &[],
    );
    let row = compile_class(&card, &bars, &Subtypes::default()).expect("compiles");
    assert_eq!(row.cost_mods.mods.len(), 2);
    assert_eq!(row.class.expect("a Class").cost_min, [1, 2]);
}
