//! Compilation of `Filter::Modified`, `Filter::Equipped` and `Filter::Enchanted`
//! (CR 700.9, 301.5, 303.4; #4322): one `WORN` atom with a mask, sharing the
//! counters need, so only the sites that fill the byte accept it.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, compile_with, fills};
use gx_compile::routine::compile as compile_body;
use gx_compile::statics;
use gx_ir::change::Change;
use gx_ir::effect::{Body, Effect, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, atom::worn, cmp, needs};

fn with(worn: u8) -> Candidate {
    Candidate {
        worn,
        ..Candidate::default()
    }
}

/// Each leaf is one atom over its mask, and the negation flips the comparison.
#[test]
fn leaves_compile_to_one_masked_atom_and_evaluate() {
    let st = Subtypes::default();
    let cx = FilterCx::default();
    for (ir, mask) in [
        (Filter::Modified, worn::MODIFIED),
        (Filter::Equipped, worn::EQUIPPED),
        (Filter::Enchanted, worn::ENCHANTED),
    ] {
        let pos = compile_with(&ir, Site::SpellTarget, &st, fills::TARGET).expect("target site");
        let a = pos.atoms[0];
        assert_eq!(
            (pos.atoms_n, a.kind, a.cmp, a.value),
            (1, atom::WORN, cmp::EQ, i16::from(mask))
        );
        assert_eq!(pos.needs, needs::COUNTERS);
        assert!(pos.reads_worn());
        assert!(pf::test(&pos, &with(mask), &cx));
        assert!(!pf::test(&pos, &with(0), &cx));
        let neg_ir = Filter::Not(Box::new(ir));
        let neg = compile_with(&neg_ir, Site::SpellTarget, &st, fills::TARGET).expect("negated");
        assert_eq!(neg.atoms[0].cmp, cmp::NE);
        assert!(!pf::test(&neg, &with(mask), &cx));
        assert!(pf::test(&neg, &with(0), &cx));
    }
}

/// Only the sites that fill the byte take the atom; the rest refuse by name.
#[test]
fn sites_that_do_not_fill_it_refuse() {
    let st = Subtypes::default();
    let f = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Enchanted]);
    for fills in [fills::TARGET, fills::ROUTINE, fills::TRIGGER, fills::STATE] {
        compile_with(&f, Site::Other, &st, fills).expect("a counting site takes it");
    }
    for fills in [fills::COST, fills::COMBAT] {
        assert_eq!(
            compile_with(&f, Site::Other, &st, fills).unwrap_err(),
            "engine:counter filter site"
        );
    }
    assert_eq!(
        compile(&f, Site::Other, &st).unwrap_err(),
        "engine:counter filter site"
    );
}

/// A static's scope reads the chain (the walk fills it, CR 700.9, 611.3a): it
/// compiles, with a program filter that reads it.
#[test]
fn static_scope_compiles_attachment_state() {
    let st = Subtypes::default();
    for f in [Filter::Modified, Filter::Equipped, Filter::Enchanted] {
        let ab = StaticAbility {
            scope: IrScope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), f]),
            }),
            changes: vec![Change::GrantKeyword(Keyword::Haste)],
            cond: None,
        };
        let mut checks = Vec::new();
        let row = statics::row(&ab, &st, &mut checks).expect("scope compiles");
        assert!(
            row.parts
                .iter()
                .any(|p| p.scope.prog.as_ref().is_some_and(|f| f.reads_worn())),
            "the scope tests the attachment state"
        );
    }
}

/// "If it is equipped" tested in a routine compiles for a lone target nothing moved first and for the object
/// the source is attached to; for the source of a body that is no trigger's, a second target, or a target after a
/// move it refuses by name, since the chain of attachments of an object that left is gone. A trigger's source has
/// the answers in its last-known row (CR 608.2h, 700.9).
#[test]
fn a_test_of_a_gone_object_refuses() {
    let gone = Err("engine:attachment state of a gone object".to_owned());
    let tested = |o: ObjRef, f: Filter, before: Vec<Effect>, targets: usize| {
        let target = Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Default::default(),
        };
        let mut effects = before;
        effects.push(Effect::If {
            cond: Cond::Is(o, f),
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: Vec::new(),
        });
        let body = Body {
            targets: vec![target; targets],
            effects,
            ..Default::default()
        };
        compile_body(&body, &Subtypes::default()).map(|_| ())
    };
    let t0 = ObjRef::Target(0);
    for f in [Filter::Modified, Filter::Equipped, Filter::Enchanted] {
        let not = Filter::Not(Box::new(f.clone()));
        assert_eq!(tested(t0, f.clone(), Vec::new(), 1), Ok(()));
        assert_eq!(
            tested(ObjRef::AttachedToSource, f.clone(), Vec::new(), 0),
            Ok(())
        );
        let destroy = Effect::Destroy(ObjSet::One(t0));
        assert_eq!(tested(t0, f.clone(), vec![destroy], 1), gone);
        assert_eq!(tested(t0, not.clone(), Vec::new(), 2), gone);
        assert_eq!(tested(ObjRef::Source, f, Vec::new(), 0), gone);
        assert_eq!(tested(ObjRef::Source, not, Vec::new(), 0), gone);
    }
}

/// "Whenever an enchanted (or modified) creature you control deals combat damage
/// to a player": the row is matched as the damage is dealt, before state-based
/// actions, so the source has its attachments and counters (CR 506.4, 510.2, 704.3).
/// Damage of any kind still refuses by name (a row that tests the recipient is
/// the unit test of `layout::trigger`).
#[test]
fn a_combat_damage_row_reads_the_worn_state_of_its_source() {
    use gx_compile::layout;
    use gx_ir::ability::{Ability, TriggerEvent};
    use gx_ir::card::Card;
    use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
    let row = |worn: Filter, kind: gx_ir::dmgtrig::DamageKind, recipients: Recipients| {
        let event = TriggerEvent::Damage(Box::new(DamageEvent {
            sources: Filter::AllOf(vec![Filter::Type(CardType::Creature), worn]),
            recipients,
            kind,
            subject: Subject::Source,
            per: Per::SourceRecipient,
        }));
        let body = Body {
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Default::default()
        };
        let card = Card {
            types: vec![CardType::Creature],
            abilities: vec![Ability::Triggered { event, body }],
            ..Card::default()
        };
        layout::compile(&card, &Subtypes::default()).map(|_| ())
    };
    let gone = Err("engine:attachment state of a gone object".to_owned());
    let players = || Recipients::Players(PlayerSet::Opponents(PlayerRef::You));
    for f in [Filter::Modified, Filter::Enchanted, Filter::Equipped] {
        assert_eq!(
            row(f.clone(), gx_ir::dmgtrig::DamageKind::Combat, players()),
            Ok(())
        );
        assert_eq!(row(f, gx_ir::dmgtrig::DamageKind::Any, players()), gone);
    }
}
