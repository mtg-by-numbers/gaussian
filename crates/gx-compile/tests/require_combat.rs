//! Compilation of `Rule::MustBeBlocked`, `Rule::MustBeBlockedByAllMatching`,
//! and `Rule::MustAttackHostController` (CR 508.1d, 509.1c) to combat checks.

gx_alloc::install!();

use gx_compile::{filter::Subtypes, layout, rule, statics};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_prog::combat::{Check, Kind, Scope as CheckScope, flags};
use gx_prog::filter::{Candidate, Filter as ProgFilter, FilterCx, test as filter_test};

fn sa(scope: IrScope, cond: Option<StaticCond>, r: Rule) -> StaticAbility {
    StaticAbility { scope, cond, changes: vec![Change::Rule(Box::new(r))] }
}

fn bf(filter: Filter) -> IrScope {
    IrScope::Objects(ObjSet::Zone { zone: Zone::Battlefield, players: None, filter })
}

#[test]
fn rule_codes_and_layer_bits() {
    let fly = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Keyword(Keyword::Flying)]);
    let reach = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Keyword(Keyword::Reach)]);
    let (r_must, r_fly, r_reach, r_host) = (
        Rule::MustBeBlocked,
        Rule::MustBeBlockedByAllMatching(fly),
        Rule::MustBeBlockedByAllMatching(reach),
        Rule::MustAttackHostController,
    );
    assert_eq!(r_must.code(), (11, 0));
    assert_eq!(r_fly.code().0, 12);
    assert_ne!(r_fly.code(), r_reach.code());
    assert_eq!(r_host.code(), (13, 0));
    for r in [&r_must, &r_fly, &r_host] {
        assert_eq!((rule::bits(r), rule::op(r)), (None, None));
    }
}

#[test]
fn must_be_blocked_and_filtered_lure_compile_to_checks() {
    let st = Subtypes::default();
    let scopes = [
        (IrScope::This, CheckScope::SelfOnly),
        (IrScope::Objects(ObjSet::One(ObjRef::Source)), CheckScope::SelfOnly),
        (IrScope::Attached, CheckScope::Attached),
        (bf(Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Controller(Relation::You)])), CheckScope::YourCreatures),
        (bf(Filter::Type(CardType::Creature)), CheckScope::AllCreatures),
    ];
    for (sc, want) in scopes {
        let mut combat = Vec::new();
        let row = statics::row(&sa(sc, None, Rule::MustBeBlocked), &st, &mut combat).unwrap();
        assert!(row.parts.is_empty());
        assert_eq!(combat, vec![Check { kind: Kind::BeBlockedRequire, scope: want, ..Check::NONE }]);
    }

    let fly = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Keyword(Keyword::Flying)]);
    let mut combat = Vec::new();
    let row = statics::row(&sa(IrScope::This, None, Rule::MustBeBlockedByAllMatching(fly)), &st, &mut combat).unwrap();
    assert!(row.parts.is_empty());
    assert_eq!((combat[0].kind, combat[0].scope, combat[0].who), (Kind::LureRequire, CheckScope::SelfOnly, ProgFilter::ANY));
    let creature = u128::from(gx_compile::layout::types::CREATURE);
    let flying = u128::from(gx_prog::op::d02_ir_program_filters::signature_keywords::FLYING) << gx_prog::filter::sig::KEYWORDS;
    assert!(filter_test(&combat[0].by, &Candidate { sig: creature | flying, ..Candidate::default() }, &FilterCx::EMPTY));
    assert!(!filter_test(&combat[0].by, &Candidate { sig: creature, ..Candidate::default() }, &FilterCx::EMPTY));
}

#[test]
fn must_attack_host_controller_and_refusals() {
    let st = Subtypes::default();
    let all = bf(Filter::Type(CardType::Creature));
    let mut combat = Vec::new();
    let row = statics::row(&sa(all.clone(), Some(StaticCond::SourceUntapped), Rule::MustAttackHostController), &st, &mut combat).unwrap();
    assert!(row.parts.is_empty() && row.cond == statics::cond::NONE);
    assert_eq!(combat, vec![Check { kind: Kind::AttackHostController, scope: CheckScope::AllCreatures, flags: flags::SOURCE_UNTAPPED, ..Check::NONE }]);

    let mut combat = Vec::new();
    assert_eq!(statics::row(&sa(all, Some(StaticCond::Monarch), Rule::MustAttackHostController), &st, &mut combat), Err("engine:combat req condition".into()));
    let goblin = bf(Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Subtype("Goblin".into())]));
    assert_eq!(statics::row(&sa(goblin, None, Rule::MustAttackHostController), &st, &mut combat), Err("engine:attack host controller scope".into()));

    let spell = Card {
        types: vec![CardType::Instant],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target { kind: TargetKind::Object(Zone::Battlefield), filter: Filter::Type(CardType::Creature), players: Players::All }],
            effects: vec![Effect::Continuous(Continuous { on: Recipient::Objects(ObjSet::One(ObjRef::Target(0))), changes: vec![Change::Rule(Box::new(Rule::MustBeBlocked))], duration: Duration::EndOfTurn })],
            ..Default::default()
        })],
        ..Card::default()
    };
    assert_eq!(layout::compile(&spell, &st).unwrap_err(), "engine:combat req effect");
}
