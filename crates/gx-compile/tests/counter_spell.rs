//! Compiling "counter target spell" (CR 701.6a, 115.1, 112.1):
//! `Effect::Counter` compiles to the `COUNTER` op on target 0, and a stack
//! spell target's `Target` spec sets the stack zone bit and tests status bit
//! 11 (`status::SPELL`), peeling multi-type disjunctions into `Target.types`.

gx_alloc::install!();

use gx_compile::filter::{Subtypes, type_bit, zone_code};
use gx_compile::layout::{self, Row, types};
use gx_compile::statics;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig, status};
use gx_prog::op::disassemble;

fn compile_counter(filter: Filter) -> Row {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Stack),
                filter,
                players: Players::All,
            }],
            effects: vec![Effect::Counter(ObjSet::One(ObjRef::Target(0)), Destination::Graveyard)],
            ..Default::default()
        })],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).expect("counter spell compiles")
}

fn routine_text(row: &Row) -> String {
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("disassemble routine");
    text
}

fn stack_candidate(types_mask: u16, is_spell: bool) -> Candidate {
    let mut bits =
        (u128::from(types_mask) << sig::TYPES) | ((1u128 << zone_code(Zone::Stack)) << sig::ZONE);
    if is_spell {
        bits |= 1u128 << (sig::STATUS + 11);
    } else {
        bits |= 1u128 << (sig::STATUS + 12);
    }
    Candidate {
        sig: bits,
        ..Candidate::default()
    }
}

/// CR 701.6a, 115.1, 112.1: "counter target noncreature spell".
#[test]
fn counter_noncreature_spell_compiles_to_counter_op_and_stack_spell_filter() {
    let row = compile_counter(Filter::AllOf(vec![
        Filter::Spell,
        Filter::Not(Box::new(Filter::Type(CardType::Creature))),
    ]));
    let text = routine_text(&row);
    assert!(
        text.starts_with("COUNTER r0\nRET\n"),
        "expected COUNTER r0, got:\n{text}"
    );
    assert_eq!(row.targets.len(), 1);
    let target = &row.targets[0];
    assert_eq!(target.zones, 1u8 << zone_code(Zone::Stack));
    assert_eq!(target.types, 0);
    assert_eq!(status::SPELL, 11);
    assert_eq!(target.filter.n, 1);
    assert_eq!(target.filter.atoms_n, 0);
    let spell_bit = 1u128 << (sig::STATUS + 11);
    let creature_bit = 1u128 << (sig::TYPES + type_bit(CardType::Creature));
    assert_eq!(target.filter.clauses[0].mask, spell_bit | creature_bit);
    assert_eq!(target.filter.clauses[0].want, spell_bit);

    let cx = FilterCx::default();
    assert!(pf::test(
        &target.filter,
        &stack_candidate(types::INSTANT, true),
        &cx
    ));
    assert!(!pf::test(
        &target.filter,
        &stack_candidate(types::CREATURE, true),
        &cx
    ));
    assert!(!pf::test(
        &target.filter,
        &stack_candidate(types::INSTANT, false),
        &cx
    ));
}

/// CR 701.6a, 115.1: "counter target spell" (inner filter `Any` -> `Filter::Spell`,
/// plus bare `Filter::Any` on a stack target).
#[test]
fn counter_any_spell_compiles_to_counter_op_with_status_bit_11() {
    let spell_bit = 1u128 << (sig::STATUS + 11);
    for filter in [
        Filter::Spell,
        Filter::AllOf(vec![Filter::Spell, Filter::Any]),
    ] {
        let row = compile_counter(filter);
        let text = routine_text(&row);
        assert!(
            text.starts_with("COUNTER r0\nRET\n"),
            "expected COUNTER r0, got:\n{text}"
        );
        assert_eq!(row.targets.len(), 1);
        let target = &row.targets[0];
        assert_eq!(target.zones, 1u8 << zone_code(Zone::Stack));
        assert_eq!(target.types, 0);
        assert_eq!(target.filter.n, 1);
        assert_eq!(target.filter.clauses[0].mask, spell_bit);
        assert_eq!(target.filter.clauses[0].want, spell_bit);
    }

    let bare = compile_counter(Filter::Any);
    let text = routine_text(&bare);
    assert!(text.starts_with("COUNTER r0\nRET\n"), "{text}");
    assert_eq!(bare.targets[0].zones, 1u8 << zone_code(Zone::Stack));
    assert_eq!(bare.targets[0].types, 0);
    assert!(bare.targets[0].filter.is_any());
}

/// CR 701.6a, 115.1: "counter target creature or planeswalker spell" peels the
/// multi-type disjunction into `Target.types` and leaves status bit 11 in the filter.
#[test]
fn counter_creature_or_planeswalker_spell_peels_types_and_keeps_spell_bit() {
    let row = compile_counter(Filter::AllOf(vec![
        Filter::Spell,
        Filter::AnyOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Type(CardType::Planeswalker),
        ]),
    ]));
    let text = routine_text(&row);
    assert!(
        text.starts_with("COUNTER r0\nRET\n"),
        "expected COUNTER r0, got:\n{text}"
    );
    assert_eq!(row.targets.len(), 1);
    let target = &row.targets[0];
    assert_eq!(target.zones, 1u8 << zone_code(Zone::Stack));
    assert_eq!(target.types, types::CREATURE | types::PLANESWALKER);
    assert_eq!(target.filter.n, 1);
    let spell_bit = 1u128 << (sig::STATUS + 11);
    assert_eq!(target.filter.clauses[0].mask, spell_bit);
    assert_eq!(target.filter.clauses[0].want, spell_bit);
}

/// Battlefield static abilities refuse `Filter::Spell` by name.
#[test]
fn static_filter_refuses_spell_by_name() {
    let ab = StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Spell,
        }),
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: None,
    };
    assert_eq!(
        statics::row(&ab, &Subtypes::default(), &mut Vec::new())
            .err()
            .as_deref(),
        Some("engine:static filter spell")
    );
}
