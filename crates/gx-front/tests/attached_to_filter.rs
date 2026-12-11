//! Lowering of `ObjectFilter::AttachedTo` (CR 301.5, 303.4, 608.2c; #4076):
//! permanents attached to the ability's source or a target (`SameObject(Source
//! | Target)` and direct `Source | Target`), positive and negated, with zero
//! unread fields, out-of-scope refusals, and real release faces.

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::filter::filter;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::filter::{Filter, ObjRef};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// CR 301.5, 303.4, 608.2c: `ObjectFilter::AttachedTo` lowers for
/// `SameObject(Source | Target)` and direct `Source | Target`, positive and
/// negated, reading every present JSON field.
#[test]
fn attached_to_filter_lowers_source_and_target_forms_and_reads_all_fields() {
    let cases = [
        (
            r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"Source"}}}"#,
            Filter::AttachedTo(ObjRef::Source),
        ),
        (
            r#"{"kind":"Not","args":{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"Source"}}}}"#,
            Filter::Not(Box::new(Filter::AttachedTo(ObjRef::Source))),
        ),
        (
            r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"Target","args":{"slot":0,"index":0}}}}"#,
            Filter::AttachedTo(ObjRef::Target(0)),
        ),
        (
            r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"Target","args":{"slot":1,"index":0}}}}"#,
            Filter::AttachedTo(ObjRef::Target(1)),
        ),
        (
            r#"{"kind":"Not","args":{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"Target","args":{"slot":0,"index":0}}}}}"#,
            Filter::Not(Box::new(Filter::AttachedTo(ObjRef::Target(0)))),
        ),
        (
            r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#,
            Filter::AttachedTo(ObjRef::Source),
        ),
        (
            r#"{"kind":"AttachedTo","args":{"kind":"Target","args":{"slot":2,"index":0}}}"#,
            Filter::AttachedTo(ObjRef::Target(2)),
        ),
    ];
    for (raw, want) in cases {
        let v = json(raw);
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("AttachedTo filter lowers"), want);
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields for {raw}: {unread:?}");
    }
}

/// Out-of-scope `ObjectFilter::AttachedTo` host filters stay refused.
#[test]
fn out_of_scope_attached_to_filter_shapes_refuse() {
    let bad = [
        // Host is a Zone InSet ("attached to a creature").
        r#"{"kind":"AttachedTo","args":{"kind":"InSet","args":{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}}}"#,
        // Host is Targets set ("attached to any of those creatures").
        r#"{"kind":"AttachedTo","args":{"kind":"InSet","args":{"kind":"Targets","args":0}}}"#,
        // Host is nested AttachedTo(Source) ("attached to enchanted creature").
        r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}"#,
        // Host is EventSubject / Affected / non-zero target index.
        r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"EventSubject"}}}"#,
        r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"Affected"}}}"#,
        r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"Target","args":{"slot":0,"index":1}}}}"#,
        r#"{"kind":"AttachedTo","args":{"kind":"Any"}}"#,
    ];
    for raw in bad {
        let v = json(raw);
        assert!(filter(&v).is_err(), "expected refusal for {raw}");
    }
}

/// CR 301.5, 303.4, 608.2c: real pool cards previously blocked solely by
/// `ObjectFilter::AttachedTo` lower through `Index::open`.
#[test]
fn release_attached_to_filter_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("attached_to_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let cases = [
        // AttachedTo(SameObject(Source)) — spell / static / trigger / activated.
        ("102b0a65-f2e0-4ef3-a9dc-4a85557b852e", "AttachedTo(Source)"),
        ("10c48d19-d91f-4674-b186-477acaf08e5a", "AttachedTo(Source)"),
        ("23db92aa-d4db-49e3-a5bc-7b120e02822f", "AttachedTo(Source)"),
        ("26e92eb8-7a23-4e7e-be83-244bb6078606", "AttachedTo(Source)"),
        // AttachedTo(SameObject(Target(0))).
        (
            "2597a1ee-fe9e-44b5-a5e3-d34332c6c123",
            "AttachedTo(Target(0))",
        ),
        (
            "26f8626a-ce64-450c-bda5-833df2fbb4fb",
            "AttachedTo(Target(0))",
        ),
    ];
    for (id, needle) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
    // Out-of-scope InSet / nested-AttachedTo hosts stay refused.
    for id in [
        "0b772ef2-b760-400b-8e5b-f4b98e6c935d",
        "097992a9-7b88-4c3f-8191-1ff10a4a735d",
    ] {
        assert!(
            ix.lower_one(id).expect("lookup ok").is_none(),
            "{id} should stay refused"
        );
    }
}
