//! "As long as you've committed a crime this turn" and "if you descended this
//! turn" on a static ability lower to the controller's own tally of the turn
//! (`gx_front::lower::statics::cond`; CR 700.13, 700.11, 611.3a, 500.4), and the
//! three cards that stopped on it lower. Real cards by Oracle id.

gx_alloc::install!();

use gx_front::ir::arith::History;
use gx_front::ir::{ability::Ability, statics::StaticCond};
use gx_front::{census::Schema, json::parse, lower, ogram};

/// The condition a `Conditional` around a pump of the source lowers to, for the
/// player state `state` of the controller (negated when `negated`).
fn cond_of(state: &str, negated: bool) -> Result<StaticCond, String> {
    let inner = format!(
        r#"{{"kind":"PlayerState","args":{{"player":{{"kind":"AbilityController"}},"state":"{state}"}}}}"#
    );
    let c = if negated { format!(r#"{{"kind":"Not","args":{inner}}}"#) } else { inner };
    let then = r#"{"kind":"Static","args":{"kind":"Ordinary","affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},"changes":[{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}}]}}"#;
    let ab = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"Conditional","args":{{"condition":{c},"then":[{then}],"otherwise":[]}}}}}}}}"#
    );
    let v = parse(ab.as_bytes()).expect("json");
    match lower::ability::ability(&v)? {
        Ability::Static(s) => Ok(s.cond.expect("a condition")),
        other => panic!("expected a static, got {other:?}"),
    }
}

#[test]
fn a_crime_or_a_descent_is_a_tally_of_at_least_one() {
    let crimes = StaticCond::TurnHistory(History::Crimes, 1);
    assert_eq!(cond_of("CommittedCrime", false), Ok(crimes.clone()));
    assert_eq!(
        cond_of("Descended", false),
        Ok(StaticCond::TurnHistory(History::Descended, 1))
    );
    assert_eq!(cond_of("CommittedCrime", true), Ok(StaticCond::Not(Box::new(crimes))));
    // CR 725.1, 611.3a: the monarchy of the controller is a condition of its own.
    assert_eq!(cond_of("Monarch", false), Ok(StaticCond::YouAreMonarch));
    // A state with no reader is refused.
    assert!(cond_of("NoSuchState", false).is_err());
}

#[test]
fn the_three_crime_statics_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("turn_tally_static: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("pinned release");
    let schema = Schema::new(&rel.schema).expect("schema");
    let oids = [
        "2085642e-29be-4e13-81dc-1f2ff6c095eb",
        "852e3d89-64a0-4b32-be2b-b1d6cd7c2f64",
        "8b153452-b4f2-4310-99e2-c729f28be6b9",
    ];
    let mut seen = [false; 3];
    rel.faces(|f, _| {
        let Some(pos) = oids.iter().position(|&id| id == f.oracle_id) else {
            return;
        };
        if f.layout != "normal" || seen[pos] {
            return;
        }
        seen[pos] = true;
        let l = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        assert!(
            l.card.abilities.iter().any(|a| matches!(a, Ability::Static(s)
                if s.cond == Some(StaticCond::TurnHistory(History::Crimes, 1)))),
            "{}: no crime static",
            f.oracle_id
        );
    })
    .expect("faces decode");
    assert!(seen.iter().all(|&s| s), "seen: {seen:?}");
}
