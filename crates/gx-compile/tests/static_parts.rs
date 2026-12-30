//! Non-CDA static type, colour, size and ability-loss changes (CR 613.1d,
//! 613.1e, 613.1f, 613.4b) lower to static layer parts via `cda::part`,
//! while characteristic-defining abilities (`cda: true`) other than counted
//! sizes keep their named refusals.

gx_alloc::install!();

use gx_compile::cda;
use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, types};
use gx_compile::statics::{Op, Rel, Scope};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::filter::ALL_CREATURE_TYPES;

fn aura_card(changes: Vec<CdaChange>) -> Card {
    let changes = changes
        .into_iter()
        .map(|change| Change::Cda(Box::new(Cda { change, cda: false })))
        .collect();
    Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Aura".into()],
        abilities: vec![Ability::Static(StaticAbility {
            scope: IrScope::Attached,
            changes,
            cond: None,
        })],
        ..Card::default()
    }
}

fn ops(changes: Vec<CdaChange>) -> Vec<Op> {
    let row = compile(&aura_card(changes), &Subtypes::default()).expect("static compiles");
    row.statics[0].parts.iter().map(|p| p.op).collect()
}

fn names(v: &[&str]) -> Types {
    Types::Listed(v.iter().map(|s| (*s).to_owned()).collect())
}

/// CR 613.1d: static card-type changes add or replace card types in layer 4.
#[test]
fn static_add_and_set_types() {
    let v = vec![CardType::Artifact, CardType::Creature];
    let m = types::ARTIFACT | types::CREATURE;
    assert_eq!(
        ops(vec![CdaChange::AddTypes(v.clone())]),
        [Op::AddTypes(u32::from(m))]
    );
    assert_eq!(ops(vec![CdaChange::SetTypes(v)]), [Op::SetTypes(m)]);
}

/// CR 205.4, 613.1d: a supertype added rides in bits 16 to 23 of the types
/// part, at its bit in `Face::supertypes` (legendary is bit 1).
#[test]
fn static_add_supertype() {
    use gx_ir::filter::Supertype;
    assert_eq!(
        ops(vec![CdaChange::AddSupertypes(vec![Supertype::Legendary])]),
        [Op::AddTypes(1 << 17)]
    );
}

/// CR 613.1d, 205.3m, 702.73a: static creature-type changes add or set listed
/// subtypes or all creature types in layer 4.
#[test]
fn static_creature_types() {
    let st = Subtypes::default();
    let row = compile(
        &aura_card(vec![CdaChange::CreatureTypes {
            mode: Mode::Add,
            set: names(&["Juggernaut", "Construct"]),
        }]),
        &st,
    )
    .expect("static compiles");
    let jug = u64::from(st.id("Juggernaut").expect("registered"));
    let con = u64::from(st.id("Construct").expect("registered"));
    assert_eq!(
        row.statics[0].parts[0].op,
        Op::AddSubtypes(jug | (con << 16))
    );

    let st = Subtypes::default();
    let row = compile(
        &aura_card(vec![CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: names(&["Elk"]),
        }]),
        &st,
    )
    .expect("static compiles");
    let elk = u64::from(st.id("Elk").expect("registered"));
    assert_eq!(row.statics[0].parts[0].op, Op::SetCreatureTypes(elk));

    assert_eq!(
        ops(vec![CdaChange::CreatureTypes {
            mode: Mode::Add,
            set: Types::All,
        }]),
        [Op::AddSubtypes(ALL_CREATURE_TYPES)]
    );
    assert_eq!(
        ops(vec![CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: Types::All,
        }]),
        [Op::SetCreatureTypes(ALL_CREATURE_TYPES)]
    );
}

/// CR 613.1e: static colour changes set (including colourless) or add in layer 5.
#[test]
fn static_colours() {
    let set = |colours| CdaChange::Colors {
        mode: Mode::Set,
        colours,
    };
    assert_eq!(ops(vec![set(vec![Colour::G])]), [Op::SetColors(1 << 4)]);
    assert_eq!(ops(vec![set(Vec::new())]), [Op::SetColors(0)]);
    assert_eq!(
        ops(vec![CdaChange::Colors {
            mode: Mode::Add,
            colours: vec![Colour::U, Colour::R],
        }]),
        [Op::AddColors((1 << 1) | (1 << 3))]
    );
}

/// CR 613.4b: static base size changes set P/T, power or toughness in layer 7b.
#[test]
fn static_base_size() {
    assert_eq!(
        ops(vec![
            CdaChange::SetBasePt(3, 3),
            CdaChange::SetPower(5),
            CdaChange::SetToughness(2),
        ]),
        [
            Op::SetPt { p: 3, t: 3 },
            Op::SetPower(5),
            Op::SetToughness(2),
        ]
    );
}

/// CR 613.1f: static ability removal lowers to `Op::RemoveAll` in layer 6.
#[test]
fn static_lose_all_abilities() {
    assert_eq!(ops(vec![CdaChange::LoseAllAbilities]), [Op::RemoveAll]);
}

/// Multi-part Aura static: enchanted creature loses all abilities and becomes a
/// 3/3 green Elk creature, keeping `attached` scope on every part.
#[test]
fn shrink_aura_static_parts() {
    let st = Subtypes::default();
    let card = aura_card(vec![
        CdaChange::LoseAllAbilities,
        CdaChange::SetTypes(vec![CardType::Creature]),
        CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: names(&["Elk"]),
        },
        CdaChange::Colors {
            mode: Mode::Set,
            colours: vec![Colour::G],
        },
        CdaChange::SetBasePt(3, 3),
    ]);
    let row = compile(&card, &st).expect("shrink aura compiles");
    let parts = &row.statics[0].parts;
    assert_eq!(parts.len(), 5);
    assert!(parts.iter().all(|p| p.scope.attached));
    let elk = u64::from(st.id("Elk").expect("registered subtype"));
    assert_eq!(
        parts.iter().map(|p| p.op).collect::<Vec<_>>(),
        vec![
            Op::RemoveAll,
            Op::SetTypes(types::CREATURE),
            Op::SetCreatureTypes(elk),
            Op::SetColors(1 << 4),
            Op::SetPt { p: 3, t: 3 },
        ]
    );
}

/// Multi-part lord static: other creatures you control have base P/T 5/3 and
/// are Juggernauts in addition to their other types.
#[test]
fn other_creatures_size_and_subtype_static() {
    let st = Subtypes::default();
    let filter = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let card = Card {
        types: vec![CardType::Artifact, CardType::Creature],
        pt: Some((5, 3)),
        abilities: vec![Ability::Static(StaticAbility {
            scope: IrScope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            }),
            changes: vec![
                Change::Cda(Box::new(Cda {
                    change: CdaChange::SetBasePt(5, 3),
                    cda: false,
                })),
                Change::Cda(Box::new(Cda {
                    change: CdaChange::CreatureTypes {
                        mode: Mode::Add,
                        set: names(&["Juggernaut"]),
                    },
                    cda: false,
                })),
            ],
            cond: None,
        })],
        ..Card::default()
    };
    let row = compile(&card, &st).expect("lord static compiles");
    let parts = &row.statics[0].parts;
    let jug = u64::from(st.id("Juggernaut").expect("registered subtype"));
    assert_eq!(parts.len(), 2);
    for p in parts {
        assert_eq!(p.scope.types_any, types::CREATURE);
        assert_eq!(p.scope.ctl, Rel::You);
        assert!(p.scope.other);
    }
    assert_eq!(parts[0].op, Op::SetPt { p: 5, t: 3 });
    assert_eq!(parts[1].op, Op::AddSubtypes(jug));
}

/// More than four listed creature types still refuses as before.
#[test]
fn static_five_creature_types_refuse() {
    let e = compile(
        &aura_card(vec![CdaChange::CreatureTypes {
            mode: Mode::Add,
            set: names(&["A", "B", "C", "D", "E"]),
        }]),
        &Subtypes::default(),
    )
    .expect_err("five subtypes refuse");
    assert_eq!(e, "engine:effect creature types");
}

/// Non-counted characteristic-defining abilities (`cda: true`) keep their five
/// named refusals in `cda::part`, and a non-CDA counted size keeps `engine:cda count`.
#[test]
fn cda_flag_keeps_named_refusals() {
    let st = Subtypes::default();
    let sc = Scope {
        self_only: true,
        ..Scope::default()
    };
    let cases = [
        (
            CdaChange::AddTypes(vec![CardType::Creature]),
            "engine:cda types",
        ),
        (
            CdaChange::SetTypes(vec![CardType::Creature]),
            "engine:cda types",
        ),
        (
            CdaChange::CreatureTypes {
                mode: Mode::Set,
                set: Types::All,
            },
            "engine:cda creature types",
        ),
        (
            CdaChange::Colors {
                mode: Mode::Set,
                colours: vec![Colour::G],
            },
            "engine:cda colours",
        ),
        (CdaChange::SetBasePt(3, 3), "engine:cda size"),
        (CdaChange::SetPower(3), "engine:cda size"),
        (CdaChange::SetToughness(3), "engine:cda size"),
        (CdaChange::LoseAllAbilities, "engine:cda abilities"),
    ];
    for (change, want) in cases {
        let x = Cda { change, cda: true };
        assert_eq!(cda::part(&x, &sc, &st), Err(want.to_owned()));
    }
    let non_cda_count = Cda {
        change: CdaChange::SetBasePtCount(Value::Fixed(2)),
        cda: false,
    };
    assert_eq!(
        cda::part(&non_cda_count, &sc, &st),
        Err("engine:cda count".to_owned())
    );
}

/// CR 604.3, 205.3m, 613.1d: a card's own creature-type CDA adds its subtypes
/// to the face (and keeps a layer-4 CDA static for merged permanents), while an
/// all-creature-types CDA sets the face's changeling bit.
#[test]
fn own_creature_types_cda_compiles_on_face() {
    let st = Subtypes::default();
    let party = Card {
        types: vec![CardType::Creature],
        subtypes: vec!["Beast".into()],
        pt: Some((2, 1)),
        abilities: vec![Ability::Static(StaticAbility {
            scope: IrScope::This,
            changes: vec![Change::Cda(Box::new(Cda {
                change: CdaChange::CreatureTypes {
                    mode: Mode::Add,
                    set: names(&["Cleric", "Rogue", "Warrior", "Wizard"]),
                },
                cda: true,
            }))],
            cond: None,
        })],
        ..Card::default()
    };
    let row = compile(&party, &st).expect("party CDA compiles");
    for s in ["Beast", "Cleric", "Rogue", "Warrior", "Wizard"] {
        let id = st.id(s).expect("subtype id");
        assert!(row.subtypes.contains(&id), "missing {s}");
    }
    assert_eq!(row.statics.len(), 1);
    assert!(row.statics[0].cda);

    let all = Card {
        types: vec![CardType::Creature],
        subtypes: vec!["Illusion".into()],
        pt: Some((3, 3)),
        abilities: vec![Ability::Static(StaticAbility {
            scope: IrScope::This,
            changes: vec![Change::Cda(Box::new(Cda {
                change: CdaChange::CreatureTypes {
                    mode: Mode::Set,
                    set: Types::All,
                },
                cda: true,
            }))],
            cond: None,
        })],
        ..Card::default()
    };
    let row = compile(&all, &st).expect("all-creature-types CDA compiles");
    assert_ne!(
        row.keywords & gx_prog::op::d02_ir_program_filters::signature_keywords::CHANGELING,
        0
    );
    assert!(row.statics.is_empty());
}

/// CR 205.1a, 205.3d, 613.1d: layer-4 card-type parts precede layer-4 subtype
/// parts (including `AddChosenType` and `AddTypesLinked`, which add creature
/// subtypes) within one static ability while non-layer-4 parts keep their
/// printed positions and relative order within each layer-4 group is preserved.
#[test]
fn static_layer4_types_before_subtypes() {
    let st = Subtypes::default();
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Static(StaticAbility {
            scope: IrScope::This,
            changes: vec![
                Change::Cda(Box::new(Cda {
                    change: CdaChange::SetBasePt(3, 3),
                    cda: false,
                })),
                Change::Cda(Box::new(Cda {
                    change: CdaChange::CreatureTypes {
                        mode: Mode::Add,
                        set: names(&["Warrior"]),
                    },
                    cda: false,
                })),
                Change::Cda(Box::new(Cda {
                    change: CdaChange::AddChosenType,
                    cda: false,
                })),
                Change::AddTypesFromLinked(1),
                Change::Cda(Box::new(Cda {
                    change: CdaChange::AddTypes(vec![CardType::Creature]),
                    cda: false,
                })),
                Change::Cda(Box::new(Cda {
                    change: CdaChange::LoseAllAbilities,
                    cda: false,
                })),
            ],
            cond: None,
        })],
        ..Card::default()
    };
    let row = compile(&card, &st).expect("static compiles");
    let warrior = u64::from(st.id("Warrior").expect("registered"));
    let got: Vec<Op> = row.statics[0].parts.iter().map(|p| p.op).collect();
    assert_eq!(
        got,
        vec![
            Op::SetPt { p: 3, t: 3 },
            Op::AddTypes(u32::from(types::CREATURE)),
            Op::AddSubtypes(warrior),
            Op::AddChosenType,
            Op::AddTypesLinked(1),
            Op::RemoveAll,
        ]
    );
}
