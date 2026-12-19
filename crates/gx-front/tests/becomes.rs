//! "Becomes a <creature type>" is read as a set for the three cards the data once
//! read as an add (#4009; CR 205.1a, 613.1d). The pool check lists every other card
//! with a one-type add whose text says "becomes a" and not "in addition" for a
//! person to read.

gx_alloc::install!();

use gx_front::json::Value;

/// Oracle ids the data once read as adding the creature type they set (#4009).
const NAMED: &[&str] = &[
    "fb7070ab-c234-4d54-8cdc-caf106bf24a6",
    "6ad1d8d0-06c0-4804-af5f-60ffb358f371",
    "045bf1fd-f375-47a0-9983-7e2ebfed7854",
];

/// Whether `v` is a `Subtypes` node that adds a list.
fn is_add(v: &Value) -> bool {
    v.get("kind").and_then(Value::str) == Some("Subtypes")
        && v.get("args").and_then(|a| a.get("Add")).and_then(Value::arr).is_some()
}

/// Whether any node of `v` is a `Subtypes` add.
fn has_shape(v: &Value) -> bool {
    is_add(v)
        || match v {
            Value::Arr(xs) => xs.iter().any(has_shape),
            Value::Obj(kv) => kv.iter().any(|(_, x)| has_shape(x)),
            _ => false,
        }
}

/// The three real cards have no add in the pinned data (g0.22.4 reads them as
/// sets). Every other pool card with a one-type
/// add whose text says "becomes a" and not "in addition" is printed, with the
/// count, for a person to read (`--nocapture`).
#[test]
fn pool_lists_every_single_add() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("becomes: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let text = rel.rules_text_shared().expect("rules text");
    let mut seen = Vec::new();
    rel.faces(|f, _| {
        if f.card.get("abilities").is_some_and(has_shape) {
            seen.push(f.oracle_id.clone());
        }
    })
    .expect("faces");
    // From g0.22.4 the data reads each named card as a set.
    for id in NAMED {
        assert!(!seen.iter().any(|i| i == id), "the data misreads {id} again");
    }
    let mut listed: Vec<_> = seen
        .iter()
        .filter(|i| !NAMED.contains(&i.as_str()))
        .filter(|i| {
            text.get(*i).is_some_and(|t| {
                let t = t.to_lowercase();
                (t.contains("becomes a ") || t.contains("becomes an ")) && !t.contains("in addition")
            })
        })
        .collect();
    listed.sort();
    listed.dedup();
    println!("becomes: {} pool cards to read: {listed:?}", listed.len());
}
