//! Lowering of the attachment-state filters (CR 700.9, 301.5, 303.4; #4322):
//! `ObjectFilter::Modified`, `ObjectState::Equipped` and `ObjectState::Enchanted`,
//! positive and negated, with zero unread fields, and real release faces.

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::filter::filter;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::filter::Filter;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The three kinds lower to their own leaf, and "not enchanted" is its negation.
#[test]
fn modified_equipped_enchanted_lower_and_read_every_field() {
    let cases = [
        (r#"{"kind":"Modified"}"#, Filter::Modified),
        (r#"{"kind":"State","args":"Equipped"}"#, Filter::Equipped),
        (r#"{"kind":"State","args":"Enchanted"}"#, Filter::Enchanted),
        (
            r#"{"kind":"Not","args":{"kind":"State","args":"Enchanted"}}"#,
            Filter::Not(Box::new(Filter::Enchanted)),
        ),
    ];
    for (raw, want) in cases {
        let v = json(raw);
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("attachment state lowers"), want, "{raw}");
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields for {raw}: {unread:?}");
    }
}

/// A state no family names stays refused by name.
#[test]
fn other_states_keep_their_refusal() {
    let v = json(r#"{"kind":"State","args":"Foretold"}"#);
    assert!(filter(&v).is_err());
}

/// Real pool cards that the three refusals alone blocked now lower.
#[test]
fn release_attachment_state_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("attachment_state_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let cases = [
        ("127ce189-2758-4789-9e02-4aa71d013431", "Enchanted"),
        ("a6fd90dc-0ec3-4dce-a77a-4d04f5e254bf", "Enchanted"),
        ("00ed7aca-b3c1-4d48-acd5-b1596daeb4c3", "Equipped"),
        ("0d977dc5-807b-4fab-b44b-ccad5e3d63e3", "Equipped"),
        ("0eaec4ec-0f50-4470-a7bf-acd8c6c52dc2", "Equipped"),
        ("0727ce6a-aae2-4ddc-9e6c-b18011c5bd37", "Modified"),
        ("8df42f4a-022c-4fcb-a953-fb165fdbfc13", "Modified"),
    ];
    for (id, needle) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
}
