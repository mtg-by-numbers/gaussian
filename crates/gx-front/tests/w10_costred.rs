//! The costred family's stub (`gx_front::lower::costred`): its hook runs first on every
//! `Static` and returns `None`, so every static ability lowers or refuses through the
//! static lowering as before (CR 601.2f, 604.1). The costred family edits this file
//! alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, costred, statics};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn costred_registers_no_kinds_yet() {
    assert!(costred::KINDS.is_empty());
    assert_eq!(costred::VERSION, "costred/0");
}

#[test]
fn costred_hook_is_a_stub() {
    assert!(costred::ability(&json(r#"{"changes":[]}"#)).is_none());
}

#[test]
fn costred_site_keeps_the_static_path() {
    let x = r#"{"changes":[{"PlayerRule":{"SpellCost":{}}}]}"#;
    let a = json(&format!(r#"{{"kind":"Static","args":{x}}}"#));
    assert_eq!(
        refusal(ability::ability(&a)),
        refusal(statics::ability(&json(x)))
    );
}

/// Every static ability of every face that lowers today and uses none of this
/// family's kinds goes through `costred::ability` untouched (`None`), so the hook,
/// which runs first, never takes a face from today's lowering (review
/// #660 R9). Card data: the pinned release (skips, saying so, when absent).
#[test]
fn costred_takes_nothing_that_lowers_today() {
    use gx_front::census::Schema;
    use gx_front::{lower, ogram};
    use std::collections::BTreeSet;
    let Some(dir) = ogram::default_dir() else {
        println!("w10_costred: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("the schema's types");
    let lowers: BTreeSet<String> = lower::cached(&rel)
        .expect("the faces decode")
        .into_iter()
        .map(|l| l.oracle_id)
        .collect();
    let mut seen = 0usize;
    rel.faces(|f, _| {
        if !f.pool || !lowers.contains(&f.oracle_id) {
            return;
        }
        for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
            let mut kinds = BTreeSet::new();
            schema.ability(a, &mut kinds);
            if kinds.iter().any(|k| costred::KINDS.contains(&k.as_str())) {
                continue;
            }
            let mut x = a;
            while x.get("kind").and_then(Value::str) == Some("WithPresentation") {
                x = x
                    .get("args")
                    .and_then(|v| v.get("ability"))
                    .unwrap_or(&Value::Null);
            }
            if x.get("kind").and_then(Value::str) != Some("Static") {
                continue;
            }
            let args = x.get("args").unwrap_or(&Value::Null);
            assert!(
                costred::ability(args).is_none(),
                "costred takes a static of {}",
                f.oracle_id
            );
            seen += 1;
        }
    })
    .expect("the faces decode");
    assert!(seen > 0, "no static ability checked");
}
