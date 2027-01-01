//! What a put says of the permanent as it enters (`Effect::EntersWhen`, CR 614.1c, 614.12) compiles to a gate
//! behind the put, before the counters or the effect it guards. The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Counter, Effect, Players, Target, TargetKind};
use gx_ir::enter::{CounterChoice, EntersWhen, Entry};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value;
use gx_prog::op::Opcode;

/// "Put target card onto the battlefield", then `says`.
fn codes(says: Vec<EntersWhen>) -> Result<Vec<u16>, String> {
    let mut effects = vec![Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(ObjSet::One(ObjRef::Target(0))),
        to: Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::You,
    }))];
    effects.extend(says.into_iter().map(|w| Effect::EntersWhen(Box::new(w))));
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Graveyard),
            filter: Filter::Any,
            players: Players::All,
        }],
        effects,
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default())?;
    Ok(c.ops.iter().map(|o| o.code()).collect())
}

fn counters(test: Filter) -> EntersWhen {
    EntersWhen {
        test,
        tapped: false,
        counters: vec![(Counter::PlusOne, Value::Fixed(1))],
    }
}

#[test]
fn each_gate_stands_right_before_its_counters_in_the_batch_of_the_put() {
    let ty = |t| counters(Filter::Type(t));
    let got = codes(vec![ty(CardType::Creature), ty(CardType::Planeswalker)]).unwrap();
    let want = [
        Opcode::PutOntoBattlefield,
        Opcode::Designate,
        Opcode::AddCounters,
        Opcode::Designate,
        Opcode::AddCounters,
    ]
    .map(|o| o as u16);
    assert!(got.windows(want.len()).any(|w| w == want), "{got:?}");
    let at = |o: Opcode| got.iter().position(|&c| c == o as u16);
    assert!(at(Opcode::BatchOpen) < at(Opcode::PutOntoBattlefield));
    assert!(at(Opcode::BatchClose) > at(Opcode::AddCounters));
}

/// A test of what stands around the object, not of what it is, has no answer before it is there.
#[test]
fn a_filter_that_asks_more_than_what_it_is_refuses() {
    let why = codes(vec![counters(Filter::Any)]).unwrap_err();
    assert_eq!(why, "engine:enters when filter");
}

fn kicked(gives: Option<Keyword>, counters: Vec<(Counter, Value)>) -> Result<Rows, String> {
    let mut r = Rows::default();
    let e = Entry {
        counters,
        gives,
        ..Entry::default()
    };
    row(&e, &Subtypes::default(), &mut r).map(|()| r)
}

/// CR 702.33d: the keyword is under the test of the counters; without them there is no test to stand under.
#[test]
fn a_keyword_it_enters_with_shares_the_condition_of_the_counters() {
    let two = || {
        let n = Value::When(Box::new(Cond::Kicked), Box::new(Value::Fixed(2)));
        vec![(Counter::PlusOne, n)]
    };
    let e = kicked(Some(Keyword::Flying), two()).unwrap().entry();
    assert_ne!(e.gives, 0);
    let other = kicked(Some(Keyword::Trample), two()).unwrap().entry();
    assert_ne!(e.gives, other.gives);
    assert_eq!(kicked(None, two()).unwrap().entry().gives, 0);
    let why = kicked(Some(Keyword::Flying), vec![]).err();
    assert_eq!(why.as_deref(), Some("engine:enter keyword"));
}

/// CR 614.12a, 702.138c: the choice of counters stands under the one test the entry has, which other
/// counters share or don't have.
#[test]
fn a_choice_of_counters_shares_the_condition_of_the_counters() {
    let of = |when: Cond, counters: Vec<(Counter, Value)>| {
        let choice = CounterChoice {
            kinds: vec![Counter::PlusOne, Counter::Stun],
            take: 1,
            when: Some(when),
        };
        let e = Entry {
            either: Some(choice),
            counters,
            ..Entry::default()
        };
        let mut r = Rows::default();
        row(&e, &Subtypes::default(), &mut r).map(|()| r.entry())
    };
    let kicked = |n: i32| Value::When(Box::new(Cond::Kicked), Box::new(Value::Fixed(n)));
    let two = || vec![(Counter::PlusOne, kicked(2))];
    let e = of(Cond::Kicked, vec![]).unwrap();
    assert!(e.either.gated && e.pair1_if.kind != gx_prog::spell::cond::NONE);
    assert_eq!(of(Cond::Kicked, two()).unwrap().pair1_if, e.pair1_if);
    let plain = |k| (k, Value::Fixed(1));
    let both = vec![plain(Counter::PlusOne), plain(Counter::Stun)];
    let why = "engine:enter counter choice";
    assert_eq!(of(Cond::Kicked, both).unwrap_err(), why);
}

/// CR 614.12a: one of two or three kinds, or two of three, is one question; no other number is.
#[test]
fn a_choice_of_counters_is_one_question_of_two_or_three_kinds() {
    const ALL: [Counter; 3] = [Counter::PlusOne, Counter::MinusOne, Counter::Stun];
    let of = |kinds: &[Counter], take: u8| {
        let choice = CounterChoice {
            kinds: kinds.to_vec(),
            take,
            when: None,
        };
        let e = Entry {
            either: Some(choice),
            ..Entry::default()
        };
        let mut r = Rows::default();
        row(&e, &Subtypes::default(), &mut r).map(|()| r.entry().either)
    };
    assert!(!of(&ALL[..2], 1).unwrap().gated);
    let one = of(&ALL[..2], 1).unwrap();
    assert!(!one.all_but && one.kinds[2] == 0);
    assert!(of(&ALL, 2).unwrap().all_but);
    for (kinds, take) in [(&ALL[..1], 1), (&ALL[..2], 2), (&ALL[..], 3)] {
        assert_eq!(of(kinds, take).unwrap_err(), "engine:enter counter choice");
    }
    let twice = [Counter::PlusOne, Counter::PlusOne];
    assert_eq!(of(&twice, 1).unwrap_err(), "engine:enter counter choice");
}
