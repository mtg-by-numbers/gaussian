//! "May attack as though it had no defender" and "assigns combat damage by its
//! toughness" lower to `Rule::IgnoreDefender` and `Rule::ToughnessDamage`
//! (CR 702.3b, 510.1c, 609.4). Invented shapes, and real cards when the
//! release is linked.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::filter::Filter;
use gx_front::ir::rule::{AttackBar, Rule};
use gx_front::json::{Value, parse};
use gx_front::lower::rule::change;
use gx_front::lower;
use gx_front::ogram::{self, Release};

fn rule(body: &str) -> Value {
    parse(format!(r#"{{"kind":"Rule","args":{body}}}"#).as_bytes()).expect("sample JSON parses")
}

fn lowered(body: &str) -> Result<Change, String> {
    change(&rule(body)).expect("a Rule change")
}

#[test]
fn the_exact_shapes_lower() {
    assert_eq!(
        lowered(r#"{"AttackException":{"defenders":"Any","ignore":"Defender"}}"#),
        Ok(Change::Rule(Box::new(Rule::IgnoreDefender)))
    );
    // CR 302.6, 609.4: "as though it had haste" is another bar to pass over.
    assert_eq!(
        lowered(r#"{"AttackException":{"defenders":"Any","ignore":"SummoningSickness"}}"#),
        Ok(Change::Rule(Box::new(Rule::AttackDespite {
            despite: AttackBar::Sickness,
            whom: Filter::Any,
            walkers: true,
        })))
    );
    assert_eq!(
        lowered(r#"{"CombatDamage":"UseToughness"}"#),
        Ok(Change::Rule(Box::new(Rule::ToughnessDamage)))
    );
    assert_eq!(
        lowered(r#"{"CombatDamage":"NoAssignment"}"#),
        Ok(Change::Rule(Box::new(Rule::NoCombatDamage)))
    );
}

#[test]
fn another_shape_keeps_its_refusal() {
    for body in [
        r#"{"AttackException":{"defenders":"Any","ignore":"SummoningSickness","extra":1}}"#,
        r#"{"AttackException":{"defenders":{"Players":"Any"},"ignore":"Defender"}}"#,
        r#"{"AttackException":{"defenders":"Any","ignore":"Defender","extra":1}}"#,
    ] {
        assert!(lowered(body).is_err(), "{body}");
    }
    assert_eq!(
        lowered(r#"{"CombatDamage":"AsUnblocked"}"#),
        Err("RuleChange::CombatDamage".to_owned()),
    );
}

/// A card of the issue per rule: the toughness one and the defender one.
const CARDS: [(&str, &str); 2] = [
    ("a46d96d9-8e59-4777-8208-7730b9e33240", "ToughnessDamage"),
    ("33117d34-ea70-4566-92a3-5dec9bfe529a", "IgnoreDefender"),
];

#[test]
fn real_cards_lower_with_the_rule() {
    let Some(dir) = ogram::default_dir() else {
        println!("defender_toughness: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("census");
    for (id, name) in CARDS {
        let c = all
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers"));
        let text = format!("{:?}", c.card.abilities);
        assert!(text.contains(name), "{id} holds {name}");
    }
}
