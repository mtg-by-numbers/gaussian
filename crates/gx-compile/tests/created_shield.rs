//! Compiling a shield a resolution creates (CR 615.1, 615.3): the `SHIELD` op
//! stages a body shield row in the spell's routine, and the definition the
//! program serves by that routine carries the shield's combat qualifier and
//! its source clause — creatures that are not `Spider`, the subtype id in the
//! routine's argument. An ability that is not a spell's cannot serve one, so
//! it refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::replace::{self, filter, flags, qual, routine};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Mana, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::shield::{CreatedShield, PreventToObject, RedirectTo};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::op::disassemble;

fn shield(combat_only: bool) -> Effect {
    Effect::CreateShield(Box::new(CreatedShield {
        sources: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::Subtype("Spider".to_owned()))),
        ]),
        combat_only,
        gain_prevented: false,
    }))
}

fn spell(body: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Instant],
        cost: Some(ManaCost {
            generic: 0,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: body,
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// The compiled definition of the spell's created shield.
#[test]
fn a_spells_shield_compiles_to_the_op_and_its_definition() {
    let st = Subtypes::default();
    // The card's own subtypes number first, as a real face's do.
    st.id("Spider").expect("a subtype id");
    let row = layout::compile(&spell(vec![shield(true)]), &st).expect("the shield compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    assert!(
        text.contains("SHIELD #15, #65535, #0"),
        "the row is all of the event, for the definition's recipients: {text}"
    );
    let [def] = row.created.as_slice() else {
        panic!("one created shield, got {:?}", row.created);
    };
    assert_eq!(def.kind, replace::kind::DAMAGE_DEALT);
    assert_eq!(def.qualifier, qual::COMBAT, "combat damage only");
    assert_eq!(def.flags, flags::PREVENTION);
    assert_eq!(def.affected, filter::ANY, "every recipient");
    assert_eq!(def.source, filter::NON_SUBTYPE_CREATURE);
    assert_eq!(def.routine >> 12, u16::from(routine::SHIELD));
    assert_eq!(
        def.routine & routine::ALL,
        st.lookup("Spider"),
        "the routine's argument is the subtype the sources must lack"
    );
}

/// "Prevent all damage", without the combat qualifier and without a source
/// clause, is the same row with `ANY` in both places.
#[test]
fn every_damage_and_every_source_is_the_plain_row() {
    let row = layout::compile(
        &spell(vec![Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Any,
            combat_only: false,
            gain_prevented: false,
        }))]),
        &Subtypes::default(),
    )
    .expect("the shield compiles");
    let [def] = row.created.as_slice() else {
        panic!("one created shield, got {:?}", row.created);
    };
    assert_eq!(def.qualifier, qual::ANY);
    assert_eq!(def.source, filter::ANY);
}

/// A spell that creates two shields lists both, in instruction order.
#[test]
fn a_spell_that_makes_two_shields_lists_both() {
    let row = layout::compile(
        &spell(vec![shield(true), shield(false)]),
        &Subtypes::default(),
    )
    .expect("both shields compile");
    assert_eq!(row.created.len(), 2);
    assert_eq!(row.created[0].qualifier, qual::COMBAT);
    assert_eq!(row.created[1].qualifier, qual::ANY);
}

/// CR 614.1, 615.1, 602.2, 603.3, 607.2m, 113.10: activated, triggered,
/// anchored and granted abilities keep created shields on their rows; a mana
/// ability creating a shield refuses (CR 605.3b).
#[test]
fn ability_created_shields_compile_and_mana_refuses() {
    let st = Subtypes::default();
    st.id("Spider").unwrap();
    let any_combat = || {
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Any,
            combat_only: true,
            gain_prevented: false,
        }))
    };
    let act = |effects| Ability::Activated {
        cost: gx_ir::cost::Cost::default(),
        limits: gx_ir::ability::Limits::default(),
        body: Body {
            effects,
            ..Default::default()
        },
    };
    let trig = |event| Ability::Triggered {
        event,
        body: Body {
            effects: vec![any_combat()],
            ..Default::default()
        },
    };
    let src = Filter::SameObject(ObjRef::Source);
    let etb = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: src.clone(),
    };
    let grant = Change::GrantAbility(Box::new(act(vec![any_combat()])));
    let scope = Scope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![
            act(vec![shield(true)]),
            trig(TriggerEvent::BecomesBlocked(src)),
            Ability::Anchored {
                word: 0,
                ability: Box::new(trig(etb)),
            },
            Ability::Static(StaticAbility {
                scope,
                changes: vec![grant],
                cond: None,
            }),
        ],
        ..Card::default()
    };
    let row = layout::compile(&card, &st).expect("abilities compile");
    let mut text = String::new();
    disassemble(&row.abilities[0].ops, &mut text).unwrap();
    assert!(text.contains("SHIELD #15, #65535, #0"), "{text}");
    assert_eq!(
        row.abilities[0].created[0].source,
        filter::NON_SUBTYPE_CREATURE
    );
    assert_eq!(
        row.abilities[0].created[0].routine & routine::ALL,
        st.lookup("Spider")
    );
    assert_eq!(row.abilities[1].created[0].qualifier, qual::COMBAT);
    assert_eq!(row.triggers.len(), 2);
    for t in &row.triggers {
        assert_eq!(
            (t.created[0].qualifier, t.created[0].source),
            (qual::COMBAT, filter::ANY)
        );
    }
    let mana_card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![act(vec![Effect::AddMana(vec![(Mana::G, 1)]), any_combat()])],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&mana_card, &st).unwrap_err(),
        "engine:created shield in a mana ability"
    );
}

fn creature_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn targeted(sources: Filter) -> Card {
    let mut card = spell(vec![Effect::CreateShield(Box::new(CreatedShield {
        sources,
        combat_only: true,
        gain_prevented: false,
    }))]);
    if let Some(Ability::Spell(b)) = card.abilities.first_mut() {
        b.targets = vec![creature_target()];
    }
    card
}

/// CR 615.1, 611.2c, 608.2b: "prevent all combat damage target creature would
/// deal": the row's recipient operand is the target, recorded as the shield is
/// made, and the definition's source clause is the row's own object.
#[test]
fn a_shield_from_the_spells_target_records_the_target() {
    let row = layout::compile(
        &targeted(Filter::SameObject(ObjRef::Target(0))),
        &Subtypes::default(),
    )
    .expect("the target shield compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    assert!(
        text.contains("SHIELD r0, #65535, #0"),
        "the target is the row's recorded object: {text}"
    );
    let [def] = row.created.as_slice() else {
        panic!("one created shield, got {:?}", row.created);
    };
    assert_eq!(
        def.source,
        filter::SELF,
        "only the recorded object's damage"
    );
    assert_eq!(def.qualifier, qual::COMBAT);
    assert_eq!(def.affected, filter::ANY);
}

/// CR 400.7b, 615.1: a shield from a target spell is a row over that spell when
/// the target can only be an instant or a sorcery; one that may become a
/// permanent is refused by name.
#[test]
fn a_shield_from_a_target_spell_compiles_for_instants_and_sorceries() {
    let card = |filter: Filter| {
        let mut card = targeted(Filter::AllOf(vec![
            Filter::SameObject(ObjRef::Target(0)),
            Filter::Zone(Zone::Stack),
        ]));
        if let Some(Ability::Spell(b)) = card.abilities.first_mut() {
            b.targets = vec![Target {
                kind: TargetKind::Object(Zone::Stack),
                filter,
                players: Players::All,
            }];
        }
        layout::compile(&card, &Subtypes::default())
    };
    let either = Filter::AnyOf(vec![
        Filter::Type(CardType::Instant),
        Filter::Type(CardType::Sorcery),
    ]);
    let row = card(either).expect("compiles");
    assert_eq!(row.created.len(), 1);
    assert_eq!(row.created.first().map(|d| d.source), Some(filter::SELF));
    for wide in [
        Filter::Any,
        Filter::AnyOf(vec![
            Filter::Type(CardType::Instant),
            Filter::Type(CardType::Creature),
        ]),
    ] {
        assert_eq!(
            card(wide).expect_err("refused"),
            "engine:shield from a spell that may become a permanent"
        );
    }
}

/// A source described by a filter is a filter row of the routine; one that names a
/// target inside a description stays refused by name.
#[test]
fn a_described_source_is_a_filter_row_and_a_named_one_inside_it_refuses() {
    let other = |o| Filter::Not(Box::new(Filter::SameObject(o)));
    let st = Subtypes::default();
    let row = layout::compile(&targeted(other(ObjRef::Source)), &st).expect("compiles");
    assert_eq!(row.created[0].source, filter::PROGRAM);
    assert_eq!(row.created_filters.len(), 1);
    let err = layout::compile(&targeted(other(ObjRef::Target(0))), &st).expect_err("refused");
    assert_eq!(err, "engine:filter same object site");
}

/// CR 615.1, 615.3, 510.2: an activated ability creating both a
/// `PreventToObject` and a `CreateShield` over `ObjRef::Source` stages
/// `SHIELD ctx.self, #65535, #0` and `SHIELD ctx.self, #65535, #1`.
#[test]
fn to_and_by_source_emits_indexed_shields() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 1)),
        abilities: vec![Ability::Activated {
            cost: gx_ir::cost::Cost::default(),
            limits: gx_ir::ability::Limits::default(),
            body: Body {
                effects: vec![
                    Effect::PreventToObject(Box::new(PreventToObject {
                        set: ObjSet::One(ObjRef::Source),
                        combat_only: true,
                    })),
                    Effect::CreateShield(Box::new(CreatedShield {
                        sources: Filter::SameObject(ObjRef::Source),
                        combat_only: true,
                        gain_prevented: false,
                    })),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("source pair compiles");
    let mut text = String::new();
    disassemble(&row.abilities[0].ops, &mut text).expect("disassembles");
    assert!(text.contains("SHIELD ctx.self, #65535, #0"), "{text}");
    assert!(text.contains("SHIELD ctx.self, #65535, #1"), "{text}");
    assert_eq!(row.abilities[0].created.len(), 2);
    assert_eq!(
        (row.abilities[0].created[0].affected, row.abilities[0].created[0].source),
        (filter::SELF, filter::ANY)
    );
    assert_eq!(
        (row.abilities[0].created[1].affected, row.abilities[0].created[1].source),
        (filter::ANY, filter::SELF)
    );
}

/// CR 615.1, 615.7: `Effect::PreventNext` compiles to `SHIELD recipient, #n, #128`
/// for target, object-set and player-set recipients in spells, activated and
/// triggered abilities, with no created definition row.
#[test]
fn prevent_next_compiles_for_target_objects_and_players_with_no_created_def() {
    let st = Subtypes::default();
    let any_target = Target {
        kind: TargetKind::Any,
        filter: Filter::Any,
        players: Players::All,
    };

    // Spell targeting any target: SHIELD r0, #3, #128.
    let mut sp = spell(vec![Effect::PreventNext {
        to: Recipient::Target(0),
        amount: Value::Fixed(3),
    }]);
    if let Some(Ability::Spell(b)) = sp.abilities.first_mut() {
        b.targets = vec![any_target];
    }
    let row = layout::compile(&sp, &st).expect("spell compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).unwrap();
    assert!(text.contains("SHIELD r0, #3, #128"), "{text}");
    assert!(row.created.is_empty(), "plain shield needs no ReplDef");

    // Activated (target creature via Objects) and triggered (you via Players).
    let act_body = Body {
        targets: vec![creature_target()],
        effects: vec![Effect::PreventNext {
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(0))),
            amount: Value::Fixed(2),
        }],
        ..Default::default()
    };
    let trig_body = Body {
        effects: vec![Effect::PreventNext {
            to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
            amount: Value::Fixed(1),
        }],
        ..Default::default()
    };
    let perm = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        abilities: vec![
            Ability::Activated {
                cost: gx_ir::cost::Cost::default(),
                limits: gx_ir::ability::Limits::default(),
                body: act_body,
            },
            Ability::Triggered {
                event: TriggerEvent::ZoneChange {
                    from: None,
                    to: Zone::Battlefield,
                    objects: Filter::SameObject(ObjRef::Source),
                },
                body: trig_body,
            },
        ],
        ..Card::default()
    };
    let row = layout::compile(&perm, &st).expect("abilities compile");
    let mut act_text = String::new();
    disassemble(&row.abilities[0].ops, &mut act_text).unwrap();
    assert!(act_text.contains("SHIELD r0, #2, #128"), "{act_text}");
    assert!(row.abilities[0].created.is_empty());

    let mut trig_text = String::new();
    disassemble(&row.triggers[0].ops, &mut trig_text).unwrap();
    assert!(
        trig_text.contains("SHIELD ctx.controller, #1, #128"),
        "{trig_text}"
    );
    assert!(row.triggers[0].created.is_empty());
}

/// Non-constant, zero/negative and out-of-range `Effect::PreventNext` amounts
/// refuse by name.
#[test]
fn prevent_next_refuses_zero_amounts() {
    let st = Subtypes::default();
    let check = |amount: Value, want: &str| {
        let card = spell(vec![Effect::PreventNext {
            to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
            amount,
        }]);
        assert_eq!(layout::compile(&card, &st).unwrap_err(), want);
    };
    check(Value::Fixed(0), "engine:prevent next zero");
    check(Value::Fixed(-1), "engine:prevent next zero");
    check(Value::Fixed(0xFFFF), "engine:prevent next amount");
}

/// CR 615.1, 615.3, 510.2: a body creating both a `PreventToObject` and a
/// `CreateShield` over `Target(0)` stages `SHIELD r0, #65535, #0` and
/// `SHIELD r0, #65535, #1` with the two definitions in instruction order.
#[test]
fn to_and_by_pair_emits_indexed_shields() {
    let mut card = spell(vec![
        Effect::PreventToObject(Box::new(PreventToObject {
            set: ObjSet::One(ObjRef::Target(0)),
            combat_only: true,
        })),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::SameObject(ObjRef::Target(0)),
            combat_only: true,
            gain_prevented: false,
        })),
    ]);
    if let Some(Ability::Spell(b)) = card.abilities.first_mut() {
        b.targets = vec![creature_target()];
    }
    let row = layout::compile(&card, &Subtypes::default()).expect("pair compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("disassembles");
    assert!(text.contains("SHIELD r0, #65535, #0"), "{text}");
    assert!(text.contains("SHIELD r0, #65535, #1"), "{text}");
    assert_eq!(row.created.len(), 2);
    assert_eq!((row.created[0].affected, row.created[0].source), (filter::SELF, filter::ANY));
    assert_eq!((row.created[1].affected, row.created[1].source), (filter::ANY, filter::SELF));
    assert_eq!((row.created[0].qualifier, row.created[1].qualifier), (qual::COMBAT, qual::COMBAT));
}

/// CR 120.7, 608.2d, 609.7a, 615.1, 615.6, 615.8:
/// `Effect::PreventNextFromChosenSource` compiles to `CHOOSE_OBJS` with
/// `SOURCE_WORD` (`65024`) plus `FOR_EACH_IN s0` staging a `ONCE` shield
/// (`#129` fixed, `#130` any), with no created `ReplDef`, and refuses in mana abilities.
#[test]
fn prevent_next_from_chosen_source_compiles_for_all_recipient_shapes() {
    use gx_ir::filter::Colour;
    let st = Subtypes::default();
    let act = |effects| Ability::Activated {
        cost: gx_ir::cost::Cost::default(),
        limits: gx_ir::ability::Limits::default(),
        body: Body {
            effects,
            ..Default::default()
        },
    };
    let dis = |ops: &[_]| {
        let mut s = String::new();
        disassemble(ops, &mut s).unwrap();
        s
    };
    let eff = |sources, to| Effect::PreventNextFromChosenSource { sources, to };
    let you = Some(Recipient::Players(PlayerSet::One(PlayerRef::You)));
    let host = Some(Recipient::Objects(ObjSet::One(ObjRef::AttachedToSourceLki)));
    let br = Filter::AnyOf(vec![Filter::Colour(Colour::B), Filter::Colour(Colour::R)]);
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![
            act(vec![eff(Filter::Colour(Colour::R), you)]),
            act(vec![eff(Filter::Any, host)]),
            act(vec![eff(br, None)]),
        ],
        ..Card::default()
    };
    let row = layout::compile(&card, &st).unwrap();
    let (t0, t1, t2) = (
        dis(&row.abilities[0].ops),
        dis(&row.abilities[1].ops),
        dis(&row.abilities[2].ops),
    );
    assert!(
        t0.contains("CHOOSE_OBJS")
            && row.abilities[0].words.contains(&gx_prog::op::choose_objs::pack(1, 1, gx_prog::op::choose_objs::SOURCE))
    );
    // The chosen source's colours ride above the form (CR 615.9): red 8, black
    // or red 12, in the high byte.
    assert!(t0.contains("SHIELD ctx.controller, r") && t0.contains(", #2177"));
    assert!(t1.contains("GET r") && t1.contains(", #129") && row.abilities[0].created.is_empty());
    assert!(t2.contains("SHIELD #0, r") && t2.contains(", #3202"));

    let mut sp = spell(vec![eff(
        Filter::Type(CardType::Artifact),
        Some(Recipient::Target(0)),
    )]);
    if let Some(Ability::Spell(b)) = sp.abilities.first_mut() {
        b.targets = vec![creature_target()];
    }
    let ts = dis(&layout::compile(&sp, &st).unwrap().ops);
    assert!(ts.contains("SHIELD r0, r") && ts.contains(", #8321"));

    // CR 609.7b: the row can't check again who controls the source.
    let yours = Filter::Controller(gx_ir::filter::Relation::You);
    assert_eq!(
        layout::compile(&spell(vec![eff(yours, None)]), &st).unwrap_err(),
        "engine:prevent next from chosen source filter"
    );

    let mana = Card {
        types: vec![CardType::Artifact],
        abilities: vec![act(vec![
            Effect::AddMana(vec![(Mana::W, 1)]),
            eff(Filter::Any, None),
        ])],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&mana, &st).unwrap_err(),
        "engine:prevent next from chosen source in a mana ability"
    );
}

/// CR 614.9, 615.7: `Effect::RedirectNext` stages the shield of its inner
/// effect with a redirect form: `#144` to this permanent, `#145` to the
/// controller (all the damage this turn as `#65535`), `#146` and `#147` for a
/// chosen source; a chosen source with destination this, and a host, refuse.
#[test]
fn redirect_next_compiles_to_the_redirect_forms() {
    let st = Subtypes::default();
    let redirect = |shield: Effect, dest| {
        let body = Body {
            targets: vec![creature_target()],
            effects: vec![Effect::RedirectNext {
                shield: Box::new(shield),
                dest,
            }],
            ..Default::default()
        };
        let card = Card {
            abilities: vec![Ability::Spell(body)],
            ..Card::default()
        };
        layout::compile(&card, &st).map(|row| {
            let mut text = String::new();
            disassemble(&row.ops, &mut text).unwrap();
            text
        })
    };
    let next = |n| Effect::PreventNext {
        to: Recipient::Objects(ObjSet::One(ObjRef::Target(0))),
        amount: Value::Fixed(n),
    };
    let chosen = Effect::PreventNextFromChosenSource {
        sources: Filter::Any,
        to: Some(Recipient::Objects(ObjSet::One(ObjRef::Target(0)))),
    };
    let text = redirect(next(1), RedirectTo::Source).expect("to this compiles");
    assert!(text.contains("#1, #144"), "{text}");
    let text = redirect(next(65535), RedirectTo::Controller).expect("all of it compiles");
    assert!(text.contains("#65535, #145"), "{text}");
    let text = redirect(chosen.clone(), RedirectTo::Controller).expect("chosen source compiles");
    assert!(text.contains("#146"), "{text}");
    assert!(redirect(chosen, RedirectTo::Source).is_err());
    assert!(redirect(next(1), RedirectTo::AttachedHost).is_err());
}

/// CR 105.2, 608.2d, 615.1: `CreatedShield` with `Filter::Colour` compiles its
/// source filter to `COLOUR_W + WUBRG` across all five arms of `ChooseAmong`.
#[test]
fn colour_created_shields_compile_all_five_arms() {
    use gx_ir::filter::Colour;
    let colours = [Colour::W, Colour::U, Colour::B, Colour::R, Colour::G];
    let arms = colours
        .iter()
        .map(|&c| {
            vec![Effect::CreateShield(Box::new(CreatedShield {
                sources: Filter::Colour(c),
                combat_only: false,
                gain_prevented: false,
            }))]
        })
        .collect();
    let row = layout::compile(
        &spell(vec![Effect::ChooseAmong(arms)]),
        &Subtypes::default(),
    )
    .expect("five-colour shield choice compiles");
    assert_eq!(row.created.len(), 5);
    for (i, def) in row.created.iter().enumerate() {
        assert_eq!(def.kind, replace::kind::DAMAGE_DEALT);
        assert_eq!(def.qualifier, qual::ANY);
        assert_eq!(def.flags, flags::PREVENTION);
        assert_eq!(def.affected, filter::ANY);
        assert_eq!(def.source, filter::COLOUR_W + i as u16);
    }
}

/// CR 614.9, 615.5, 615.8: `Effect::NextTimeFrom` stages one `ONCE` row of the form of
/// what follows, over a target or a chosen source.
#[test]
fn the_next_damage_of_one_source_compiles_to_the_form_of_what_follows() {
    use gx_ir::shield::{NextSource, NextThen, NextTime};
    use gx_prog::op;
    let text = |from, to, then| {
        let card = spell(vec![Effect::NextTimeFrom(Box::new(NextTime { from, to, then }))]);
        layout::compile(&card, &Subtypes::default()).map(|row| {
            let mut s = String::new();
            disassemble(&row.ops, &mut s).unwrap();
            s
        })
    };
    let you = || Some(Recipient::Players(PlayerSet::One(PlayerRef::You)));
    for (then, fixed, any) in [
        (NextThen::Prevented, op::SHIELD_ONCE_SOURCE, op::SHIELD_ONCE_SOURCE_ANY),
        (NextThen::GainLife, op::SHIELD_ONCE_SOURCE_GAIN, op::SHIELD_ONCE_SOURCE_ANY_GAIN),
        (NextThen::ExileTop, op::SHIELD_ONCE_SOURCE_EXILE, op::SHIELD_ONCE_SOURCE_ANY_EXILE),
        (NextThen::ToItsController, op::SHIELD_ONCE_SOURCE_BACK, op::SHIELD_ONCE_SOURCE_ANY_BACK),
    ] {
        for (to, form) in [(you(), fixed), (None, any)] {
            assert!(op::once_source(form) && op::once_source_any(form) == to.is_none());
            let chosen = text(NextSource::Chosen(Filter::Any), to.clone(), then).expect("chosen");
            assert!(chosen.contains("CHOOSE_OBJS") && chosen.contains(&format!("#{form}")));
            let this = text(NextSource::Object(ObjRef::Source), to, then).expect("this");
            assert!(!this.contains("CHOOSE_OBJS") && this.contains(&format!("#{form}")), "{this}");
        }
    }
    let host = NextSource::Object(ObjRef::AttachedToSource);
    assert!(text(host, None, NextThen::Prevented).is_err());
}
