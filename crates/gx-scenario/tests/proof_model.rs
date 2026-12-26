//! The proof templates' own reader and model of the rules (docs/hld/16-scenarios.md, "Proof
//! templates"), on written texts: what they do not know is no case, and what they know follows
//! the rules without the engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::proof::text::{self, Op, Sel, Text};
use gx_scenario::proof::world::{Facts, More, Pick, Thing, World, Zone};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

/// An ability with one target creature and these operations.
fn ability(ops: &[&str]) -> Value {
    let ops: Vec<String> = (ops.iter())
        .map(|o| format!(r#"{{"kind":"Effect","args":{{"operation":{o},"result":4294967295}}}}"#))
        .collect();
    json(&format!(
        r#"{{"announcement":{{"modes":null,"targets":[{{"slot":0,"players":null,
        "count":{{"Exactly":{{"kind":"Constant","args":1}}}},
        "filter":{{"kind":"CardType","args":"Creature"}},
        "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}}}}]}},
        "body":{{"instructions":[{}]}}}}"#,
        ops.join(",")
    ))
}

const DRAW: &str = r#"{"kind":"Draw","args":{"amount":{"kind":"Constant","args":2},
    "players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#;

fn destroy(more: &str) -> String {
    format!(
        r#"{{"kind":"Destroy","args":{{"objects":{{"kind":"One","args":{{"kind":"Target",
        "args":{{"index":0,"slot":0}}}}}},"regeneration":true{more}}}}}"#
    )
}

fn creature(tag: &str, seat: usize, size: (i64, i64)) -> Thing {
    let card = Facts {
        types: vec!["Creature".into()],
        size: Some(size),
        ..Facts::default()
    };
    Thing::new(tag, card, seat, Zone::Field)
}

/// Seat 1 has a 2/2 and seat 2 a 3/3; three named cards are on top of seat 1's library.
fn world(t: &Text, pick: usize) -> World {
    let mut things = vec![creature("a", 1, (2, 2)), creature("b", 2, (3, 3))];
    for k in 0..3 {
        things.push(Thing::new(
            &format!("l{k}"),
            Facts::default(),
            1,
            Zone::Library,
        ));
    }
    let mut w = World {
        step: "main1",
        you: 1,
        this: 0,
        x: 0,
        things,
        life: [20; 5],
        hand: [0; 5],
        library: [0; 5],
        yard: [0; 5],
        picks: Vec::new(),
        deck: vec![2, 3, 4],
        asks: Vec::new(),
        more: More::default(),
    };
    if let [target] = &t.targets[..] {
        let legal = w.legal(target).expect("a word the model knows");
        assert!(legal.contains(&Pick::Thing(pick)));
        w.picks.push(vec![Pick::Thing(pick)]);
    }
    w
}

#[test]
fn a_text_is_followed_in_order_on_the_model() {
    let t = text::text(&ability(&[DRAW, &destroy("")])).expect("read");
    assert_eq!(t.ops.len(), 2);
    let mut w = world(&t, 1);
    w.run(&t.ops).expect("modelled");
    w.settle().expect("settled");
    assert_eq!(w.things[1].zone, Zone::Yard);
    assert_eq!(w.things[0].zone, Zone::Field);
    let hand = w.things.iter().filter(|t| t.zone == Zone::Hand).count();
    assert_eq!((hand, w.deck.len()), (2, 1));
}

#[test]
fn a_field_the_reader_does_not_know_is_no_case() {
    assert!(text::text(&ability(&[&destroy("")])).is_some());
    assert!(text::text(&ability(&[&destroy(r#","unless":null"#)])).is_some());
    assert!(text::text(&ability(&[&destroy(r#","unless":"Paid""#)])).is_none());
    assert!(text::text(&ability(&[r#"{"kind":"Unheard","args":{}}"#])).is_none());
}

#[test]
fn a_creature_with_no_toughness_left_dies_and_a_sacrifice_is_asked_for() {
    let mut w = world(&Text::default(), 0);
    let gone = Op::Sacrifice(Sel::This);
    w.run(std::slice::from_ref(&gone))
        .expect("on the battlefield");
    assert_eq!(w.things[0].zone, Zone::Yard);
    // It is a new object now: a second sacrifice is nothing the model follows.
    assert!(w.run(&[gone]).is_none());
    w.things[1].pump = (0, -3);
    w.settle().expect("settled");
    assert_eq!(w.things[1].zone, Zone::Yard);
}
