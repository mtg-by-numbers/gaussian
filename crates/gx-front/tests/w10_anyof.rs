//! The anyof family's stub (`gx_front::lower::anyof`): its hook returns `None`, so a
//! trigger on any of several events (CR 603.2) refuses by its event kind as before.
//! The anyof family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, anyof};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn anyof_registers_no_kinds_yet() {
    assert!(anyof::KINDS.is_empty());
    assert_eq!(anyof::VERSION, "anyof/0");
}

#[test]
fn anyof_hook_is_a_stub() {
    let a = json(r#"{"kind":"Triggered","args":{"event":{"AnyOf":[]}}}"#);
    assert!(anyof::abilities(&a).is_none());
}

#[test]
fn anyof_site_keeps_todays_refusal() {
    let a = json(
        r#"{"kind":"Triggered","args":{"intervening_if":null,"limits":{},
            "event":{"AnyOf":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "EventSpec::AnyOf");
}

/// Every ability of every face that lowers today and uses none of this
/// family's kinds goes through `anyof::abilities` untouched (`None`), so the hook,
/// which runs first, never takes a face from today's lowering (review
/// #660 R9). Card data: the pinned release (skips, saying so, when absent).
#[test]
fn anyof_takes_nothing_that_lowers_today() {
    use gx_front::census::Schema;
    use gx_front::{lower, ogram};
    use std::collections::BTreeSet;
    let Some(dir) = ogram::default_dir() else {
        println!("w10_anyof: SKIP: {}", ogram::ABSENT);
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
            if kinds.iter().any(|k| anyof::KINDS.contains(&k.as_str())) {
                continue;
            }
            assert!(
                anyof::abilities(a).is_none(),
                "anyof takes an ability of {}",
                f.oracle_id
            );
            seen += 1;
        }
    })
    .expect("the faces decode");
    assert!(seen > 0, "no ability checked");
}
