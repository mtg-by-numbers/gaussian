//! The counters filter compiles (CR 122.1) to the `COUNTERS` atom where the
//! engine counts counters (a target spec, a routine's operand, a static's
//! scope) and refuses by name everywhere else: a trigger's subject, a cost. A
//! routine that tests the count of an object that may have left refuses too,
//! unless it is the ability's source: its count is read from the last-known
//! row (CR 122.2, 608.2h).

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, compile_with, compile_x, fills};
use gx_compile::layout;
use gx_compile::routine::compile as compile_body;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Counter, Effect, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{atom, cmp};

fn counters(kind: Counter, cmp: Cmp, n: i32) -> Filter {
    Filter::Counters {
        kind,
        cmp,
        value: Value::Fixed(n),
    }
}

/// The refusal of `f` compiled as a target spec's filter, `None` when it compiles.
fn at_target(f: &Filter) -> Option<String> {
    compile_with(f, Site::SpellTarget, &Subtypes::default(), fills::TARGET).err()
}

/// "Four or more page counters": the threshold in the high byte, the id in
/// the low; "no counters on it" is a count of 0 of every kind; "without"
/// negates the comparison (an absent counter is a count of 0).
#[test]
fn the_atom_packs_threshold_and_kind() {
    let st = Subtypes::default();
    let one = |f: &Filter| {
        let pf = compile_with(f, Site::SpellTarget, &st, fills::TARGET).expect("compiles");
        assert_eq!(pf.atoms_n, 1);
        (pf.atoms[0].kind, pf.atoms[0].cmp, pf.atoms[0].value)
    };
    let c = atom::COUNTERS;
    assert_eq!(one(&counters(Counter::Page, Cmp::Ge, 4)), (c, cmp::GE, (4 << 8) | 6));
    let any = i16::from(atom::ANY_COUNTER);
    assert_eq!(
        one(&counters(Counter::EachKind, Cmp::Eq, 0)),
        (c, cmp::EQ, any)
    );
    let without = Filter::Not(Box::new(counters(Counter::PlusOne, Cmp::Gt, 0)));
    assert_eq!(one(&without), (c, cmp::LE, 1));
}

/// A target spec, a routine and a cost count counters; a site that fills none does not.
#[test]
fn only_a_site_that_fills_counters_counts() {
    let (f, st) = (counters(Counter::PlusOne, Cmp::Gt, 0), Subtypes::default());
    assert!(at_target(&f).is_none() && compile_x(&f, Site::Routine, &st).is_ok());
    let site = Some("engine:counter filter site".to_owned());
    for s in [Site::Other, Site::Static, Site::TriggerSubject] {
        assert_eq!(compile(&f, s, &st).err(), site, "{s:?}");
    }
    let cost = compile_with(&f, Site::Cost, &st, fills::COST);
    assert!(cost.is_ok(), "{:?}", cost.err());
}

/// A threshold that is not a constant in 0..=127, and two kinds in one
/// filter, refuse by name.
#[test]
fn a_threshold_and_one_kind_per_filter() {
    let count = Some("compile:counter filter count".to_owned());
    let x = Filter::Counters {
        kind: gx_ir::effect::Counter::PlusOne,
        cmp: Cmp::Lt,
        value: Value::X,
    };
    assert_eq!(at_target(&x), count);
    assert_eq!(at_target(&counters(Counter::PlusOne, Cmp::Ge, 128)), count);
    assert_eq!(at_target(&counters(Counter::PlusOne, Cmp::Ge, -1)), count);
    assert!(at_target(&counters(Counter::PlusOne, Cmp::Ge, 127)).is_none());
    let two = Filter::AllOf(vec![counters(Counter::PlusOne, Cmp::Gt, 0), counters(Counter::MinusOne, Cmp::Gt, 0)]);
    assert_eq!(
        at_target(&two).as_deref(),
        Some("engine:counter filter kinds")
    );
    let same = Filter::AllOf(vec![counters(Counter::PlusOne, Cmp::Gt, 0), counters(Counter::PlusOne, Cmp::Le, 3)]);
    assert!(at_target(&same).is_none());
}

/// A static over `filter`'s battlefield objects that makes `change`.
fn static_over(filter: Filter, change: Change) -> Card {
    let scope = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    };
    Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::Objects(scope),
            changes: vec![change],
            cond: None,
        })],
        ..Card::default()
    }
}

/// A static's scope counts its members' counters (FILT-14, CR 611.3a, 122.1):
/// the layer walk tests the program filter, and a counter put or removed is a
/// `chars` slot input that walks the member again.
#[test]
fn a_static_scope_counts() {
    let pump = Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    };
    let card = static_over(counters(Counter::PlusOne, Cmp::Gt, 0), pump);
    let row = layout::compile(&card, &Subtypes::default());
    assert!(row.is_ok(), "{:?}", row.err());
}

/// "Loses all abilities" over creatures with counters compiles: an entering permanent is
/// tested with the counters it enters with (CR 614.12). Over modified creatures it refuses:
/// what is attached to one that enters is not known (CR 700.9).
#[test]
fn a_lose_all_scope_counts_and_reads_nothing_attached() {
    let lose = Change::Cda(Box::new(gx_ir::cda::Cda {
        change: gx_ir::cda::CdaChange::LoseAllAbilities,
        cda: false,
    }));
    let card = static_over(counters(Counter::PlusOne, Cmp::Gt, 0), lose.clone());
    let row = layout::compile(&card, &Subtypes::default());
    assert!(row.is_ok(), "{:?}", row.err());
    let card = static_over(Filter::Enchanted, lose);
    let why = layout::compile(&card, &Subtypes::default()).err();
    assert_eq!(why.as_deref(), Some("engine:counter filter site"));
}

/// "If `o` has a counter, gain 1 life" after `before`, over `targets` targets.
fn tested(o: ObjRef, before: Vec<Effect>, targets: usize) -> Result<(), String> {
    tested_by(o, counters(Counter::EachKind, Cmp::Gt, 0), before, targets)
}

/// The same test with the filter `f`.
fn tested_by(o: ObjRef, f: Filter, before: Vec<Effect>, targets: usize) -> Result<(), String> {
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Default::default(),
    };
    let gain = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let mut effects = before;
    effects.push(Effect::If {
        cond: Cond::Is(o, f),
        then: vec![gain],
        otherwise: Vec::new(),
    });
    let body = Body {
        targets: vec![target; targets],
        effects,
        ..Default::default()
    };
    compile_body(&body, &Subtypes::default()).map(|_| ())
}

/// The ability's own source, tested for one kind (CR 122.1), reads its count
/// with `COUNT_COUNTERS` on `ctx.self`, which answers from the last-known row
/// once the source left (CR 608.2h, 122.2); "no counters" negates in the
/// comparison, not by flipping a `TEST` of a gone object. Every kind is
/// kind 0 of the same count.
#[test]
fn a_test_of_the_source_reads_its_count() {
    let st = Subtypes::default();
    let wish = counters(Counter::Wish, Cmp::Ge, 2);
    let body = |f: Filter| Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::Is(ObjRef::Source, f),
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    let text = |f: Filter| compile_body(&body(f), &st).map(|c| format!("{:?}", c.ops));
    assert!(text(wish.clone()).is_ok());
    assert!(text(Filter::Not(Box::new(wish.clone()))).is_ok());
    assert_ne!(
        text(wish.clone()),
        text(Filter::Not(Box::new(wish.clone())))
    );
    let none = compile_body(&body(counters(Counter::EachKind, Cmp::Eq, 0)), &st).expect("compiles");
    let every = |&op: &_| {
        gx_prog::op::Instr::decode(op).is_ok_and(|i| {
            i.op == gx_prog::op::Opcode::CountCounters && i.args[2] == gx_prog::op::Arg::Imm(0)
        })
    };
    assert!(none.ops.iter().any(every), "a kind-0 count");
}

/// A test of a lone target compiles when nothing moved it first; after a
/// destroy or beside another target it refuses (CR 122.2).
#[test]
fn a_test_of_a_gone_object_refuses() {
    let t0 = ObjRef::Target(0);
    let gone = Err("engine:counter test of a gone object".to_owned());
    assert_eq!(tested(t0, Vec::new(), 1), Ok(()));
    let destroy = Effect::Destroy(ObjSet::One(t0));
    assert_eq!(tested(t0, vec![destroy], 1), gone);
    assert_eq!(tested(t0, Vec::new(), 2), gone);
    assert_eq!(tested(ObjRef::Source, Vec::new(), 0), Ok(()));
    assert_eq!(tested_by(t0, counters(Counter::Wish, Cmp::Ge, 1), Vec::new(), 2), gone);
}
