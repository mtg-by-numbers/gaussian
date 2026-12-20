//! `Change::GrantAbility` (CR 613.1f, 113.10): a plain static that gives its
//! objects an activated or a triggered ability lowers to the granted ability;
//! every other payload keeps its refusal by the change's name.
//! Invented JSON only (no card text, no card names).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::change::Change;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

/// "Gain 1 life": the smallest body an ability can carry.
const BODY: &str = r#"{"instructions":[{"args":{"operation":{"args":{
    "amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},
    "kind":"GainLife"},"result":4294967295},"kind":"Effect"}]}"#;

/// A "{T}: gain 1 life" activated ability.
fn activated() -> String {
    format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{BODY},
        "cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,
        "modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}}}}"#
    )
}

/// A "whenever this creature attacks, gain 1 life" triggered ability.
fn triggered() -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
        "announcement":{{"modes":null,"targets":[]}},"body":{BODY},
        "event":{{"Object":{{"event":"Attacks","objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}}}}}}"#
    )
}

/// One plain static over the card's own source whose one change grants `payload`.
fn grant(payload: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary",
        "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
        "changes":[{{"kind":"GrantAbility","args":{payload}}}]}}}}"#
    ))
}

fn granted(v: &Value) -> Result<Ability, String> {
    match ability::ability(v)? {
        Ability::Static(s) => match s.changes.as_slice() {
            [Change::GrantAbility(a)] => Ok((**a).clone()),
            other => panic!("expected one grant, got {other:?}"),
        },
        other => panic!("expected a static, got {other:?}"),
    }
}

/// CR 613.1f, 113.10: a granted activated ability is the lowered ability.
#[test]
fn a_granted_activated_ability_lowers() {
    let got = granted(&grant(&activated())).expect("the grant lowers");
    assert!(matches!(got, Ability::Activated { .. }), "{got:?}");
}

/// CR 613.1f, 113.10, 603.1: a granted triggered ability is the lowered ability.
#[test]
fn a_granted_triggered_ability_lowers() {
    let got = granted(&grant(&triggered())).expect("the grant lowers");
    assert!(matches!(got, Ability::Triggered { .. }), "{got:?}");
}

/// CR 207.2c, 603.1, 613.1f: an ability-word presentation wrapper on a granted
/// triggered (or activated) ability has no rules meaning and unwraps to the
/// bare ability.
#[test]
fn a_granted_labelled_ability_lowers() {
    let wrapped = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{},"label":"Landfall","reminder":false}}}}"#,
        triggered()
    );
    let got = granted(&grant(&wrapped)).expect("labelled trigger lowers");
    assert_eq!(got, granted(&grant(&triggered())).expect("bare trigger"));

    let nested = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{wrapped},"label":null,"reminder":true}}}}"#
    );
    assert_eq!(
        granted(&grant(&nested)).expect("nested presentation lowers"),
        got
    );

    let act_wrapped = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{},"label":"Channel","reminder":false}}}}"#,
        activated()
    );
    assert_eq!(
        granted(&grant(&act_wrapped)).expect("labelled activated lowers"),
        granted(&grant(&activated())).expect("bare activated")
    );

    // Wrong lowering (scenario mutant): keeping the presentation wrapper gives
    // no ability (+0/+0), while a bare granted trigger is unaffected.
    gx_front::toggle::with(Some("granted-presentation-kept"), || {
        let Ability::Static(s) = ability::ability(&grant(&wrapped)).expect("mutant lowers") else {
            panic!("a static")
        };
        assert!(
            matches!(s.changes.as_slice(), [Change::Pump { .. }]),
            "{:?}",
            s.changes
        );
        let bare = granted(&grant(&triggered())).expect("bare trigger unaffected");
        assert!(matches!(bare, Ability::Triggered { .. }), "{bare:?}");
    });
}

/// Any other payload (a mechanic here) refuses by the change's name.
#[test]
fn another_payload_keeps_the_refusal() {
    let mech = r#"{"kind":"Mechanic","args":{"amount":null,"cost":null,"filter":null,"mechanic":"Convoke"}}"#;
    assert_eq!(
        granted(&grant(mech)).expect_err("refused"),
        "Change::GrantAbility"
    );
}

/// A granted ability whose own body does not lower refuses with its own reason.
#[test]
fn an_unlowerable_body_refuses_with_its_own_reason() {
    let bad = activated().replace("GainLife", "NoSuchOperation");
    let e = granted(&grant(&bad)).expect_err("refused");
    assert_ne!(e, "Change::GrantAbility", "{e}");
}

/// A "gain life equal to the number of permanents named N" body.
fn named_body(name: &str) -> String {
    format!(
        r#"{{"instructions":[{{"args":{{"operation":{{"args":{{"amount":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"Name","args":"{name}"}}}}}}}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}]}}"#
    )
}

/// CR 201.4, 201.5, 113.2c: a name inside an ability granted to another object
/// is the card named, a literal `Named` filter; the card's own ability naming
/// itself is a self-name test. Red before the fix: the grant lowered to
/// `SharesNameWith(Source)`, which counts the grantee.
#[test]
fn a_name_in_a_granted_ability_stays_the_card_named() {
    use gx_front::lower::meld::hold_name;
    let _face = hold_name("Stand In");
    let payload = activated().replace(BODY, &named_body("Stand In"));
    let got = format!("{:?}", granted(&grant(&payload)).expect("the grant lowers"));
    assert!(got.contains("Named(\"Stand In\")"), "{got}");
    assert!(!got.contains("SharesNameWith"), "{got}");

    // The card's own (ungranted) ability naming itself keeps the self-name test.
    let own = json(&activated().replace(BODY, &named_body("Stand In")));
    let own = format!("{:?}", ability::ability(&own).expect("lowers"));
    assert!(own.contains("SharesNameWith"), "{own}");
}
