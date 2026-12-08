//! `gx-front::fields`: the thread-local field ledger, report-only (dropped-field
//! check, part 1; #3536). Needs no card data.

gx_alloc::install!();

use gx_front::fields::{self, Credit};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, ObjSet};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_front::toggle;

const ONE: &str = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;

fn destroy(regeneration: &str) -> Value {
    let s =
        format!(r#"{{"kind":"Destroy","args":{{"objects":{ONE},"regeneration":{regeneration}}}}}"#);
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn a_member_never_read_is_unread() {
    let v = destroy("false");

    let (res, ledger) = fields::armed(&v, || ability::effect(&v));
    assert_eq!(
        res.expect("lowers"),
        Effect::DestroyNoRegen(ObjSet::One(ObjRef::Target(0)))
    );
    assert!(
        ledger.unread(&v).is_empty(),
        "expected every present member read, got {:?}",
        ledger.unread(&v)
    );

    // Planted-drop mutant: skipping `a.get("regeneration")` must surface it.
    let (res, ledger) = toggle::with(Some("destroy-drops-regeneration"), || {
        fields::armed(&v, || ability::effect(&v))
    });
    assert_eq!(
        res.expect("mutant lowers"),
        Effect::Destroy(ObjSet::One(ObjRef::Target(0)))
    );
    assert_eq!(ledger.unread(&v), vec!["args.regeneration"]);
}

#[test]
fn false_is_present() {
    for flag in ["true", "false"] {
        let v = destroy(flag);
        let (_res, ledger) = toggle::with(Some("destroy-drops-regeneration"), || {
            fields::armed(&v, || ability::effect(&v))
        });
        assert_eq!(
            ledger.unread(&v),
            vec!["args.regeneration"],
            "regeneration:{flag} must count as present"
        );
    }
}

#[test]
fn a_declined_attempt_credits_nothing() {
    let v = parse(br#"{"x":1,"y":2}"#).expect("parse");
    let ((), ledger) = fields::armed(&v, || {
        let _ = v.get("y");
        let declined: Option<()> = fields::attempt(|| {
            let _ = v.get("x");
            None
        });
        assert!(declined.is_none());
    });
    assert_eq!(ledger.unread(&v), vec!["x"]);
}

#[test]
fn an_accepted_attempt_keeps_its_reads() {
    let v = parse(br#"{"x":1,"y":2,"z":3}"#).expect("parse");
    let ((), ledger) = fields::armed(&v, || {
        let accepted = fields::attempt(|| {
            let _ = v.get("x");
            let inner: Option<()> = fields::attempt(|| {
                let _ = v.get("z");
                None
            });
            assert!(inner.is_none());
            Some(())
        });
        assert_eq!(accepted, Some(()));
        let _ = v.get("y");
    });
    assert_eq!(ledger.unread(&v), vec!["z"]);
}

#[test]
fn a_read_on_a_copy_credits_the_original() {
    let orig = parse(br#"{"kept":{"a":1,"b":2},"extra":false}"#).expect("parse");
    let copy = orig.clone();
    let ((), ledger) = fields::armed(&orig, || {
        let kept = copy.get("kept").expect("kept");
        let _ = kept.get("a");
        let _ = kept.get("b");
        let _ = orig.get("extra");
    });
    assert!(ledger.unread(&orig).is_empty());
    let orig_kept = orig.get("kept").expect("orig kept");
    assert_eq!(ledger.credit_of("kept", orig_kept), Some(Credit::ByCopy));
    assert_eq!(
        ledger.credit_of("a", orig_kept.get("a").expect("a")),
        Some(Credit::ByCopy)
    );
    assert_eq!(
        ledger.credit_of("extra", orig.get("extra").expect("extra")),
        Some(Credit::ByAddr)
    );

    // A modified clone must not credit the original member.
    let modified = parse(br#"{"kept":{"a":99,"b":2},"extra":false}"#).expect("parse");
    let ((), ledger) = fields::armed(&orig, || {
        let _ = orig.get("kept");
        let _ = orig.get("extra");
        let kept = modified.get("kept").expect("kept");
        let _ = kept.get("a");
        let _ = kept.get("b");
    });
    assert_eq!(ledger.unread(&orig), vec!["kept.a"]);
}

#[test]
fn a_reordered_copy_has_the_same_canonical_digest() {
    let orig = parse(br#"{"obj":{"a":1,"b":2}}"#).expect("parse");
    let reordered = parse(br#"{"obj":{"b":2,"a":1}}"#).expect("parse");
    let ((), ledger) = fields::armed(&orig, || {
        let obj = reordered.get("obj").expect("obj");
        let _ = obj.get("a");
        let _ = obj.get("b");
    });
    assert!(ledger.unread(&orig).is_empty());
}

#[test]
#[should_panic]
fn consume_needs_a_cite() {
    let v = parse(br#"{"x":1}"#).expect("parse");
    fields::consume(&v, "dropped without a rule or issue cite");
}

#[test]
fn consume_credits_subtree_and_records_site() {
    let v = parse(br#"{"drop":{"inner":[1,{"deep":true}]},"keep":1}"#).expect("parse");
    let ((), ledger) = fields::armed(&v, || {
        let _ = v.get("keep");
        for (k, x) in v.obj().expect("obj") {
            if k == "drop" {
                fields::consume(x, "CR 614.12 synthetic drop");
            }
        }
        // A consume inside a declined attempt must roll back.
        let _: Option<()> = fields::attempt(|| {
            fields::consume(&v, "#2146 rolled back");
            None
        });
    });
    assert!(ledger.unread(&v).is_empty());
    let sites = ledger.consume_sites();
    assert_eq!(sites.len(), 1);
    assert!(sites[0].file.ends_with("fields_ledger.rs"));
    assert_eq!(sites[0].why, "CR 614.12 synthetic drop");
    assert_eq!(sites[0].count, 1);
}

#[test]
fn obj_credits_nothing_until_read_is_called() {
    let v = parse(br#"{"a":1,"b":2}"#).expect("parse");
    let ((), ledger) = fields::armed(&v, || {
        for (k, x) in v.obj().expect("obj") {
            if k == "a" {
                fields::read(x);
            }
        }
    });
    assert_eq!(ledger.unread(&v), vec!["b"]);
}

#[test]
fn null_and_empty_containers_are_not_present() {
    let v = parse(br#"{"n":null,"a":[],"o":{},"z":0,"s":"","f":false}"#).expect("parse");
    let ((), ledger) = fields::armed(&v, || {});
    assert_eq!(ledger.unread(&v), vec!["z", "s", "f"]);
}

#[test]
fn unarmed_get_records_nothing() {
    let v = parse(br#"{"a":1,"b":2}"#).expect("parse");
    assert!(!fields::is_armed());
    assert_eq!(v.get("a").and_then(Value::int), Some(1));
    fields::read(v.get("b").expect("b"));
    assert!(!fields::is_armed());

    // Arming afterwards starts clean: prior unarmed reads did not credit anything.
    let ((), ledger) = fields::armed(&v, || {});
    assert_eq!(ledger.unread(&v), vec!["a", "b"]);
}
