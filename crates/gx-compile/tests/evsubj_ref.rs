//! Effects that name the object a trigger's event is about (CR 603.2, 608.2h):
//! a copy of it, its exploring and its fight each run once per member of the
//! event group (`routine::evmember`), with the member as the operand. Outside
//! a trigger body the reference stays refused. Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, Zone};
use gx_ir::tokens::{CopyExcept, CopyTokens};
use gx_ir::value::Value;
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
