//! Named counters compile (CR 122.1): the two cost parts that put or remove
//! counters on the source become `ADD_COUNTERS_SELF`/`REMOVE_COUNTERS_SELF`
//! with the kind in bits 8 to 15 (CR 118.3, 602.2b, 122.6), and a
//! `PutCounters` effect on the source writes the counter id the checks read.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_compile::routine::counter as ids;
use gx_front::json;
use gx_ir::effect::Counter;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::leg;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

/// The source as a `Recipients`.
const SOURCE: &str = r#"{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}"#;

/// The sample card: an artifact whose activated ability costs "{2}, put two
/// page counters on this, remove a page counter from this" and puts a stun
/// counter on itself (CR 122.1, 122.1d).
fn sample() -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Artifact"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [],
                "power_toughness": null
            }},
            "abilities": [{{
                "kind": "Activated",
                "args": {{
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{"instructions": [{{
                        "kind": "Effect",
                        "args": {{
                            "result": 4294967295,
                            "operation": {{
                                "kind": "PutCounters",
                                "args": {{"placements": [{{
                                    "amount": {{"args": 1, "kind": "Constant"}},
                                    "kind": {{"Named": "StunCounter"}},
                                    "recipients": {SOURCE},
                                    "selection": null
                                }}]}}
                            }}
                        }}
                    }}]}},
                    "cost": {{"parts": [
                        {{"PutCounters": [{{
                            "amount": {{"args": 2, "kind": "Constant"}},
                            "kind": {{"Named": "PageCounter"}},
                            "recipients": {SOURCE},
                            "selection": null
                        }}]}},
                        {{"RemoveCounters": {{"removals": [{{
                            "amount": {{"Count": {{"args": 1, "kind": "Constant"}}}},
                            "kind": {{"Named": "PageCounter"}},
                            "player": null,
                            "recipients": {SOURCE},
                            "selection": null
                        }}]}}}}
                    ]}},
                    "limits": {{"activators": null, "condition": null, "keyword": null,
                        "modifiers": [], "once": false, "once_each_turn": false, "sorcery": false}},
                    "origin": "Ordinary"
                }}
            }}]
        }}"#
    )
}

fn row() -> layout::Row {
    let card = lower::lower(&face_rec(&sample())).expect("named counters lower");
    layout::compile(&card, &Subtypes::default()).expect("named counters compile")
}

/// CR 122.1: the compiler writes the ids the checks read.
#[test]
fn the_counter_ids_agree() {
    assert_eq!((ids::STUN, ids::PAGE), (5, 6));
}

/// CR 118.3, 602.2b, 122.6: the two counter cost legs carry their kind and
/// count in `n` (amount in bits 0 to 7, kind in bits 8 to 15).
#[test]
fn the_counter_cost_legs_compile() {
    let row = row();
    let legs = &row.abilities[0].legs;
    assert_eq!(legs.len(), 2, "two counter legs: {legs:?}");
    assert_eq!(
        legs[0],
        gx_prog::spell::Leg {
            kind: leg::ADD_COUNTERS_SELF,
            n: 2 | u16::from(ids::PAGE) << 8,
            filter: gx_prog::filter::Filter::ANY,
        }
    );
    assert_eq!(
        legs[1],
        gx_prog::spell::Leg {
            kind: leg::REMOVE_COUNTERS_SELF,
            n: 1 | u16::from(ids::PAGE) << 8,
            filter: gx_prog::filter::Filter::ANY,
        }
    );
}

/// CR 122.1d: the stun counter is the id the untap step reads.
#[test]
fn a_stun_counter_effect_writes_its_id() {
    let row = row();
    let want = assemble_text(&format!("ADD_COUNTERS ctx.self, #{}, #1\nRET", ids::STUN))
        .expect("expected ops");
    assert_eq!(format!("{:?}", row.abilities[0].ops), format!("{want:?}"));
    let ops: Vec<Opcode> = row.abilities[0]
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect();
    assert!(ops.contains(&Opcode::AddCounters), "ops {ops:?}");
}

/// CR 122.1: the named counters with no rules meaning of their own have ids
/// the checks can read, distinct from every earlier id.
#[test]
fn the_m1p_named_counter_ids_are_distinct() {
    let all = [
        (Counter::Gold, ids::GOLD),
        (Counter::Soul, ids::SOUL),
        (Counter::Incubation, ids::INCUBATION),
        (Counter::Fellowship, ids::FELLOWSHIP),
        (Counter::Divinity, ids::DIVINITY),
        (Counter::Revival, ids::REVIVAL),
        (Counter::Wish, ids::WISH),
        (Counter::Bait, ids::BAIT),
        (Counter::Stash, ids::STASH),
    ];
    let mut seen: Vec<u8> = (1..=12).collect();
    for (k, id) in all {
        assert_eq!(ids::of(k, &Subtypes::default()), Ok(id), "{k:?}");
        assert!(!seen.contains(&id), "{k:?} reuses id {id}");
        seen.push(id);
    }
}

/// CR 122.1: each counter with no rules meaning of its own has its own id,
/// above every named kind and clear of the power/toughness and the keyword counters;
/// 0xFF stays "any kind".
#[test]
fn the_plain_counter_ids_are_distinct() {
    use gx_ir::effect::{Counter, PLAIN_COUNTERS};
    let mut seen: Vec<u8> = (1..=31).collect();
    for i in 0..u8::try_from(PLAIN_COUNTERS.len()).expect("list fits u8") {
        let id = ids::of(Counter::Plain(i), &Subtypes::default()).expect("every listed kind has an id");
        let free = (0x20..0x70).contains(&id) || (ids::KEYWORD_TO..0xFF).contains(&id);
        assert!(free, "{i}: id {id} is another range's");
        let register = gx_prog::op::counter_in(u16::from(id));
        assert_eq!(register, None, "{i}: id {id} names a register");
        assert!(!seen.contains(&id), "{i} reuses id {id}");
        seen.push(id);
    }
    let past = u8::try_from(PLAIN_COUNTERS.len()).expect("list fits u8");
    assert!(ids::of(Counter::Plain(past), &Subtypes::default()).is_err());
}

/// CR 122.1b, 613.1f: a keyword counter's id is the keyword counters' base
/// plus its keyword's signature bit, which layer 6 reads as that keyword; a
/// keyword counter whose keyword has no signature bit refuses by name.
#[test]
fn the_keyword_counter_ids_are_their_keyword_bits() {
    use gx_ir::effect::{Counter, KEYWORD_COUNTERS};
    use gx_ir::keyword::Keyword;
    for (i, name) in (0u8..).zip(KEYWORD_COUNTERS) {
        match Keyword::of(name).map(layout::keyword_bit) {
            Some(bit) if bit.count_ones() == 1 => {
                let want = ids::KEYWORD_FROM + bit.trailing_zeros() as u8;
                assert_eq!(ids::of(Counter::Keyword(i), &Subtypes::default()), Ok(want), "{name}");
            }
            _ => assert_eq!(
                ids::of(Counter::Keyword(i), &Subtypes::default()),
                Err(format!("engine:keyword counter {name}")),
                "{name}"
            ),
        }
    }
    let flying = KEYWORD_COUNTERS.iter().position(|n| *n == "Flying");
    let flying = u8::try_from(flying.expect("flying is listed")).expect("fits");
    assert!(ids::of(Counter::Keyword(flying), &Subtypes::default()).is_ok_and(|id| id >= 0x80));
    let past = u8::try_from(KEYWORD_COUNTERS.len()).expect("list fits u8");
    assert!(ids::of(Counter::Keyword(past), &Subtypes::default()).is_err());
}

/// CR 122.1: each rare name of a program has a place of its own, in the order of the names once the program is
/// linked; an eleventh name has none.
#[test]
fn a_program_gives_its_rare_counter_names_places_of_their_own() {
    let st = Subtypes::default();
    let id = |i, st: &Subtypes| ids::of(Counter::Rare(i), st);
    let places = gx_ir::effect::RARE_PLACES;
    assert_eq!((id(9, &st), id(2, &st), id(9, &st)), (Ok(places[0]), Ok(places[1]), Ok(places[0])));
    let linked = Subtypes::with_rare_counters(st.rare_counters());
    assert_eq!((id(9, &linked), id(2, &linked)), (Ok(places[1]), Ok(places[0])));
    assert!((10..18).all(|i| id(i, &linked).is_ok()));
    assert_eq!(id(18, &linked), Err("compile:rare counter names".to_owned()));
    assert_eq!(id(17, &linked), Ok(places[9]));
}
