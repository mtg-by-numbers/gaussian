//! Effects that name the object a trigger's event is about (CR 603.2, 608.2h):
//! a copy of it, its exploring and its fight each run once per member of the
//! event group (`routine::evmember`), with the member as the operand. Outside
//! a trigger body the reference stays refused. Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine;
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Prop, Zone};
use gx_ir::flow::Cond;
use gx_ir::tokens::{CopyExcept, CopyTokens};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;
use gx_prog::op::disassemble;
use gx_prog::spell::this;

fn enters() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    }
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn copy_of(of: ObjRef, count: i32) -> Effect {
    Effect::CreateTokenCopies(Box::new(CopyTokens {
        count: Value::Fixed(count),
        who: PlayerRef::You,
        of,
        except: CopyExcept::default(),
        tapped: false,
    }))
}

/// The trigger's routine as text, and whether it reads the event group.
fn trigger(effects: Vec<Effect>) -> (String, bool) {
    let row = layout::trigger_row(&enters(), &body(effects), &Subtypes::default())
        .expect("the trigger compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    (text, row.this & this::GROUP != 0)
}

/// Red on origin/main: `resolve_obj` refuses `engine:event subject`.
#[test]
fn a_copy_of_that_creature_loops_the_group() {
    let (text, group) = trigger(vec![copy_of(ObjRef::EventSubject, 1)]);
    assert!(group, "the routine reads the event group");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("FOR_EACH_OBJ r"), "{text}");
    assert!(lines[1].starts_with("CREATE_TOKEN_COPY r"), "{text}");
    let member = lines[0].split([' ', ',']).nth(1).expect("member register");
    assert!(lines[1].contains(&format!(", {member}, ctx.controller")), "{text}");
    assert_eq!(lines[2], "NEXT #0", "{text}");
}

/// A count past the unrolled ones loops inside the member's loop.
#[test]
fn a_counted_copy_loops_inside_the_member_loop() {
    let (text, _) = trigger(vec![copy_of(ObjRef::EventSubject, 5)]);
    assert!(text.contains("JUMP_IF"), "{text}");
    assert_eq!(text.matches("FOR_EACH_OBJ").count(), 1, "{text}");
    assert_eq!(text.matches("CREATE_TOKEN_COPY").count(), 1, "{text}");
}

/// The source's own copy is unchanged: no loop, no group.
#[test]
fn a_copy_of_the_source_reads_no_group() {
    let (text, group) = trigger(vec![copy_of(ObjRef::Source, 1)]);
    assert!(!group);
    assert!(!text.contains("FOR_EACH_OBJ"), "{text}");
}

/// CR 701.44a: the explore runs for each member; its inner loop leaves by a
/// jump to the op after it, which is the member loop's `NEXT`.
#[test]
fn that_creature_explores_inside_the_member_loop() {
    let (text, group) = trigger(vec![Effect::Explore(ObjRef::EventSubject)]);
    assert!(group);
    let lines: Vec<&str> = text.lines().collect();
    let member = lines[0].split([' ', ',']).nth(1).expect("member register");
    assert!(lines[0].starts_with("FOR_EACH_OBJ r"), "{text}");
    assert!(text.contains(&format!("ADD_COUNTERS {member}, ")), "{text}");
    assert!(text.contains("GET r") && text.contains(&format!(", {member}, ")), "{text}");
    let next = lines.iter().position(|l| l.starts_with("NEXT")).expect("NEXT");
    let end = next;
    for l in &lines {
        if let Some(to) = l.split("#").last().filter(|_| l.starts_with("JUMP")) {
            let to: usize = to.parse().expect("jump target");
            assert!(to <= end, "a jump past the member loop: {text}");
        }
    }
}

/// Two explores in a row each get their own member loop.
#[test]
fn two_explores_make_two_member_loops() {
    let (text, _) = trigger(vec![
        Effect::Explore(ObjRef::EventSubject),
        Effect::Explore(ObjRef::EventSubject),
    ]);
    assert_eq!(text.matches("FOR_EACH_OBJ").count(), 2, "{text}");
    assert_eq!(text.matches("NEXT #").count(), 2, "{text}");
}

/// CR 701.14a: the member is the first of the pair.
#[test]
fn it_fights_with_the_member_as_the_first_set() {
    let (text, _) = trigger(vec![Effect::Fight {
        a: ObjRef::EventSubject,
        b: ObjRef::Source,
    }]);
    let lines: Vec<&str> = text.lines().collect();
    let member = lines[0].split([' ', ',']).nth(1).expect("member register");
    assert!(text.contains(&format!("SET_ADD #4, {member}, #0")), "{text}");
    assert!(text.contains("SET_ADD #5, ctx.self, #0"), "{text}");
    assert!(text.contains("FIGHT_EACH #4, #5"), "{text}");
}

/// Mutant: the source is used in place of the subject.
#[test]
fn the_source_is_not_the_subject() {
    let (text, _) = trigger(vec![Effect::Fight {
        a: ObjRef::EventSubject,
        b: ObjRef::Source,
    }]);
    assert!(!text.contains("SET_ADD #4, ctx.self"), "{text}");
}

/// Outside a trigger body there is no event group to read.
#[test]
fn outside_a_trigger_the_refusal_stays() {
    for e in [
        copy_of(ObjRef::EventSubject, 1),
        Effect::Explore(ObjRef::EventSubject),
        Effect::Fight {
            a: ObjRef::EventSubject,
            b: ObjRef::Source,
        },
    ] {
        let got = routine::compile(&body(vec![e]), &Subtypes::default());
        assert!(got.is_err(), "refused outside a trigger");
    }
}

fn counters_equal_to(p: Prop, o: ObjRef) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(ObjRef::Source),
        counter: Counter::PlusOne,
        count: Value::Expr(Box::new(Expr::Of(p, o))),
    }
}

/// Red on origin/main: `arith::of` refuses `engine:event subject`. CR 603.2,
/// 608.2h, 208.1: the subject's number is read in the member loop into a
/// register the effect uses after the loop.
#[test]
fn the_subjects_power_is_read_in_the_member_loop() {
    let (text, group) = trigger(vec![counters_equal_to(Prop::Power, ObjRef::EventSubject)]);
    assert!(group, "the routine reads the event group");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("LOAD r"), "{text}");
    let acc = lines[0].split([' ', ',']).nth(1).expect("number register");
    assert!(lines[1].starts_with("FOR_EACH_OBJ r"), "{text}");
    let member = lines[1].split([' ', ',']).nth(1).expect("member register");
    assert_ne!(acc, member, "{text}");
    assert_eq!(lines[2], format!("GET {acc}, {member}, #{}", prop::POWER), "{text}");
    assert!(lines[3].starts_with("NEXT #1"), "{text}");
    let add = lines.iter().find(|l| l.starts_with("ADD_COUNTERS")).expect("the counters");
    assert!(add.contains(acc), "the number outlives the loop: {text}");
    assert!(lines.iter().position(|l| l == add) > Some(3), "{text}");
}

/// Toughness and mana value read their own property.
#[test]
fn the_subjects_toughness_and_mana_value_read_their_property() {
    for (p, code) in [(Prop::Toughness, prop::TOUGHNESS), (Prop::ManaValue, prop::MANA_VALUE)] {
        let (text, _) = trigger(vec![counters_equal_to(p, ObjRef::EventSubject)]);
        assert!(text.contains(&format!(", #{code}")), "{text}");
    }
}

/// The source's own number is unchanged: no loop, no group.
#[test]
fn the_sources_power_reads_no_group() {
    let (text, group) = trigger(vec![counters_equal_to(Prop::Power, ObjRef::Source)]);
    assert!(!group);
    assert!(!text.contains("FOR_EACH_OBJ"), "{text}");
}

/// Mutant: the source is used in place of the subject.
#[test]
fn the_sources_power_is_not_the_subjects() {
    let (text, _) = trigger(vec![counters_equal_to(Prop::Power, ObjRef::EventSubject)]);
    assert!(!text.contains("GET r1, ctx.self"), "{text}");
    assert!(!text.contains(", ctx.self, #"), "{text}");
}

/// Outside a trigger body the number stays refused.
#[test]
fn a_number_outside_a_trigger_stays_refused() {
    let e = counters_equal_to(Prop::Power, ObjRef::EventSubject);
    let got = routine::compile(&body(vec![e]), &Subtypes::default());
    assert!(got.is_err(), "refused outside a trigger");
}

/// "If it has greater power than this creature" (CR 603.4): the event's
/// objects carry the first test and the body the second, with the subject read
/// as it last existed.
#[test]
fn an_intervening_if_on_the_subject_compiles_in_both_places() {
    let bigger = Filter::Compare(
        Prop::Power,
        Cmp::Gt,
        Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source))),
    );
    let event = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::AllOf(vec![Filter::Type(CardType::Creature), bigger]),
    };
    let again = Cond::Compare(
        Value::Expr(Box::new(Expr::Sum(Prop::Power, ObjSet::EventGroup))),
        Cmp::Gt,
        Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source))),
    );
    let guarded = Effect::If {
        cond: again,
        then: vec![counters_equal_to(Prop::Power, ObjRef::Source)],
        otherwise: Vec::new(),
    };
    let row = layout::trigger_row(&event, &body(vec![guarded]), &Subtypes::default())
        .expect("the trigger compiles");
    assert!(row.this & this::GROUP != 0);
}
