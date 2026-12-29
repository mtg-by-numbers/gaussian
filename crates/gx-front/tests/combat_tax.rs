//! The rule family's combat costs (`gx_front::lower::rule`, CR 508.1g-508.1h,
//! 509.1d): a `CombatCost` the declaring player pays lowers to the one
//! `Rule::DeclareCost`: what it is for (an attack on anyone, the seat, its
//! planeswalkers or both; a block; being blocked) and what is paid, a counted
//! number too. Everything else refuses by shape.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::arith::Expr;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::filter::{CardType, Filter, ObjRef};
use gx_front::ir::rule::{Attacked, Declared, Rule};
use gx_front::ir::value::Value;
use gx_front::json;
use gx_front::lower::rule;

fn change(text: &str) -> Option<Result<Change, String>> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    rule::change(&v)
}

fn rule_of(args: &str) -> Rule {
    match change(&format!(r#"{{"kind":"Rule","args":{args}}}"#)) {
        Some(Ok(Change::Rule(r))) => *r,
        other => panic!("not a rule change: {other:?}"),
    }
}

fn refused(args: &str) -> String {
    change(&format!(r#"{{"kind":"Rule","args":{args}}}"#))
        .expect("asked")
        .expect_err("refused")
}

/// The release's shape of the 004 enchantment: a tax of {2} on attacking the
/// source's controller (CR 508.1g).
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

fn cost(part: &str) -> String {
    format!(
        r#"{{"action":{part},"cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},"payer":{{"kind":"DeclaringPlayer"}}}}"#
    )
}

/// The one rule of the action `part` and the cost {2}.
fn declares(part: &str) -> Declared {
    let args = format!(r#"{{"CombatCost":{}}}"#, cost(part));
    let Rule::DeclareCost { act, cost } = rule_of(&args) else {
        panic!("not a cost of a declaration");
    };
    let two = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    assert_eq!(cost.parts, vec![CostPart::Mana(two)]);
    act
}

/// CR 508.1h: whom the cost is about is part of the rule: anyone, the seat alone, the seat and the planeswalkers it
/// controls, or those alone.
#[test]
fn an_attack_cost_says_whom_it_is_about() {
    let walkers = format!(
        r#"{{"Attack":{{"Objects":{{"kind":"AllOf","args":[{{"args":"Planeswalker","kind":"CardType"}},{{"args":{YOU},"kind":"ControlledBy"}}]}}}}}}"#
    );
    let table = [
        (r#"{"Attack":"Any"}"#.to_owned(), None),
        (
            format!(r#"{{"Attack":{{"Players":{YOU}}}}}"#),
            Some(Attacked::Player),
        ),
        (
            format!(r#"{{"Attack":{{"PlayersAndPlaneswalkers":{YOU}}}}}"#),
            Some(Attacked::PlayerOrPlaneswalkers),
        ),
        (walkers, Some(Attacked::Planeswalkers)),
    ];
    for (action, whom) in table {
        assert_eq!(declares(&action), Declared::Attack(whom), "{action}");
    }
}

/// CR 509.1d: a block costs for any attacker or for those of a quality, and being blocked costs too.
#[test]
fn a_block_cost_says_which_attackers_it_is_for() {
    assert_eq!(
        declares(r#"{"Block":{"kind":"Any"}}"#),
        Declared::Block(Filter::Any)
    );
    assert_eq!(
        declares(r#"{"Block":{"args":"Artifact","kind":"CardType"}}"#),
        Declared::Block(Filter::Type(CardType::Artifact))
    );
    assert_eq!(
        declares(r#"{"BeBlocked":{"kind":"Any"}}"#),
        Declared::BeBlocked
    );
}

/// "{1} for each +1/+1 counter on it" counts on the source, "{X}, where X is the number of counters on that creature"
/// on the creature that is declared (CR 508.1h).
#[test]
fn a_counted_cost_says_whose_number_it_is() {
    let of = |object: &str, kind: &str| {
        let n = format!(
            r#"{{"args":{{"information":"CurrentOrLastKnown","kind":{kind},"recipients":{{"args":{{"args":{{"kind":"{object}"}},"kind":"One"}},"kind":"Objects"}}}},"kind":"CountCounters"}}"#
        );
        let args = format!(
            r#"{{"CombatCost":{{"action":{{"Attack":"Any"}},"cost":{{"parts":[{{"Repeated":{{"part":{{"Mana":[{{"Generic":1}}]}},"times":{n}}}}}]}},"payer":{{"kind":"DeclaringPlayer"}}}}}}"#
        );
        match rule_of(&args) {
            Rule::DeclareCost {
                act: Declared::Attack(None),
                cost: Cost { parts },
            } => parts,
            other => panic!("not an attack cost: {other:?}"),
        }
    };
    let counted = |parts: Vec<CostPart>| match &parts[..] {
        [CostPart::ManaCounted { mana, x: Value::Expr(e) }] => {
            assert_eq!(mana.x, 1);
            match **e {
                Expr::CountersOn(kind, on) => (kind.is_some(), on),
                ref other => panic!("not counters: {other:?}"),
            }
        }
        other => panic!("not a counted cost: {other:?}"),
    };
    let own = counted(of("Source", r#"{"PowerToughness":[1,1]}"#));
    assert_eq!(own, (true, ObjRef::Source));
    let theirs = counted(of("Affected", "null"));
    assert!(matches!(theirs, (false, ObjRef::Bound(_))), "{theirs:?}");
}

/// Another payer, another cost, another action and another player set refuse
/// by shape; a key this family does not read refuses rather than drop.
#[test]
fn the_rest_refuses_by_shape() {
    let attack = format!(r#"{{"Attack":{{"Players":{YOU}}}}}"#);
    let body = |action: &str, cost: &str, payer: &str| {
        format!(r#"{{"CombatCost":{{"action":{action},"cost":{cost},"payer":{payer}}}}}"#)
    };
    let mana = r#"{"parts":[{"Mana":[{"Generic":2}]}]}"#;
    assert_eq!(
        refused(&body(&attack, mana, r#"{"kind":"Controller"}"#)),
        "shape:combat payer"
    );
    assert_eq!(
        refused(&body(
            &attack,
            r#"{"parts":[{"NoSuchPart":{"args":2,"kind":"Constant"}}]}"#,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat cost"
    );
    assert_eq!(
        refused(&body(
            &attack,
            r#"{"parts":[]}"#,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat cost"
    );
    assert_eq!(
        refused(&body(
            r#"{"Attack":{"Objects":{"args":"Creature","kind":"CardType"}}}"#,
            mana,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat action"
    );
    assert_eq!(
        refused(&body(
            r#"{"Attack":{"Players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}}}"#,
            mana,
            r#"{"kind":"DeclaringPlayer"}"#
        )),
        "shape:combat players"
    );
    assert_eq!(
        refused(&format!(
            r#"{{"CombatCost":{{"action":{attack},"cost":{mana},"payer":{{"kind":"DeclaringPlayer"}},"unless":{{"kind":"Source"}}}}}}"#
        )),
        "shape:combat key"
    );
}
