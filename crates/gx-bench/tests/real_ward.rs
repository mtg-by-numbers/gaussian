//! Ward on real-card data (CR 702.21a): the release's ward node, lowered by
//! the front end and compiled, reaches the engine through `RealBook`: the
//! face carries `kw::WARD`, `Program::ward_cost` answers the printed cost,
//! and a cost the compact ward code cannot hold is in `Program::ward_costs`,
//! so the engine's ward code round-trips it. An invented two-card pool built
//! from hand-written ability JSON (no card names, no release needed).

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
        levels: Vec::new(),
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
