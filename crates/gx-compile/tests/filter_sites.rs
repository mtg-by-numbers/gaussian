//! The filter site table (`gx_compile::filter::sites`, issue 4382): every site
//! against every guarded fact is filled or refused, and the compiler agrees
//! with the table. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::sites::{Fact, SITES, UNGUARDED, bits};
use gx_compile::filter::{Site, Subtypes, compile_regs, compile_with, fills};
use gx_ir::arith::Expr;
use gx_ir::filter::{
    Arrival, CardType, ColourAmong, CombatHistory, Filter, KeywordFamily, ObjRef, Prop, Relation, SharedProp,
};
use gx_ir::value::{Cmp, Value};

/// The source's own power: a value the game reads once per test, which every
/// site that fills operands reads (CR 113.7a).
fn computed() -> Value {
    Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)))
}

/// `f` at `row`: an op of a routine reads a computed value from the register its
/// routine filled first (CR 608.2h), so it compiles through `compile_regs`.
fn at(row: &gx_compile::filter::sites::Row, f: &Filter) -> Result<gx_prog::filter::Filter, String> {
    let st = Subtypes::default();
    if row.fills == fills::ROUTINE {
        return compile_regs(f, &st, &[(computed(), 0)], None);
    }
    compile_with(f, row.site, &st, row.fills)
}

/// One filter that reads `fact` and nothing else a site could refuse.
fn reading(fact: Fact) -> Filter {
    let creature = Filter::Type(CardType::Creature);
    let one = |f: Filter| Filter::AllOf(vec![creature.clone(), f]);
    match fact {
        Fact::X => one(Filter::Compare(Prop::Power, Cmp::Le, Value::X)),
        Fact::Operands => one(Filter::Compare(Prop::Power, Cmp::Ge, computed())),
        Fact::Targets => one(Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0))))),
        Fact::Defending => one(Filter::Controller(Relation::DefendingPlayerOfSource)),
        Fact::EventPlayer => one(Filter::Controller(Relation::EventSubject)),
        Fact::Counters => one(Filter::Counters {
            kind: gx_ir::effect::Counter::PlusOne,
            cmp: Cmp::Ge,
            value: Value::Fixed(1),
        }),
        Fact::Printed => one(Filter::HasFamily(KeywordFamily::AnyAbility)),
        Fact::Attached => one(Filter::AttachedTo(ObjRef::Source)),
        Fact::SourceCard => one(Filter::SameObject(ObjRef::SourceCard)),
        Fact::Mark => one(Filter::DealtDamageToControllerBySource),
        Fact::Defender => one(Filter::AttackingPlayer(Relation::You)),
        Fact::Chosen => one(Filter::ChosenColour),
        Fact::Subtypes => one(Filter::Subtype("Elf".into())),
        Fact::Commander => one(Filter::Commander),
    }
}

/// The filter of each fact carries that fact's bit and no other guarded one,
/// and the guarded and unguarded bits together class every `needs` bit.
#[test]
fn every_needs_bit_is_classed_and_each_fact_reads_its_own() {
    let guarded = bits(&Fact::ALL);
    assert_eq!(guarded & UNGUARDED, 0, "a bit is both guarded and not");
    assert_eq!(guarded | UNGUARDED, u16::MAX, "a needs bit with no class");
    let st = Subtypes::default();
    for fact in Fact::ALL {
        let f = compile_with(&reading(fact), Site::Other, &st, u16::MAX)
            .unwrap_or_else(|e| panic!("{fact:?} filter does not compile anywhere: {e}"));
        assert_eq!(
            f.needs & guarded & !fact.bit(),
            0,
            "{fact:?} reads another fact"
        );
        assert_ne!(f.needs & fact.bit(), 0, "{fact:?} filter does not read it");
    }
}

/// Each row's fills word is the bits of the facts it declares.
#[test]
fn a_rows_fills_word_is_its_facts() {
    for row in SITES {
        let filled = (row.fills | fills::EVERYWHERE) & bits(&Fact::ALL);
        let declared = Fact::ALL.iter().filter(|&&f| row.fills_fact(f)).copied();
        assert_eq!(filled, bits(&declared.collect::<Vec<_>>()), "{}", row.name);
    }
}

/// Every site against every fact: filled compiles, anything else refuses.
#[test]
fn every_site_fills_or_refuses_every_fact() {
    for row in SITES {
        for fact in Fact::ALL {
            let r = at(row, &reading(fact));
            if row.fills_fact(fact) {
                assert!(
                    r.is_ok(),
                    "{} fills {fact:?}, but it refuses: {r:?}",
                    row.name
                );
            } else {
                assert!(
                    r.is_err(),
                    "{} fills no {fact:?}, but it compiles",
                    row.name
                );
            }
        }
    }
}

/// A spell that costs less when its target passes `f` (CR 601.2c, 601.2f),
/// compiled whole: the reduction tests the target from its characteristics
/// alone, so a fact it does not fill refuses by name.
fn target_reduction(f: Filter) -> Result<gx_compile::layout::Row, String> {
    use gx_ir::ability::Ability;
    use gx_ir::card::Card;
    use gx_ir::casting::Casting;
    use gx_ir::effect::{Body, Players, Target, TargetKind};
    use gx_ir::filter::Zone;
    use gx_ir::flow::Cond;
    let cond = Cond::Is(ObjRef::Target(0), f);
    let rule = Casting::ReduceSelf(vec![(None, 1)]);
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::If(Box::new(cond), Box::new(rule)))),
            Ability::Spell(Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                ..Body::default()
            }),
        ],
        ..Card::default()
    };
    gx_compile::layout::compile(&card, &Subtypes::default())
}

/// Shares a colour with a card in your graveyard (CR 109.3).
fn shares_with_yours() -> Filter {
    use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, SetProp, Zone};
    let set = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    Filter::SharesWithSet(SetProp::Colours, Box::new(set))
}

/// The target reduction fills the status, history, subtype and commander
/// facts of the object, and refuses the rest: unblocked, a chosen value, the
/// attacked player and attachment state read a default there, each by its
/// site's name (issue 4382).
#[test]
fn a_target_reduction_refuses_the_facts_it_does_not_fill() {
    let creature = || Filter::Type(CardType::Creature);
    let all = |f: Filter| Filter::AllOf(vec![creature(), f]);
    let filled = [
        all(Filter::Tapped),
        all(Filter::Commander),
        all(Filter::EnteredThisTurn),
        all(Filter::Subtype("Elf".into())),
    ];
    for f in filled {
        let r = target_reduction(f.clone());
        assert!(r.is_ok(), "{f:?} is filled, but refuses: {:?}", r.err());
    }
    let attacked = "engine:attacked player site";
    let refused = [
        (all(Filter::Unblocked), attacked),
        (all(Filter::ChosenType), "engine:chosen value site"),
        (all(Filter::AttackingPlayer(Relation::You)), attacked),
        (all(Filter::AttackedControllerThisCombat), attacked),
        (
            all(Filter::AttackingPlayerOrWalker(Relation::You)),
            attacked,
        ),
        (
            all(Filter::AttachedTo(ObjRef::Source)),
            "engine:target reduction of an attachment",
        ),
        (
            all(shares_with_yours()),
            "engine:target reduction of another fact",
        ),
    ];
    for (f, name) in refused {
        let e = target_reduction(f.clone()).expect_err(&format!("{f:?} compiles"));
        assert_eq!(e, name, "{f:?}");
    }
}

/// One sample of every IR filter shape.
fn samples() -> Vec<Filter> {
    use Filter as F;
    use gx_ir::filter::{Colour, Supertype, Zone};
    let (o, n, r) = (ObjRef::Source, Value::Fixed(1), Relation::You);
    let t = || Box::new(F::Token);
    vec![
        F::Any,
        F::AllOf(vec![F::Token]),
        F::AnyOf(vec![F::Token]),
        F::Not(t()),
        F::Type(CardType::Creature),
        F::Subtype("Elf".into()),
        F::Supertype(Supertype::Legendary),
        F::Colour(Colour::R),
        F::Colourless,
        F::Multicoloured,
        F::Controller(r),
        F::Owner(r),
        F::Zone(Zone::Graveyard),
        F::SameObject(o),
        F::Compare(Prop::Power, Cmp::Ge, n.clone()),
        F::Tapped,
        F::Attacking,
        F::Blocking,
        F::Token,
        F::Card,
        F::Permanent,
        F::Spell,
        F::Keyword(gx_ir::keyword::Keyword::Flying),
        F::Commander,
        F::ChosenType,
        F::ChosenColour,
        F::ChosenName,
        F::ChosenQuality(gx_ir::filter::ChosenQuality::Parity),
        F::Parity(Prop::ManaValue, true),
        F::CounterParity(false),
        F::AttackingPlayer(r),
        F::Counters {
            kind: gx_ir::effect::Counter::PlusOne,
            cmp: Cmp::Ge,
            value: n,
        },
        F::DealtDamageToControllerBySource,
        F::ExiledWith { link: 0 },
        F::AttackedControllerThisCombat,
        F::Transformed,
        F::Unblocked,
        F::EnteredThisTurn,
        F::WasDealtDamageThisTurn,
        F::AttackedThisTurn,
        F::DealtDamageThisTurn,
        F::AttachedTo(o),
        F::Modified,
        F::Equipped,
        F::Enchanted,
        F::HasFamily(KeywordFamily::Convoke),
        F::AttackingPlayerOrWalker(r),
        F::Named("Stand-in".into()),
        F::Nameless,
        F::SharesNameWith(ObjRef::Target(0)),
        F::CastFrom(Zone::Hand),
        F::EnteredFrom(Zone::Graveyard),
        F::ManaWasSpent,
        F::IsAttached,
        F::WasCast,
        F::HadToAttack,
        F::BlockedBy(o),
        F::WasDealtDamageBy(o),
        F::ConvokedSource,
        F::DealtDamageTo(o),
        F::Crewed(gx_ir::cost::PowerTap::Crew, o),
        F::CrewedBy(gx_ir::cost::PowerTap::Saddle, o),
        F::BlockingObject(o),
        F::SharesWith(SharedProp::Colours, ObjRef::Target(0)),
        F::AttachedToMatching(Box::new(F::Type(CardType::Creature))),
        F::SharesColourAmong(ColourAmong::MostCommonPermanents),
        F::SharesColourAmong(ColourAmong::YourCreatures),
        F::HasTargetMatching(Box::new(F::Type(CardType::Creature))),
        F::ArrivedThisTurn(Arrival::From(Zone::Battlefield)),
        F::ArrivedThisTurn(Arrival::Anywhere),
        F::CombatHistory(CombatHistory::BLOCKED_THIS_TURN),
        F::CombatHistory(CombatHistory {
            did: CombatHistory::ATTACKED | CombatHistory::BLOCKED,
            this_combat: true,
            with: None,
        }),
        F::CombatHistory(CombatHistory {
            did: CombatHistory::BLOCKED | CombatHistory::WAS_BLOCKED,
            this_combat: false,
            with: Some(o),
        }),
        F::Not(Box::new(F::WordPlace(0))),
        F::Alike {
            prop: SharedProp::CreatureTypes,
            first: 0,
            none: true,
        },
        F::Player(Box::new(gx_ir::players::Quality::Active)),
        F::FaceDown,
        F::StackAbility(gx_ir::filter::StackAbility::Any),
        F::StackAbility(gx_ir::filter::StackAbility::Activated),
        F::StackAbility(gx_ir::filter::StackAbility::Triggered),
        F::AbilityOf(Box::new(F::Type(CardType::Creature))),
        F::HasTargetPlayer(None),
        F::SingleTarget,
        F::OneSameTarget,
        F::Blocked,
        F::Goaded,
        F::Alone,
        F::Designated(gx_ir::filter::Designation::Monstrous),
        F::PowerVsToughness(Cmp::Lt),
        F::CounterParity(true),
        F::TotalSize(Cmp::Le, 5),
        F::BaseSize(Prop::Power, Cmp::Eq, Some(2)),
        F::HasAttached(Box::new(F::Subtype("Aura".into()))),
        F::NthCast(Box::new(F::Any), 1),
        F::Warped,
    ]
}

/// Every IR filter variant, with no wildcard: a new variant is a compile error
/// here, and must be given a sample in [`samples`] before it is listed.
fn listed(f: &Filter) {
    use Filter as F;
    match f {
        F::Any
        | F::AllOf(_)
        | F::AnyOf(_)
        | F::Not(_)
        | F::Type(_)
        | F::Subtype(_)
        | F::Supertype(_)
        | F::Colour(_)
        | F::Colourless
        | F::Multicoloured
        | F::Controller(_)
        | F::Owner(_)
        | F::Zone(_)
        | F::SameObject(_)
        | F::Compare(..)
        | F::Tapped
        | F::Attacking
        | F::Blocking
        | F::Token
        | F::Card
        | F::Permanent
        | F::Keyword(_)
        | F::Spell
        | F::Commander
        | F::ChosenType
        | F::ChosenColour
        | F::ChosenName
        | F::ChosenQuality(_)
        | F::Parity(..)
        | F::CounterParity(_)
        | F::AttackingPlayer(_)
        | F::Counters { .. }
        | F::DealtDamageToControllerBySource
        | F::ExiledWith { .. }
        | F::AttackedControllerThisCombat
        | F::Transformed
        | F::Unblocked
        | F::EnteredThisTurn
        | F::WasDealtDamageThisTurn
        | F::AttackedThisTurn
        | F::DealtDamageThisTurn
        | F::AttachedTo(_)
        | F::Modified
        | F::Equipped
        | F::Enchanted
        | F::HasFamily(_)
        | F::AttackingPlayerOrWalker(_)
        | F::Named(_)
        | F::Nameless
        | F::SharesNameWith(_)
        | F::CastFrom(_)
        | F::EnteredFrom(_)
        | F::ManaWasSpent
        | F::IsAttached
        | F::WasCast
        | F::WasCastByYou
        | F::HadToAttack
        | F::Blocked
        | F::Goaded
        | F::Alone
        | F::Designated(_)
        | F::PowerVsToughness(_)
        | F::TotalSize(..)
        | F::BaseSize(..)
        | F::ActivatedThisTurn
        | F::BlockedBy(_)
        | F::BlockingObject(_)
        | F::WasDealtDamageBy(_)
        | F::DealtDamageTo(_)
        | F::Crewed(..)
        | F::CrewedBy(..)
        | F::ConvokedSource
        | F::HasAttached(_)
        | F::DealtDamageToPlayer { .. }
        | F::CountersPut { .. }
        | F::Paired { .. }
        | F::AttackedLastTurn { .. }
        | F::HasDealtDamage { .. }
        | F::CreatedWith
        | F::ThisTurn(_)
        | F::CombatHistory(_)
        | F::Stickered(_)
        | F::SharesWith(..)
        | F::SharesColourAmong(_)
        | F::SharesWithSet(..)
        | F::SharesWithOther(..)
        | F::AttachedToMatching(_)
        | F::HasTargetMatching(_)
        | F::NthCast(..)
        | F::Warped
        | F::ArrivedThisTurn(_)
        | F::StackAbility(_)
        | F::AbilityOf(_)
        | F::HasTargetPlayer(_)
        | F::SingleTarget
        | F::OneSameTarget
        | F::WordPlace(_)
        | F::Alike { .. }
        | F::Player(_)
        | F::AttachedToPlayer(_)
        | F::ControllerHas { .. }
        | F::FaceDown => {}
    }
}

/// No filter of the IR carries the event group or the protector bit: the first
/// is a routine's own loop set (`Filter::EVENT_GROUP`) and the second has no IR
/// spelling. A shape that starts to produce one fails here and must join
/// [`Fact`] with the sites that fill it.
#[test]
fn no_ir_filter_reads_the_event_group_or_the_protector() {
    let st = Subtypes::default();
    for f in samples() {
        listed(&f);
        if let Ok(c) = compile_with(&f, Site::Other, &st, u16::MAX) {
            assert_eq!(c.needs & UNGUARDED, 0, "{f:?} reads an unguarded fact");
        }
    }
}

#[test]
fn blocked_by_compiles_evaluates_and_gates_sites() {
    use gx_compile::filter::{compile, type_bit};
    use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, blocked_by, cmp, needs, sig};
    let (st, cx, cr) = (
        Subtypes::default(),
        FilterCx::default(),
        1u128 << (sig::TYPES + type_bit(CardType::Creature)),
    );
    let hit = |f: &pf::Filter, b| {
        pf::test(
            f,
            &Candidate {
                sig: cr,
                blocked_by: b,
                ..Candidate::default()
            },
            &cx,
        )
    };
    let (bs, bt) = (
        Filter::BlockedBy(ObjRef::Source),
        Filter::BlockedBy(ObjRef::Target(0)),
    );
    let pos = compile_with(
        &Filter::AllOf(vec![Filter::Type(CardType::Creature), bs.clone()]),
        Site::SpellTarget,
        &st,
        fills::TARGET,
    )
    .unwrap();
    assert_eq!(
        (pos.atoms[0].kind, pos.atoms[0].cmp, pos.needs),
        (atom::BLOCKED_BY_SOURCE, cmp::EQ, needs::DEFENDER)
    );
    assert!(
        pos.reads_blocked_by()
            && pos.reads_combat_defender()
            && hit(&pos, blocked_by::SOURCE)
            && !hit(&pos, 0)
    );
    let mut w = [0u32; pf::MAX_WORDS];
    let n = pos.encode(&mut w);
    assert_eq!(pf::Filter::decode(&w[..n]), Some(pos));
    let neg = compile_with(
        &Filter::Not(Box::new(bs.clone())),
        Site::SpellTarget,
        &st,
        fills::TARGET,
    )
    .unwrap();
    assert!(!hit(&neg, blocked_by::SOURCE) && hit(&neg, 0));
    let at = compile_with(&bt, Site::SpellTarget, &st, fills::TARGET).unwrap();
    assert_eq!(
        (at.atoms[0].kind, at.needs),
        (atom::BLOCKED_BY_TARGET, needs::DEFENDER | needs::TARGETS)
    );
    assert!(hit(&at, blocked_by::target(0)) && !hit(&at, blocked_by::SOURCE));
    assert!(
        compile_with(&bt, Site::Routine, &st, fills::ROUTINE).is_ok()
            && compile_with(&bt, Site::Static, &st, fills::SCOPE).is_err()
    );
    assert!(
        compile(&bs, Site::Other, &st).is_err()
            && compile(&bt, Site::Other, &st).is_err()
            && compile(&Filter::BlockedBy(ObjRef::SourceCard), Site::Other, &st).is_err()
    );
    assert!(
        compile_with(
            &Filter::BlockedBy(ObjRef::Target(4)),
            Site::Routine,
            &st,
            fills::ROUTINE
        )
        .is_err()
    );
}

/// CR 509.1g, 603.2: "blocking this creature", "blocking target creature" and "blocking it" of
/// a trigger each compile to their own atom, and only where the pairs are read. One filter cannot
/// ask about the source and the event's object: the two share a bit.
#[test]
fn blocking_an_object_compiles_and_gates_sites() {
    use gx_prog::filter::atom;
    let st = Subtypes::default();
    let blocking = Filter::BlockingObject;
    let kind = |f: Filter, site, fl| compile_with(&f, site, &st, fl).map(|c| c.atoms[0].kind);
    let target = blocking(ObjRef::Target(0));
    assert_eq!(
        kind(blocking(ObjRef::Source), Site::SpellTarget, fills::TARGET),
        Ok(atom::BLOCKING_SOURCE)
    );
    assert_eq!(
        kind(target.clone(), Site::Routine, fills::ROUTINE),
        Ok(atom::BLOCKING_TARGET)
    );
    assert!(kind(target, Site::Static, fills::SCOPE).is_err());
    assert!(kind(blocking(ObjRef::Source), Site::Other, 0).is_err());
    assert!(kind(blocking(ObjRef::SourceCard), Site::Routine, fills::ROUTINE).is_err());
    let two = Filter::AllOf(vec![
        blocking(ObjRef::Source),
        blocking(ObjRef::EventSubject),
    ]);
    assert_eq!(
        kind(two, Site::Routine, u16::MAX),
        Err("engine:filter blocking two objects".into())
    );
}

/// CR 508.1b, 603.2: "attacking that player" of a trigger has an atom of its own, and only where
/// both the attacks and the event's player are read: a static's scope, a cost and a trigger's
/// subject refuse it, and so does a filter that asks about the source's pairs beside it.
#[test]
fn attacking_the_events_player_compiles_and_gates_sites() {
    use gx_prog::filter::atom;
    let st = Subtypes::default();
    let that = Filter::AttackingPlayer(Relation::EventSubject);
    let kind = |f: Filter, site, fl| compile_with(&f, site, &st, fl).map(|c| c.atoms[0].kind);
    assert_eq!(
        kind(that.clone(), Site::Routine, fills::ROUTINE),
        Ok(atom::ATTACKING_EVENT_PLAYER)
    );
    for (site, fl) in [
        (Site::Static, fills::SCOPE),
        (Site::Cost, 0),
        (Site::TriggerSubject, 0),
        (Site::Combat, 0),
        (Site::Other, 0),
    ] {
        assert!(kind(that.clone(), site, fl).is_err());
    }
    let two = Filter::AllOf(vec![that, Filter::BlockingObject(ObjRef::Source)]);
    assert!(kind(two, Site::Routine, u16::MAX).is_err());
}

/// CR 508.1b, 607.2d: "attacking the chosen player" is read by the scope of a static alone, and never
/// beside a question about the source's pairs, whose answer has the same bit.
#[test]
fn attacking_the_chosen_player_compiles_in_a_scope_alone() {
    use gx_prog::filter::atom;
    let st = Subtypes::default();
    let chosen = Filter::AttackingPlayer(Relation::ChosenPlayer);
    let kind = |f: Filter, fl| compile_with(&f, Site::Other, &st, fl).map(|c| c.atoms[0].kind);
    assert_eq!(
        kind(chosen.clone(), fills::SCOPE),
        Ok(atom::ATTACKING_CHOSEN_PLAYER)
    );
    for fl in [fills::ROUTINE, fills::COST, fills::TRIGGER, fills::COMBAT, fills::COND] {
        assert!(kind(chosen.clone(), fl).is_err());
    }
    let two = Filter::AllOf(vec![chosen, Filter::BlockingObject(ObjRef::Source)]);
    assert!(kind(two, fills::SCOPE).is_err());
}

#[test]
fn was_dealt_damage_by_source_compiles_evaluates_and_gates_sites() {
    use gx_compile::filter::{compile, type_bit};
    use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, cmp, needs, sig, turn_history};
    let (st, cx) = (Subtypes::default(), FilterCx::default());
    let cr = 1u128 << (sig::TYPES + type_bit(CardType::Creature));
    let hit = |f, th| {
        let c = Candidate {
            sig: cr,
            turn_history: th,
            ..Default::default()
        };
        pf::test(f, &c, &cx)
    };
    let cw = |f: &Filter, s, fl| compile_with(f, s, &st, fl);
    let ds = Filter::WasDealtDamageBy(ObjRef::Source);
    let f = Filter::AllOf(vec![Filter::Type(CardType::Creature), ds.clone()]);
    let pos = cw(&f, Site::TriggerSubject, fills::TRIGGER).unwrap();
    assert_eq!(
        (pos.atoms[0].kind, pos.atoms[0].cmp, pos.needs),
        (atom::WAS_DEALT_DAMAGE_BY_SOURCE, cmp::EQ, needs::MARK)
    );
    assert!(pos.reads_damage_pair() && pos.reads_mark());
    assert!(
        hit(&pos, turn_history::DAMAGED_BY_SOURCE) && !hit(&pos, turn_history::WAS_DEALT_DAMAGE)
    );
    let mut w = [0u32; pf::MAX_WORDS];
    let n = pos.encode(&mut w);
    assert_eq!(pf::Filter::decode(&w[..n]), Some(pos));
    let neg = cw(
        &Filter::Not(Box::new(ds.clone())),
        Site::TriggerSubject,
        fills::TRIGGER,
    )
    .unwrap();
    assert!(!hit(&neg, turn_history::DAMAGED_BY_SOURCE) && hit(&neg, 0));
    assert!(cw(&ds, Site::SpellTarget, fills::TARGET).is_ok());
    assert!(cw(&ds, Site::Routine, fills::ROUTINE).is_ok());
    assert!(
        cw(&ds, Site::Static, fills::SCOPE).is_err() && compile(&ds, Site::Other, &st).is_err()
    );
    assert!(
        cw(
            &Filter::WasDealtDamageBy(ObjRef::Target(0)),
            Site::Routine,
            fills::ROUTINE
        )
        .is_err()
    );
}

/// Pre-cast spell sites (cost change, cast ban, flash grant, and library/cast
/// permissions) refuse any filter that reads whether a spell is face down
/// (`Filter::FaceDown` or `Not(Filter::FaceDown)`), by name, because
/// `face_candidate` does not carry `status::FACE_DOWN` while cost/payment
/// changes are frozen (CR 708.4).
#[test]
fn face_down_spell_filters_refuse_at_pre_cast_sites() {
    use gx_compile::filter::FACE_DOWN_SPELL;
    use gx_ir::ability::{Ability, Repl};
    use gx_ir::card::Card;
    use gx_ir::change::Change;
    use gx_ir::costred::{CostMod, Scale, Who};
    use gx_ir::filter::{PlayerRef, PlayerSet, Zone};
    use gx_ir::keyword::Keyword;
    use gx_ir::statics::{Scope, StaticAbility};
    let st = Subtypes::default();
    let you = Scope::Players(PlayerSet::One(PlayerRef::You));
    let creature_spell = |fd: Filter| Filter::AllOf(vec![Filter::Type(CardType::Creature), fd]);
    let variants = [
        creature_spell(Filter::FaceDown),
        creature_spell(Filter::Not(Box::new(Filter::FaceDown))),
    ];
    for f in variants {
        let bf = || Box::new(f.clone());
        let cases: [(&str, Ability); 7] = [
            (
                "cost change",
                Ability::CostMod(Box::new(CostMod {
                    of: gx_ir::costred::Priced::Spells,
                    who: Who::You,
                    spells: f.clone(),
                    pips: vec![(None, 1)],
                    increase: false,
                    coloured_only: false,
                    cond: None,
                    scale: Scale::Fixed,
                })),
            ),
            (
                "cast ban",
                Ability::Replacement(Repl::CantCast {
                    who: PlayerSet::Opponents(PlayerRef::You),
                    spells: f.clone(),
                }),
            ),
            (
                "flash grant",
                Ability::Static(StaticAbility {
                    scope: you.clone(),
                    changes: vec![Change::FlashFor(bf())],
                    cond: None,
                }),
            ),
            (
                "play from top",
                Ability::Static(StaticAbility {
                    scope: you.clone(),
                    changes: vec![Change::PlayFromTop {
                        filter: bf(),
                        look: true,
                        any_mana_type: false,
                        any_colour: false,
                    }],
                    cond: None,
                }),
            ),
            (
                "play from top grant",
                Ability::Static(StaticAbility {
                    scope: you.clone(),
                    changes: vec![Change::PlayFromTopGrant {
                        filter: bf(),
                        look: true,
                        any_mana_type: false,
                        any_colour: false,
                        grant: Keyword::Haste,
                    }],
                    cond: None,
                }),
            ),
            (
                "cast from hand free",
                Ability::Static(StaticAbility {
                    scope: you.clone(),
                    changes: vec![Change::CastFromHandFree(bf())],
                    cond: None,
                }),
            ),
            (
                "play limited",
                Ability::Static(StaticAbility {
                    scope: you.clone(),
                    changes: vec![Change::PlayLimited {
                        from: Zone::Library,
                        filter: bf(),
                        free: false,
                        your_turn: false,
                        any_number: false,
                        lands: false,
                    }],
                    cond: None,
                }),
            ),
        ];
        for (label, ability) in cases {
            let card = Card {
                types: vec![CardType::Artifact],
                abilities: vec![ability],
                ..Card::default()
            };
            let err = gx_compile::layout::compile(&card, &st)
                .expect_err(&format!("{label} with {f:?} must refuse"));
            assert_eq!(err, FACE_DOWN_SPELL, "{label} with {f:?}");
        }
    }
}

/// CR 509.1h, 506.7, 611.3a: "unblocked", "blocked" and "had to attack" share the
/// defender bit with "attacking you", and the layer walk fills only the last: a
/// static's scope refuses each of the three by name, plain or negated, and a
/// routine, a target and a trigger, which fill them, read each.
#[test]
fn a_static_scope_refuses_the_combat_facts_the_walk_does_not_fill() {
    use gx_ir::change::{Amount, Change};
    use gx_ir::filter::{ObjSet, Zone};
    use gx_ir::statics::{Scope, StaticAbility};
    let st = Subtypes::default();
    let scope = |f: Filter| {
        let s = StaticAbility {
            scope: Scope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), f]),
            }),
            changes: vec![Change::Pump {
                power: Amount::Fixed(1),
                toughness: Amount::Fixed(0),
            }],
            cond: None,
        };
        gx_compile::statics::row(&s, &st, &mut Vec::new()).map(|_| ())
    };
    for (f, name) in [
        (Filter::Unblocked, "unblocked"),
        (Filter::Blocked, "blocked"),
        (Filter::HadToAttack, "had to attack"),
    ] {
        let refused = Err(format!("engine:static filter {name}"));
        assert_eq!(scope(f.clone()), refused);
        assert_eq!(scope(Filter::Not(Box::new(f.clone()))), refused);
        for (site, filled) in [
            (Site::Routine, fills::ROUTINE),
            (Site::SpellTarget, fills::TARGET),
            (Site::TriggerSubject, fills::TRIGGER),
        ] {
            assert!(compile_with(&f, site, &st, filled).is_ok(), "{name}");
        }
    }
    assert_eq!(scope(Filter::AttackingPlayer(Relation::You)), Ok(()));
}

/// CR 701.15b: "is goaded" is worked out for what a trigger's event names and nowhere else,
/// so every other site refuses it by one name, a static's scope and a goad's own filter too.
#[test]
fn only_a_triggers_subject_is_asked_if_it_is_goaded() {
    let st = Subtypes::default();
    for row in SITES {
        let got = compile_with(&Filter::Goaded, row.site, &st, row.fills).map(|f| f.reads_goaded());
        let want = if row.fills == fills::TRIGGER {
            Ok(true)
        } else {
            Err(gx_compile::filter::GOADED_SITE.to_owned())
        };
        assert_eq!(got, want, "{}", row.name);
    }
}

/// CR 701.15b, 603.10a: an attacker and the source of combat damage are asked if they are
/// goaded; an object that may have left the battlefield is not, for nothing keeps it.
#[test]
fn a_trigger_asks_only_a_creature_that_is_still_there_if_it_is_goaded() {
    use gx_ir::ability::TriggerEvent;
    use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
    let row = |event: &TriggerEvent| {
        let body = gx_ir::effect::Body::default();
        gx_compile::layout::trigger_row(event, &body, &Subtypes::default())
            .map(|r| r.filter.reads_goaded())
    };
    let damage = |kind| {
        TriggerEvent::Damage(Box::new(DamageEvent {
            sources: Filter::Goaded,
            recipients: Recipients::Either,
            kind,
            subject: Subject::Source,
            per: Per::SourceRecipient,
        }))
    };
    let gone = Err("engine:goaded state of a gone object".to_owned());
    assert_eq!(row(&TriggerEvent::Attacks(Filter::Goaded)), Ok(true));
    assert_eq!(row(&damage(gx_ir::dmgtrig::DamageKind::Combat)), Ok(true));
    assert_eq!(row(&damage(gx_ir::dmgtrig::DamageKind::Any)), gone);
    assert_eq!(row(&TriggerEvent::Leaves(Filter::Goaded)), gone);
}

/// CR 506.5, 603.10a: "attacking alone" is asked of a target and of a creature that leaves the
/// battlefield, and nowhere else.
#[test]
fn only_a_target_and_a_creature_that_leaves_are_asked_if_they_are_alone() {
    use gx_ir::ability::TriggerEvent;
    let st = Subtypes::default();
    let site = gx_compile::filter::ALONE_SITE.to_owned();
    for row in SITES {
        let got = compile_with(&Filter::Alone, row.site, &st, row.fills).map(|f| f.reads_alone());
        let ok = [fills::TRIGGER, fills::TARGET].contains(&row.fills);
        let want = if ok { Ok(true) } else { Err(site.clone()) };
        assert_eq!(got, want, "{}", row.name);
    }
    let row = |event: &TriggerEvent| {
        let body = gx_ir::effect::Body::default();
        gx_compile::layout::trigger_row(event, &body, &st).map(|r| r.filter.reads_alone())
    };
    assert_eq!(row(&TriggerEvent::Leaves(Filter::Alone)), Ok(true));
    assert_eq!(row(&TriggerEvent::Attacks(Filter::Alone)), Err(site));
}

/// CR 702.33d, 707.2: "kicked" reads the kicker from the face the object has, which a copy
/// effect changes on a permanent, so it is asked of a spell only: a cast trigger's subject here.
#[test]
fn only_a_spell_is_asked_if_it_was_kicked() {
    use gx_compile::filter::KICKED_SITE;
    use gx_ir::ability::TriggerEvent;
    use gx_ir::filter::Designation;
    let (st, paid) = (
        Subtypes::default(),
        Filter::Designated(Designation::PaidOption),
    );
    for row in SITES.iter().filter(|r| r.fills != fills::TRIGGER) {
        let got = compile_with(&paid, row.site, &st, row.fills);
        assert_eq!(got.map(|_| ()), Err(KICKED_SITE.to_owned()), "{}", row.name);
    }
    let row = |event: &TriggerEvent| {
        let body = gx_ir::effect::Body::default();
        gx_compile::layout::trigger_row(event, &body, &st).map(|r| r.filter.reads_paid_option())
    };
    let cast = TriggerEvent::Cast {
        players: gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You),
        spells: paid.clone(),
    };
    assert_eq!(row(&cast), Ok(true));
    for gone in [
        TriggerEvent::Attacks(paid.clone()),
        TriggerEvent::Leaves(paid.clone()),
    ] {
        assert_eq!(row(&gone), Err(KICKED_SITE.to_owned()));
    }
}

/// CR 109.4, 611.3a: `CONTROLLER_HAS` is evaluated out-of-line only in target legality
/// (`fills::TARGET`) and static scopes (`fills::SCOPE`), so every other filter site refuses it.
#[test]
fn controller_has_compiles_at_target_and_scope_and_refuses_elsewhere() {
    use gx_ir::filter::CardType;
    use gx_ir::value::Cmp;
    use gx_prog::filter::{atom, needs};
    let st = Subtypes::default();
    let f = Filter::ControllerHas {
        cmp: Cmp::Ge,
        count: 1,
        filter: Box::new(Filter::Type(CardType::Land)),
    };
    let refused = Err("engine:filter controller has".to_owned());
    for row in SITES {
        let got = compile_with(&f, row.site, &st, row.fills)
            .map(|pf| pf.holds(atom::CONTROLLER_HAS));
        let ok = row.fills == fills::TARGET
            || row.fills | needs::MARK == fills::SCOPE | needs::MARK;
        let want = if ok { Ok(true) } else { refused.clone() };
        assert_eq!(got, want, "{}", row.name);
    }
}
