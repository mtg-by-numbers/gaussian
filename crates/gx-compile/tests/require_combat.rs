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
    let key = |r: &Rule| gx_ir::statics::key(&Change::Rule(Box::new(r.clone())));
    assert_eq!(key(&r_must), (4, 11, 0, None));
    assert_eq!(key(&r_fly).1, 12);
    assert_ne!(key(&r_fly), key(&r_reach));
    assert_eq!(key(&r_host), (4, 13, 0, None));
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

    let spell = |rule: Rule| Card {
        types: vec![CardType::Instant],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target { kind: TargetKind::Object(Zone::Battlefield), filter: Filter::Type(CardType::Creature), players: Players::All }],
            effects: vec![Effect::Continuous(Continuous { on: Recipient::Objects(ObjSet::One(ObjRef::Target(0))), changes: vec![Change::Rule(Box::new(rule))], duration: Duration::EndOfTurn })],
            ..Default::default()
        })],
        ..Card::default()
    };
    // CR 611.2c: an effect's "must be blocked" is a rule bit; the rules that
    // name a blocker or a player have no bit and still refuse by name.
    let row = layout::compile(&spell(Rule::MustBeBlocked), &st).expect("an effect compiles");
    assert_eq!(row.effects.spell[0][0].op, statics::Op::Rule(gx_compile::rule::BE_BLOCKED));
    for (rule, why) in [
        (Rule::MustAttackHostController, "engine:combat req effect"),
        (Rule::MustBeBlockedByAllMatching(Filter::Keyword(Keyword::Flying)), "engine:lure effect"),
    ] {
        assert_eq!(layout::compile(&spell(rule), &st).unwrap_err(), why);
    }
}

#[test]
fn release_require_combat_cards_compile_to_checks() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("require_combat: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = gx_front::lower::index::Index::open(&rel).expect("lowered cache index");
    let st = Subtypes::default();

    let must_be_blocked = [
        "d91d5d22-9f94-4a41-9970-0a8ddd2f7711",
        "1c4918e6-3810-458e-a11b-949bbc43e7cc",
        "a23293cf-4352-4ce6-8a68-3b30f908e137",
        "61f84dbb-e9bb-45b1-a30e-c631be6ad25c",
        "cb69e07c-c831-4992-8089-3a3a1278c45b",
    ];
    for id in must_be_blocked {
        let lowered = ix.lower_one(id).expect("read").expect("lowered");
        let compiled = layout::compile(&lowered.card, &st)
            .unwrap_or_else(|e| panic!("compile({id}) failed: {e}"));
        assert!(
            compiled.combat.iter().any(|c| {
                c.kind == Kind::BeBlockedRequire
                    && c.scope == CheckScope::SelfOnly
                    && c.by == ProgFilter::ANY
            }),
            "{id}: expected BeBlockedRequire in {:?}",
            compiled.combat
        );
    }

    let host_id = "c5f360dc-fe4e-4796-b5c1-468cbd0f6d24";
    let host = layout::compile(&ix.lower_one(host_id).expect("read").expect("lowered").card, &st)
        .expect("host-controller attack aura compiles");
    assert!(
        host.combat.iter().any(|c| {
            c.kind == Kind::AttackHostController && c.scope == CheckScope::AllCreatures
        }),
        "{host_id}: expected AttackHostController in {:?}",
        host.combat
    );

    let lure_id = "d18e60ed-ab6e-4b73-88f6-caa3f8e9c78e";
    let lure = layout::compile(&ix.lower_one(lure_id).expect("read").expect("lowered").card, &st)
        .expect("flying lure creature compiles");
    let check = lure
        .combat
        .iter()
        .find(|c| c.kind == Kind::LureRequire && c.scope == CheckScope::SelfOnly)
        .expect("LureRequire check");
    let creature = u128::from(gx_compile::layout::types::CREATURE);
    let flying = u128::from(gx_prog::op::d02_ir_program_filters::signature_keywords::FLYING)
        << gx_prog::filter::sig::KEYWORDS;
    assert!(filter_test(
        &check.by,
        &Candidate { sig: creature | flying, ..Candidate::default() },
        &FilterCx::EMPTY
    ));
    assert!(!filter_test(
        &check.by,
        &Candidate { sig: creature, ..Candidate::default() },
        &FilterCx::EMPTY
    ));
}
