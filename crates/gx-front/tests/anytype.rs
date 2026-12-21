//! "Spend mana as though it were mana of any type" is read as any type for the
//! one card the data once read as any colour (#4509; CR 609.4b, 107.4c), and the
//! pool's `spend_as` readings are counted by kind so a new release that changes
//! one is seen.

gx_alloc::install!();

use gx_front::json::Value;

/// Oracle id of the card whose text says "any type" (#4509).
const NAMED: &str = "4f890d42-e4f1-4eed-aa6c-718865de8927";

/// The number of `spend_as` nodes under `v` that read `kind`.
fn count(v: &Value, kind: &str) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(|x| count(x, kind)).sum(),
        Value::Obj(kv) => kv
            .iter()
            .map(|(k, x)| usize::from(k == "spend_as" && x.str() == Some(kind)) + count(x, kind))
            .sum(),
        _ => 0,
    }
}

/// The pool's `spend_as` readings by kind; the named card reads any type.
#[test]
fn pool_counts_spend_as_by_kind() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("anytype: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let (mut colour, mut kind, mut named) = (0, 0, 0);
    rel.faces(|f, _| {
        let abs = f.card.get("abilities");
        let c = abs.map_or(0, |a| count(a, "AnyColor"));
        colour += c;
        kind += abs.map_or(0, |a| count(a, "AnyType"));
        named += usize::from(c > 0 && f.oracle_id == NAMED);
    })
    .expect("faces");
    // From g0.22.4 the data reads the named card as any type.
    assert_eq!(named, 0, "the data misreads the named card again");
    assert_eq!((colour, kind), (COLOUR, TYPE), "the pinned release's spend_as readings moved");
}

/// `spend_as` nodes of each kind in the pinned release's faces. The 12-19
/// snapshot rewords both faces of one card outside the pool
/// (`651a726b-2a2b-4a4e-bf80-72b3c6264687`) from any colour to any type, and
/// g0.25.0 reads them so: two nodes moved from `AnyColor` to `AnyType`.
const COLOUR: usize = 46;
const TYPE: usize = 45;
