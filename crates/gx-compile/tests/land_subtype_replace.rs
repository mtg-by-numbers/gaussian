//! `CdaChange::LandTypes` compilation (CR 205.3i, 305.7, 613.1d): static
//! abilities and continuous effects compile to layer-4 `Op::SetSubtypes` (and
//! `Op::AddSubtypes` for `Mode::Add`), order card-type parts before subtype
//! parts within layer 4, and enforce CDA, size, gate-layer, and CR 614.12
//! counter-scope refusals.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::{Op, row};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange, Mode};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};

fn land_change(mode: Mode, names: &[&str], cda: bool) -> Change {
    Change::Cda(Box::new(Cda {
        change: CdaChange::LandTypes {
            mode,
            types: names.iter().map(|&s| s.to_owned()).collect(),
        },
        cda,
    }))
}

#[test]
fn static_and_effect_compile_land_types() {
    let st = Subtypes::default();
    let mut combat = Vec::new();
    let s = StaticAbility {
        scope: Scope::Attached,
        changes: vec![land_change(Mode::Set, &["Mountain", "Forest", "Plains"], false)],
        cond: None,
    };
    let compiled_static = row(&s, &st, &mut combat).expect("static compiles");
    let m = u64::from(st.id("Mountain").unwrap());
    let f = u64::from(st.id("Forest").unwrap());
    let p = u64::from(st.id("Plains").unwrap());
    assert_eq!(
        compiled_static.parts.iter().map(|r| r.op).collect::<Vec<_>>(),
        vec![Op::SetSubtypes(m | (f << 16) | (p << 32))]
    );

    let add = StaticAbility {
        scope: Scope::Attached,
        changes: vec![land_change(Mode::Add, &["Swamp"], false)],
        cond: None,
    };
    let compiled_add = row(&add, &st, &mut combat).expect("add land type compiles");
    let sw = u64::from(st.id("Swamp").unwrap());
    assert_eq!(
        compiled_add.parts.iter().map(|r| r.op).collect::<Vec<_>>(),
        vec![Op::AddSubtypes(sw)]
    );

    let mut card = Card::default();
    card.types.push(CardType::Instant);
    card.abilities.push(Ability::Spell(Body {
        effects: vec![Effect::Continuous(Continuous {
            duration: Duration::EndOfTurn,
            on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            changes: vec![land_change(Mode::Set, &["Island"], false)],
        })],
        ..Default::default()
    }));
    let compiled_eff = compile(&card, &st).expect("effect compiles");
    let isl = u64::from(st.id("Island").unwrap());
    assert_eq!(
        compiled_eff.effects.spell[0]
            .iter()
            .map(|r| r.op)
            .collect::<Vec<_>>(),
        vec![Op::SetSubtypes(isl)]
    );
}

#[test]
fn layer4_orders_card_type_before_set_subtypes() {
    let st = Subtypes::default();
    let mut combat = Vec::new();
    // Subtype replacement listed before SetTypes(Land) must reorder so the
    // permanent becomes a Land before SetSubtypes(Forest) runs (CR 205.3d, 305.7).
    let s = StaticAbility {
        scope: Scope::Attached,
        changes: vec![
            land_change(Mode::Set, &["Forest"], false),
            Change::Cda(Box::new(Cda {
                change: CdaChange::SetTypes(vec![CardType::Land]),
                cda: false,
            })),
        ],
        cond: None,
    };
    let r = row(&s, &st, &mut combat).expect("static compiles");
    let f = u64::from(st.id("Forest").unwrap());
    let land = 1u16 << gx_compile::filter::type_bit(CardType::Land);
    assert_eq!(
        r.parts.iter().map(|p| p.op).collect::<Vec<_>>(),
        vec![Op::SetTypes(land), Op::SetSubtypes(f)]
    );
}

#[test]
fn land_type_edge_refusals() {
    let st = Subtypes::default();
    let mut combat = Vec::new();

    // CR 205.3i, 305.7: to have no land types left is a change of its own, not SetSubtypes(0).
    let empty = StaticAbility {
        scope: Scope::Attached,
        changes: vec![land_change(Mode::Set, &[], false)],
        cond: None,
    };
    let none = row(&empty, &st, &mut combat).expect("loses all land types");
    assert_eq!(none.parts.len(), 1);
    assert!(matches!(none.parts[0].op, Op::ClearLandTypes));

    // More than 4 subtypes refuses by name.
    let five = StaticAbility {
        scope: Scope::Attached,
        changes: vec![land_change(
            Mode::Set,
            &["Plains", "Island", "Swamp", "Mountain", "Forest"],
            false,
        )],
        cond: None,
    };
    assert_eq!(
        row(&five, &st, &mut combat).unwrap_err(),
        "engine:effect land types"
    );

    // CDA land types refuse by name.
    let cda = StaticAbility {
        scope: Scope::This,
        changes: vec![land_change(Mode::Set, &["Forest"], true)],
        cond: None,
    };
    assert_eq!(
        row(&cda, &st, &mut combat).unwrap_err(),
        "engine:cda land types"
    );

    // Layer-4 SetSubtypes is rejected by layer-6+ ControlsWhere gate.
    let gated = StaticAbility {
        scope: Scope::Attached,
        changes: vec![land_change(Mode::Set, &["Island"], false)],
        cond: Some(StaticCond::ControlsWhere {
            filter: Box::new(Filter::Type(CardType::Artifact)),
            n: 1,
        }),
    };
    assert_eq!(
        row(&gated, &st, &mut combat).unwrap_err(),
        "engine:static controls where layer"
    );

    // CR 614.12: a scope that reads what is attached cannot pair with SetSubtypes; one that reads
    // counters can.
    let scoped = |filter| StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }),
        changes: vec![land_change(Mode::Set, &["Island"], false)],
        cond: None,
    };
    let counted = scoped(Filter::Counters {
        kind: gx_ir::effect::Counter::PlusOne,
        cmp: Cmp::Ge,
        value: Value::Fixed(1),
    });
    assert!(row(&counted, &st, &mut combat).is_ok());
    assert_eq!(
        row(&scoped(Filter::Enchanted), &st, &mut combat).unwrap_err(),
        "engine:counter filter site"
    );
}

#[test]
fn release_cards_with_land_subtype_replacement_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("land_subtype_replace: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();
    for pid in [
        "c8f8fbf0-4f51-4a5c-82f9-99917513df6d",
        "ed11efb6-1423-4ce0-be1d-9e0320124758",
        "3d8ac41c-0566-48b2-a744-39db2f72272c",
        "6800d01c-345d-4932-a2a4-8df0fb1902f2",
        "7c3944fa-7c86-4979-85a9-86196aa94594",
        "9a1bc869-08a1-4a70-9c9f-2e02e47cd95b",
        "26b0b742-48f7-4ab5-93de-6bd39a7f61ea",
    ] {
        let lowered = ix
            .lower_one(pid)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("oracle id {pid} should lower"));
        let compiled = compile(&lowered.card, &st)
            .unwrap_or_else(|e| panic!("oracle id {pid} should compile: {e}"));
        let has_static = compiled
            .statics
            .iter()
            .any(|s| s.parts.iter().any(|p| matches!(p.op, Op::SetSubtypes(a) if a != 0)));
        let has_effect = compiled
            .effects
            .spell
            .iter()
            .chain(compiled.effects.abilities.iter().flatten())
            .chain(compiled.effects.triggers.iter().flatten())
            .flatten()
            .any(|p| matches!(p.op, Op::SetSubtypes(a) if a != 0));
        assert!(
            has_static || has_effect,
            "oracle id {pid} should emit Op::SetSubtypes"
        );
    }
}
