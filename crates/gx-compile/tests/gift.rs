//! Gift compile: the row's `gift` flag, a promised-only target's
//! `gift_only`, the trigger row's `cond::GIFT_PROMISED`, and the routine's
//! `prop::GIFT_PROMISED` guard and `prop::GIFTED` seat (CR 702.174a, 702.174b,
//! 702.174j, 702.174m). Two bad shapes refuse: a gift-only target before a
//! plain one, and a gift-only target read outside a gift-promised branch.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::value::Value;
use gx_prog::spell::cond;

fn gift_draw() -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::GiftedPlayer), Value::Fixed(1))
}

fn enters() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::SameObject(ObjRef::Source),
    }
}

fn instant() -> Card {
    Card {
        types: vec![CardType::Instant],
        cost: Some(ManaCost {
            generic: 0,
            ..ManaCost::default()
        }),
        abilities: vec![
            Ability::Keyword(Keyword::Gift),
            Ability::Spell(Body {
                targets: vec![
                    Target {
                        kind: TargetKind::Player,
                        filter: Filter::Any,
                        players: Players::All,
                    },
                    Target {
                        kind: TargetKind::GiftOnly(TargetBase::Object(Zone::Battlefield)),
                        filter: Filter::Any,
                        players: Players::All,
                    },
                ],
                effects: vec![
                    Effect::If {
                        cond: Cond::GiftPromised,
                        then: vec![gift_draw()],
                        otherwise: Vec::new(),
                    },
                    Effect::If {
                        cond: Cond::GiftPromised,
                        then: vec![
                            Effect::Draw(PlayerSet::One(PlayerRef::Target(0)), Value::Fixed(3)),
                            Effect::Tap(ObjSet::One(ObjRef::Target(1))),
                        ],
                        otherwise: vec![Effect::Draw(
                            PlayerSet::One(PlayerRef::Target(0)),
                            Value::Fixed(1),
                        )],
                    },
                ],
                ..Default::default()
            }),
        ],
        ..Card::default()
    }
}

fn creature() -> Card {
    Card {
        types: vec![CardType::Creature],
        cost: Some(ManaCost {
            generic: 0,
            ..ManaCost::default()
        }),
        pt: Some((4, 4)),
        abilities: vec![
            Ability::Keyword(Keyword::Gift),
            Ability::Triggered {
                event: enters(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::Intervening(Cond::GiftPromised), gift_draw()],
                    ..Default::default()
                },
            },
            Ability::Triggered {
                event: enters(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![
                        Effect::Intervening(Cond::GiftPromised),
                        Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2)),
                    ],
                    ..Default::default()
                },
            },
        ],
        ..Card::default()
    }
}

#[test]
fn the_instant_row_sets_gift_marks_its_gift_only_target_and_reads_the_facts() {
    let row = layout::compile(&instant(), &Subtypes::default()).expect("the gift instant compiles");
    assert!(row.gift, "the row's gift flag");
    assert_eq!(row.targets.len(), 2);
    assert!(!row.targets[0].gift_only);
    assert!(row.targets[1].gift_only, "{:?}", row.targets[1]);

    let want = assemble_text(
        "GET r2, ctx.self, #11\n\
         NE r2, r2, #0\n\
         JUMP_IF r2, #4\n\
         JUMP #6\n\
         GET r3, ctx.self, #12\n\
         DRAW r3, #1\n\
         GET r4, ctx.self, #11\n\
         NE r4, r4, #0\n\
         JUMP_IF r4, #11\n\
         DRAW r0, #1\n\
         JUMP #13\n\
         DRAW r0, #3\n\
         TAP r1\n\
         RET",
    )
    .expect("expected ops");
    assert_eq!(format!("{:?}", row.ops), format!("{want:?}"));
}

#[test]
fn the_permanent_rows_carry_the_gift_promised_condition_and_guard() {
    let row =
        layout::compile(&creature(), &Subtypes::default()).expect("the gift creature compiles");
    assert!(row.gift, "the row's gift flag");
    assert_eq!(row.triggers.len(), 2, "{:?}", row.triggers);
    for trig in &row.triggers {
        assert_eq!(trig.cond.kind, cond::GIFT_PROMISED);
    }
    let gift = assemble_text(
        "GET r0, ctx.self, #11\n\
         NE r0, r0, #0\n\
         JUMP_IF r0, #4\n\
         RET\n\
         GET r1, ctx.self, #12\n\
         DRAW r1, #1\n\
         RET",
    )
    .expect("expected gift ops");
    let own = assemble_text(
        "GET r0, ctx.self, #11\n\
         NE r0, r0, #0\n\
         JUMP_IF r0, #4\n\
         RET\n\
         GAIN_LIFE ctx.controller, #2\n\
         RET",
    )
    .expect("expected own ops");
    let ops: Vec<String> = row
        .triggers
        .iter()
        .map(|t| format!("{:?}", t.ops))
        .collect();
    assert_eq!(ops, vec![format!("{gift:?}"), format!("{own:?}")]);
}

#[test]
fn a_gift_only_target_before_a_plain_one_refuses() {
    let mut card = instant();
    let Ability::Spell(b) = &mut card.abilities[1] else {
        panic!("the spell");
    };
    b.targets.swap(0, 1);
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).unwrap_err(),
        "compile:gift target order"
    );
}

#[test]
fn a_gift_only_target_read_outside_the_promise_refuses() {
    let mut card = instant();
    let Ability::Spell(b) = &mut card.abilities[1] else {
        panic!("the spell");
    };
    b.targets = vec![Target {
        kind: TargetKind::GiftOnly(TargetBase::Player),
        filter: Filter::Any,
        players: Players::All,
    }];
    b.effects = vec![Effect::GainLife(
        PlayerSet::One(PlayerRef::Target(0)),
        Value::Fixed(1),
    )];
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).unwrap_err(),
        "compile:gift target outside promise"
    );
}
