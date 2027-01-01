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
use gx_ir::filter::{CardType, Filter, ObjRef, Relation};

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
        // The host of the source: only a static's size counts these (`gx-compile::count::amount`);
        // the compiler refuses it by name everywhere else.
        (
            r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}"#,
            Filter::AttachedTo(ObjRef::AttachedToSource),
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
        // Host is a Zone InSet outside the battlefield or over a player scope.
        r#"{"kind":"AttachedTo","args":{"kind":"InSet","args":{"kind":"Zone","args":{"scope":{"Shared":"Graveyard"},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}}}"#,
        r#"{"kind":"AttachedTo","args":{"kind":"InSet","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}}}"#,
        // Host is Targets set ("attached to any of those creatures").
        r#"{"kind":"AttachedTo","args":{"kind":"InSet","args":{"kind":"Targets","args":0}}}"#,
        // Host is what a target is attached to.
        r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"AttachedTo","args":{"kind":"Target","args":{"slot":0,"index":0}}}}}"#,
        // Host is a block pair role outside a pair trigger, or Affected / non-zero target index.
        r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"BlockPair","args":"Other"}}}"#,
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
    let id = "097992a9-7b88-4c3f-8191-1ff10a4a735d";
    assert!(
        ix.lower_one(id).expect("lookup ok").is_none(),
        "{id} should stay refused"
    );
}

/// CR 301.5, 303.4: "attached to a creature (you control)" lowers to
/// `AttachedToMatching` over the host's filter, positive and negated, reading
/// every present JSON field.
#[test]
fn host_set_lowers_to_attached_to_matching() {
    let host = |inner: &str| {
        format!(
            r#"{{"kind":"AttachedTo","args":{{"kind":"InSet","args":{{"kind":"Zone","args":{{"scope":{{"Shared":"Battlefield"}},"kind":"Permanent","filter":{inner}}}}}}}}}"#
        )
    };
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let yours = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;
    let cases = [
        (
            host(creature),
            Filter::AttachedToMatching(Box::new(Filter::AllOf(vec![
                Filter::Permanent,
                Filter::Type(CardType::Creature),
            ]))),
        ),
        (
            host(yours),
            Filter::AttachedToMatching(Box::new(Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                ]),
            ]))),
        ),
    ];
    for (raw, want) in cases {
        let v = json(&raw);
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("host filter lowers"), want);
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields for {raw}: {unread:?}");
    }
}

/// The eight pool cards that named a host set and nothing else lower.
#[test]
fn release_host_set_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("attached_to_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for id in [
        "330e109c-1885-4946-9edc-895408519b3d",
        "3d4ec57a-8541-42ed-9790-7933f96c8adf",
        "86ddbc56-3318-49cf-be95-78772ef87637",
        "b8d66cd6-15db-41ff-bae3-60f1aad3ea23",
        "f57901c2-80c6-49d6-8de3-c96aaeb72bbf",
        "acfc3e07-757f-4ccf-a65e-bee07ce87f40",
        "7b2e2c4b-b8fd-440c-8a79-de6532022745",
        "fa879d99-3d2b-4a9a-a17f-d5ac109f8f44",
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains("AttachedToMatching"), "{id}: {dbg}");
    }
}

/// CR 303.4, 608.2h: "attached to the source's host, now or last known" lowers
/// to `AttachedTo(AttachedToSourceLki)`, positive and negated, with no unread field.
#[test]
fn attached_to_the_sources_host_lowers() {
    let raw = r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"AttachedToCurrentOrLastKnown","args":{"kind":"Source"}}}}"#;
    let v = json(raw);
    let (res, ledger) = fields::armed(&v, || filter(&v));
    assert_eq!(res.expect("lowers"), Filter::AttachedTo(ObjRef::AttachedToSourceLki));
    assert!(ledger.unread(&v).is_empty());
    // The source's host is no target's: that form stays refused.
    let other = r#"{"kind":"AttachedTo","args":{"kind":"SameObject","args":{"kind":"AttachedToCurrentOrLastKnown","args":{"kind":"Target","args":{"slot":0,"index":0}}}}}"#;
    assert!(filter(&json(other)).is_err());
}

/// The two pool cards that name a block pair's other creature or the source's host lower
/// as `AttachedTo(EventSubject)` and `AttachedTo(AttachedToSourceLki)`.
#[test]
fn release_named_object_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("attached_to_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for (id, needle) in [
        ("68a6fd00-9cb0-4518-97aa-b7f475da58c1", "AttachedTo(EventSubject)"),
        ("d9193641-a7f4-40d3-ac62-15015acece4e", "AttachedTo(AttachedToSourceLki)"),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
}

/// CR 301.5, 303.4, 608.2h: "the object a target is attached to" and "the object
/// the source's host is attached to" lower to `HostOfTarget(i)` and
/// `HostOfSourceHost`, as an object and as an identity filter, reading every field.
#[test]
fn the_host_of_a_target_or_of_the_sources_host_lowers() {
    use gx_front::lower::filter::obj_ref;
    let target = r#"{"kind":"AttachedTo","args":{"kind":"Target","args":{"slot":1,"index":0}}}"#;
    let source_host = r#"{"kind":"AttachedTo","args":{"kind":"AttachedToCurrentOrLastKnown","args":{"kind":"Source"}}}"#;
    for (raw, want) in [
        (target, ObjRef::HostOfTarget(1)),
        (source_host, ObjRef::HostOfSourceHost),
    ] {
        let v = json(raw);
        let (res, ledger) = fields::armed(&v, || obj_ref(&v));
        assert_eq!(res.expect("host object lowers"), want);
        assert!(ledger.unread(&v).is_empty(), "unread fields for {raw}");
        let same = json(&format!(r#"{{"kind":"Not","args":{{"kind":"SameObject","args":{raw}}}}}"#));
        assert_eq!(
            filter(&same).expect("identity filter lowers"),
            Filter::Not(Box::new(Filter::SameObject(want)))
        );
    }
    // A second target index and the host of another form stay refused.
    for raw in [
        r#"{"kind":"AttachedTo","args":{"kind":"Target","args":{"slot":0,"index":1}}}"#,
        r#"{"kind":"AttachedTo","args":{"kind":"AttachedToCurrentOrLastKnown","args":{"kind":"Target","args":{"slot":0,"index":0}}}}"#,
    ] {
        assert!(obj_ref(&json(raw)).is_err(), "expected refusal for {raw}");
    }
}

/// The four pool cards that name a host as an object lower with it.
#[test]
fn release_host_object_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("attached_to_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for (id, needle) in [
        ("00317e4f-0228-469a-9789-fb6c39976860", "HostOfTarget(0)"),
        ("0b772ef2-b760-400b-8e5b-f4b98e6c935d", "HostOfTarget(0)"),
        ("fa360a9d-3cff-4833-9ce2-b2f53d26127f", "HostOfTarget(0)"),
        ("d14d9f44-9cff-4a11-be86-0cea5fe9b551", "HostOfSourceHost"),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
}
