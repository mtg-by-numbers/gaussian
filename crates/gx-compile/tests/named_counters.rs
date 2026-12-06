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
    use gx_ir::effect::Counter;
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
        assert_eq!(ids::of(k), Ok(id), "{k:?}");
        assert!(!seen.contains(&id), "{k:?} reuses id {id}");
        seen.push(id);
    }
}

/// CR 122.1: each counter with no rules meaning of its own has its own id,
/// above every named kind and below the keyword counters.
#[test]
fn the_plain_counter_ids_are_distinct() {
    use gx_ir::effect::{Counter, PLAIN_COUNTERS};
    let mut seen: Vec<u8> = (1..=31).collect();
    for i in 0..u8::try_from(PLAIN_COUNTERS.len()).expect("list fits u8") {
        let id = ids::of(Counter::Plain(i)).expect("every listed kind has an id");
        assert!(id < 0x80, "{i}: id {id} is a keyword counter's");
        assert!(!seen.contains(&id), "{i} reuses id {id}");
        seen.push(id);
    }
    let past = u8::try_from(PLAIN_COUNTERS.len()).expect("list fits u8");
    assert!(ids::of(Counter::Plain(past)).is_err());
}
