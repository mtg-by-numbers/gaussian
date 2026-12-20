//! No pool card has a damage instruction whose source target is its own recipient
//! unless its text says "itself" (#4417; CR 608.2c, 120.3): the card the data once
//! read that way reads right from g0.22.4.

gx_alloc::install!();

use gx_front::json::Value;

/// Oracle id of the card whose recipient the data once read as the dealer (#4417).
const NAMED: &str = "6b4f1569-2025-46a8-89ba-79859208b04e";

fn kind(v: &Value) -> Option<&str> {
    v.get("kind").and_then(Value::str)
}

fn args(v: &Value) -> &Value {
    v.get("args").unwrap_or(v)
}

/// The slot and index of a `Target` node.
fn target(v: Option<&Value>) -> Option<(i64, i64)> {
    let v = v?;
    if kind(v) != Some("Target") {
        return None;
    }
    let a = args(v);
    Some((a.get("slot")?.int()?, a.get("index")?.int()?))
}

/// Whether `op` is a `DealDamage` whose recipient is its own source target.
fn hit_self(op: &Value) -> bool {
    if kind(op) != Some("DealDamage") {
        return false;
    }
    let a = args(op);
    let Some(src) = target(a.get("source")) else { return false };
    let Some(r) = a.get("recipients").filter(|r| kind(r) == Some("Objects")) else {
        return false;
    };
    let one = args(r);
    kind(one) == Some("One") && target(Some(args(one))) == Some(src)
}

/// Whether any node of `v` is a `DealDamage` that hits its own source target.
fn has_shape(v: &Value) -> bool {
    hit_self(v)
        || match v {
            Value::Arr(xs) => xs.iter().any(has_shape),
            Value::Obj(kv) => kv.iter().any(|(_, x)| has_shape(x)),
            _ => false,
        }
}

/// The real card no longer has the shape in the pinned data (g0.22.4), and
/// every pool card with the shape says "itself".
#[test]
fn pool_has_no_unlisted_self_damage() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("selfhit: SKIP: {}", gx_front::ogram::ABSENT);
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
    // From g0.22.4 the data reads the named card right.
    assert!(!seen.iter().any(|i| i == NAMED), "the data misreads {NAMED} again");
    let unlisted: Vec<_> = seen
        .iter()
        .filter(|i| text.get(*i).is_some_and(|t| !t.to_lowercase().contains("itself")))
        .collect();
    assert!(unlisted.is_empty(), "self-damage without \"itself\": {unlisted:?}");
}
