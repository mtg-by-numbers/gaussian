//! Compilation of `Rule::MustBeBlockedByAll` (CR 509.1c) to `Kind::LureRequire`
//! combat checks and `Effect::ChooseOne([Tap, Untap])` (CR 701.26a-b, 608.2d)
//! to option choices.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_prog::combat::{Check, Kind, Scope as CheckScope, flags};
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::{Arg, Instr, OPTION_BASE, Opcode};

fn static_with(scope: IrScope, cond: Option<StaticCond>, changes: Vec<Change>) -> StaticAbility {
    StaticAbility {
        scope,
        changes,
        cond,
    }
}

fn lure_change() -> Change {
    Change::Rule(Box::new(Rule::MustBeBlockedByAll))
}

#[test]
fn must_be_blocked_by_all_compiles_to_lure_require_across_supported_scopes() {
    let st = Subtypes::default();
    let cases = [
        (IrScope::This, CheckScope::SelfOnly),
        (
            IrScope::Objects(ObjSet::One(ObjRef::Source)),
            CheckScope::SelfOnly,
        ),
        (IrScope::Attached, CheckScope::Attached),
        (
            IrScope::Objects(ObjSet::One(ObjRef::AttachedToSource)),
            CheckScope::Attached,
        ),
        (
            IrScope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                ]),
            }),
            CheckScope::YourCreatures,
        ),
        (
            IrScope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::Opponent),
                ]),
            }),
            CheckScope::OpponentsCreatures,
        ),
        (
            IrScope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            }),
            CheckScope::AllCreatures,
        ),
    ];

    for (ir_scope, want_scope) in cases {
        let mut combat = Vec::new();
        let row = statics::row(
            &static_with(ir_scope.clone(), None, vec![lure_change()]),
            &st,
            &mut combat,
        )
        .expect("lure static compiles");
        assert!(row.parts.is_empty(), "{ir_scope:?}");
        assert_eq!(
            combat,
            vec![Check {
                kind: Kind::LureRequire,
                scope: want_scope,
                flags: 0,
                pips: [0; 8],
                who: ProgFilter::ANY,
                by: ProgFilter::ANY,
                ..Check::NONE
            }],
            "{ir_scope:?}"
        );
    }
}

#[test]
fn lure_require_handles_conditions_combined_changes_and_refusals() {
    let st = Subtypes::default();

    let mut combat = Vec::new();
    let row = statics::row(
        &static_with(
            IrScope::This,
            Some(StaticCond::SourceUntapped),
            vec![lure_change()],
        ),
        &st,
        &mut combat,
    )
    .expect("untapped lure compiles");
    assert!(row.parts.is_empty());
    assert_eq!(row.cond, statics::cond::NONE);
    assert_eq!(combat[0].flags, flags::SOURCE_UNTAPPED);

    let mut combat = Vec::new();
    let row = statics::row(
        &static_with(
            IrScope::Attached,
            None,
            vec![
                Change::Pump {
                    power: Amount::Fixed(1),
                    toughness: Amount::Fixed(1),
                },
                lure_change(),
            ],
        ),
        &st,
        &mut combat,
    )
    .expect("pump + lure compiles");
    assert_eq!(row.parts.len(), 1);
    assert_eq!(combat.len(), 1);
    assert_eq!(combat[0].kind, Kind::LureRequire);
    assert_eq!(combat[0].scope, CheckScope::Attached);

    let mut combat = Vec::new();
    assert_eq!(
        statics::row(
            &static_with(
                IrScope::This,
                Some(StaticCond::Monarch),
                vec![lure_change()]
            ),
            &st,
            &mut combat,
        ),
        Err("engine:lure condition".to_owned())
    );

    let narrowed = IrScope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Subtype("Goblin".to_owned()),
        ]),
    });
    // The set is named by the check's `who`, over everyone's creatures (CR 509.1c).
    let mut combat = Vec::new();
    statics::row(&static_with(narrowed, None, vec![lure_change()]), &st, &mut combat)
        .expect("a lure on a set compiles");
    assert_eq!(combat[0].scope, CheckScope::AllCreatures);
    assert!(!combat[0].who.is_any());

    let target_creature = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };

    let spell = Card {
        types: vec![CardType::Instant],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            targets: vec![target_creature],
            effects: vec![Effect::Continuous(Continuous {
                on: Recipient::Objects(ObjSet::One(ObjRef::Target(0))),
                changes: vec![lure_change()],
                duration: Duration::EndOfTurn,
            })],
            ..Default::default()
        })],
        ..Card::default()
    };
    // An effect's lure is a rule bit of the creature, not a check of a face.
    let row = layout::compile(&spell, &st).expect("an effect's lure compiles");
    assert!(row.combat.is_empty());
    assert_eq!(
        row.effects.spell[0][0].op,
        statics::Op::Rule(gx_compile::rule::BLOCKED_BY_ALL)
    );
}

#[test]
fn choose_one_tap_or_untap_compiles_to_option_choice_with_tap_and_untap() {
    let target = ObjSet::One(ObjRef::Target(0));
    let choice = Effect::ChooseOne(Box::new([
        vec![Effect::Tap(target.clone())],
        vec![Effect::Untap(target)],
    ]));

    let spell = |effect: Effect| Card {
        types: vec![CardType::Instant],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![effect],
            ..Default::default()
        })],
        ..Card::default()
    };

    let opt_row = layout::compile(
        &spell(Effect::May(vec![choice.clone()])),
        &Subtypes::default(),
    )
    .expect("optional tap or untap compiles");
    let opt_ops: Vec<Instr> = opt_row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    let picks: Vec<&Instr> = opt_ops
        .iter()
        .filter(|i| i.op == Opcode::ChooseValue)
        .collect();
    assert_eq!(picks.len(), 1);
    assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 3));
    assert!(opt_ops.iter().all(|i| i.op != Opcode::ChooseMay));
    assert_eq!(opt_ops.iter().filter(|i| i.op == Opcode::Tap).count(), 1);
    assert_eq!(opt_ops.iter().filter(|i| i.op == Opcode::Untap).count(), 1);

    let req_row = layout::compile(&spell(choice), &Subtypes::default())
        .expect("mandatory tap or untap compiles");
    let req_ops: Vec<Instr> = req_row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    let picks: Vec<&Instr> = req_ops
        .iter()
        .filter(|i| i.op == Opcode::ChooseValue)
        .collect();
    assert_eq!(picks.len(), 1);
    assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 2));
}
