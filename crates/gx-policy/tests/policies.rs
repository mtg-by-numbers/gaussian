//! `Policies` is a registry that is a value: a policy defined outside the
//! crate registers by name, and the builtin table is the baselines.

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::{Pending, SeatView};
use gx_policy::{Ctx, Info, Policies, Policy, RegisterError, Tier, answer, info, names};
use gx_state::store::n4;

static FIRST_INFO: Info = Info {
    name: "test-first",
    tier: Tier::Experimental,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: 0,
};

/// Always index 0, and counts what it was asked.
struct TestFirst {
    asked: u32,
}

impl Policy for TestFirst {
    fn info(&self) -> &'static Info {
        &FIRST_INFO
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.asked = 0;
    }
    fn choose(&mut self, _v: &SeatView<'_>, _p: &Pending<'_>, _cx: &Ctx) -> u16 {
        self.asked += 1;
        0
    }
}

fn make_test_first() -> Box<dyn Policy + Send> {
    Box::new(TestFirst { asked: 0 })
}

fn made_name(p: &Policies, name: &str) -> &'static str {
    p.make(name).expect("made").info().name
}

#[test]
fn a_registered_policy_is_made_by_name() {
    let mut p = Policies::builtin();
    p.register(make_test_first).expect("registers");
    assert_eq!(made_name(&p, "test-first"), "test-first");
    assert_eq!(p.info("test-first"), Some(&FIRST_INFO));
    assert!(p.make("nope").is_none());
    assert!(p.info("nope").is_none());
}

#[test]
fn names_are_the_baselines_then_registrations_in_order() {
    fn second() -> Box<dyn Policy + Send> {
        Box::new(Second(TestFirst { asked: 0 }))
    }
    static SECOND_INFO: Info = Info {
        name: "test-second",
        ..FIRST_INFO
    };
    struct Second(TestFirst);
    impl Policy for Second {
        fn info(&self) -> &'static Info {
            &SECOND_INFO
        }
        fn reset(&mut self, seed: u64, seat: u8) {
            self.0.reset(seed, seat);
        }
        fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
            self.0.choose(v, p, cx)
        }
    }
    let mut p = Policies::builtin();
    p.register(make_test_first).unwrap();
    p.register(second).unwrap();
    let mut want: Vec<&str> = names().to_vec();
    want.extend(["test-first", "test-second"]);
    assert_eq!(p.names().collect::<Vec<_>>(), want);
}

#[test]
fn refusals_are_typed() {
    let mut p = Policies::builtin();
    assert_eq!(
        p.register_as("", make_test_first),
        Err(RegisterError::EmptyName)
    );
    assert_eq!(
        p.register_as("hbot", make_test_first),
        Err(RegisterError::NameTaken("hbot"))
    );
    assert_eq!(
        p.register_as("other", make_test_first),
        Err(RegisterError::NameMismatch {
            asked: "other",
            made: "test-first"
        })
    );
    p.register(make_test_first).unwrap();
    assert_eq!(
        p.register(make_test_first),
        Err(RegisterError::NameTaken("test-first"))
    );
    // A refusal changes nothing.
    assert_eq!(p.names().count(), names().len() + 1);
}

#[test]
fn builtin_makes_every_baseline() {
    let p = Policies::builtin();
    assert_eq!(p.names().collect::<Vec<_>>(), names());
    for &n in names() {
        let made = p.make(n).unwrap_or_else(|| panic!("{n} makes"));
        assert_eq!(made.info(), info(n).unwrap());
        assert_eq!(p.info(n), info(n));
    }
}

/// Answers 0, 1, 2, ... and 0 again after `reset`: its answer is its own
/// count, so memory shared between two made policies would show.
struct Counter(u16);

static COUNTER_INFO: Info = Info {
    name: "test-counter",
    ..FIRST_INFO
};

impl Policy for Counter {
    fn info(&self) -> &'static Info {
        &COUNTER_INFO
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.0 = 0;
    }
    fn choose(&mut self, _v: &SeatView<'_>, _p: &Pending<'_>, _cx: &Ctx) -> u16 {
        self.0 += 1;
        self.0 - 1
    }
}

fn make_counter() -> Box<dyn Policy + Send> {
    Box::new(Counter(0))
}

#[test]
fn two_made_policies_share_nothing() {
    let mut p = Policies::new();
    p.register(make_counter).unwrap();
    let mut a = p.make("test-counter").unwrap();
    let mut b = p.make("test-counter").unwrap();
    let mut g = Box::new(n4::Store::EMPTY);
    let cx = Ctx {
        seed: 1,
        seat: 1,
        ordinal: 0,
        turn: 1,
    };
    let d = Decision {
        seat: 1,
        answerer: 1,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 3,
        tag: 1,
    };
    let codes: Vec<u32> = (0..3).map(|i| code(class::CHOOSE, i)).collect();
    let mut ask = |q: &mut Box<dyn Policy + Send>| answer(&mut **q, &mut *g, None, &d, &codes, &cx);
    assert_eq!((ask(&mut a), ask(&mut a)), (0, 1));
    assert_eq!(ask(&mut b), 0, "the second policy is still fresh");
    assert_eq!(ask(&mut a), 2);
}

#[test]
fn closure_captured_policy_registers_and_makes() {
    use std::sync::Arc;
    static CAPTURED_INFO: Info = Info {
        name: "test-captured",
        ..FIRST_INFO
    };
    struct Captured(Arc<u16>);
    impl Policy for Captured {
        fn info(&self) -> &'static Info {
            &CAPTURED_INFO
        }
        fn reset(&mut self, _seed: u64, _seat: u8) {}
        fn choose(&mut self, _v: &SeatView<'_>, _p: &Pending<'_>, _cx: &Ctx) -> u16 {
            *self.0
        }
    }
    let shared = Arc::new(2u16);
    let mut p = Policies::new();
    p.register(move || Box::new(Captured(Arc::clone(&shared))))
        .expect("closure registers");
    let mut pol = p.make("test-captured").expect("made");
    let mut g = Box::new(n4::Store::EMPTY);
    let cx = Ctx {
        seed: 1,
        seat: 0,
        ordinal: 0,
        turn: 1,
    };
    let d = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 3,
        tag: 1,
    };
    let codes: Vec<u32> = (0..3).map(|i| code(class::CHOOSE, i)).collect();
    assert_eq!(answer(&mut *pol, &mut *g, None, &d, &codes, &cx), 2);
}
