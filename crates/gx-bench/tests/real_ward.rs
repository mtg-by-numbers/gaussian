// card-data: none (hand-written ability JSON; uses gx_bench::real::RealBook)
//! Ward on real-card data (CR 702.21a): the release's ward node, lowered by
//! the front end and compiled, reaches the engine through `RealBook`: the
//! face carries `kw::WARD`, `Program::ward_cost` answers the printed cost,
//! and a cost the compact ward code cannot hold is in `Program::ward_costs`,
//! so the engine's ward code round-trips it; a "ward - pay N life" face answers
//! `Program::ward_life` (CR 119.4). An invented pool built from hand-written
//! ability JSON (no card names, no release needed).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::trigger::keyword::{encode_ward, ward_pips};
use gx_front::ir::card::Card;
use gx_front::ir::filter::CardType;
use gx_front::json;
use gx_front::lower::{self, Lowered};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
use gx_view::ce::part::Program;

/// A 2/2 creature whose one ability is the release's ward node with mana
/// symbols `syms`, lowered.
fn ward_creature(id: &str, syms: &str) -> Lowered {
    let node = format!(
        r#"{{"kind":"Keyword","args":{{"kind":"WithReminder","args":{{"keyword":{{"kind":"Ward","args":{{"parts":[{{"Mana":{syms}}}]}}}},"reminder":true}}}}}}"#
    );
    let v = json::parse(node.as_bytes()).expect("ward JSON parses");
    let ability = lower::ability::ability(&v).expect("ward lowers");
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities: vec![ability],
            ..Card::default()
        },
        layout: Default::default(),
        faces: Vec::new(),
        face_names: Vec::new(),
        levels: Vec::new(),
        case: None,
        meld: None,
    }
}

#[test]
fn real_ward_costs_reach_the_engine() {
    // Card 1: ward {2} (compact code). Card 2: ward {1}{U}{U} (two of one
    // lane: only the table holds it).
    let a = ward_creature("00000000-0000-0000-0000-000000021001", r#"[{"Generic":2}]"#);
    let b = ward_creature(
        "00000000-0000-0000-0000-000000021002",
        r#"[{"Generic":1},{"Color":"Blue"},{"Color":"Blue"}]"#,
    );
    let book = RealBook::of(&[&a, &b]).expect("ward pool compiles");
    let two = [0, 0, 0, 0, 0, 0, 0, 2];
    let blue = [0, 2, 0, 0, 0, 0, 0, 1];
    for (card, cost) in [(1u16, two), (2, blue)] {
        assert_ne!(book.face(card, 0).keywords & kw::WARD, 0, "card {card}");
        assert_eq!(book.ward_cost(card, 0), cost, "card {card}");
        let code = encode_ward(&book, cost).expect("ward cost encodes");
        assert_eq!(ward_pips(&book, code), cost, "card {card}");
    }
    assert_eq!(book.ward_costs(), &[blue], "only the non-compact cost");
    assert_eq!(book.ward_cost(3, 0), [0; 8], "no such card");
}

/// A 2/2 creature whose one ability is the release's `Keyword::Ward` node with
/// a constant `Life` cost `n`, lowered (CR 702.21a, 119.4).
fn ward_life_creature(id: &str, n: i64) -> Lowered {
    let node = format!(
        r#"{{"kind":"Keyword","args":{{"kind":"Ward","args":{{"parts":[{{"Life":{{"kind":"Constant","args":{n}}}}}]}}}}}}"#
    );
    let v = json::parse(node.as_bytes()).expect("ward life JSON parses");
    let ability = lower::ability::ability(&v).expect("ward life lowers");
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities: vec![ability],
            ..Card::default()
        },
        layout: Default::default(),
        faces: Vec::new(),
        face_names: Vec::new(),
        levels: Vec::new(),
        case: None,
        meld: None,
    }
}

/// CR 702.21a: a ward of other parts reaches the engine whole, by an index past
/// what a life ward uses, so neither a mana nor a life ward's cost is read for it.
#[test]
fn a_ward_of_other_parts_reaches_the_engine() {
    use gx_core::trigger::keyword::{WARD_BASE, WARD_LIFE_BASE, ward_cost_ability, ward_life_n};
    use gx_prog::spell::leg;
    let a = ward_life_creature("00000000-0000-0000-0000-000000021005", 3);
    let mut b = ward_creature("00000000-0000-0000-0000-000000021006", r#"[{"Generic":2}]"#);
    let node = r#"{"kind":"Keyword","args":{"kind":"Ward","args":{"parts":[{"Mana":[{"Generic":2}]},{"Life":{"kind":"Constant","args":2}}]}}}"#;
    let v = json::parse(node.as_bytes()).expect("ward JSON parses");
    b.card.abilities = vec![lower::ability::ability(&v).expect("ward lowers")];
    let book = RealBook::of(&[&a, &b]).expect("ward pool compiles");
    assert_eq!(book.ward_life(1, 0), 3);
    assert_eq!(book.ward_life(2, 0), 0x80);
    let code = WARD_LIFE_BASE | 0x80;
    let ab = ward_cost_ability(&book, code).expect("its cost");
    assert_eq!(ab.cost, [0, 0, 0, 0, 0, 0, 0, 2]);
    assert_eq!((ab.costs[0].kind, ab.costs[0].n), (leg::LIFE, 2));
    assert_eq!(ab.costs.len(), 1);
    assert_eq!(ward_life_n(code), 0, "it is no payment of 128 life");
    assert!(ward_cost_ability(&book, code | 1).is_none(), "no such row");
    let plain = ward_cost_ability(&book, WARD_BASE | 2).expect("ward {2}");
    assert!(plain.costs.is_empty());
}

/// CR 702.21a, 119.4: a printed "ward - pay 3 life" face carries the ward bit
/// and answers `Program::ward_life` with 3, and no face without it does.
#[test]
fn real_life_ward_reaches_the_engine() {
    let a = ward_life_creature("00000000-0000-0000-0000-000000021003", 3);
    let b = ward_creature("00000000-0000-0000-0000-000000021004", r#"[{"Generic":2}]"#);
    let book = RealBook::of(&[&a, &b]).expect("ward pool compiles");
    assert_ne!(book.face(1, 0).keywords & kw::WARD, 0, "card 1");
    assert_eq!(book.ward_life(1, 0), 3, "card 1 pays 3 life");
    assert_eq!(book.ward_life(2, 0), 0, "a mana ward has no life cost");
    assert_eq!(book.ward_cost(1, 0), [0; 8], "a life ward holds no mana");
    assert_eq!(book.ward_life(3, 0), 0, "no such card");
}

#[test]
fn ward_table_holds_at_most_128() {
    let pool: Vec<Lowered> = (0..129u32)
        .map(|i| {
            let syms = format!(r#"[{{"Generic":{i}}},{{"Color":"Blue"}},{{"Color":"Blue"}}]"#);
            ward_creature(&format!("00000000-0000-0000-0000-{:012}", 22000 + i), &syms)
        })
        .collect();
    let refs: Vec<&Lowered> = pool.iter().collect();
    assert!(RealBook::of(&refs[..128]).is_ok(), "128 costs fit");
    assert_eq!(
        RealBook::of(&refs).err().as_deref(),
        Some("ward table full")
    );
}
