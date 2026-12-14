//! `Change::GrantAbility` of a keyword mechanic that is a triggered ability
//! (CR 113.10, 613.1f, 113.10b): "<objects> have persist" lowers to the
//! mechanic's trigger (its source is the grantee). The mechanics whose granted
//! form is proved lower; any other trigger mechanic refuses by name
//! (`shape:granted <mechanic>`), and a non-trigger mechanic keeps the change's
//! name. Invented JSON only (no card text, no card names).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::change::Change;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

/// A mechanic node named `name` with the optional `amount` (a constant).
fn mech(name: &str, amount: Option<i64>) -> String {
    let n = amount.map_or("null".to_owned(), |n| {
        format!(r#"{{"kind":"Constant","args":{n}}}"#)
    });
    format!(
        r#"{{"kind":"Mechanic","args":{{"amount":{n},"cost":null,"filter":null,"mechanic":"{name}"}}}}"#
    )
}

/// One plain static over the card's own source that grants `payload`.
fn grant(payload: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary",
        "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
        "changes":[{{"kind":"GrantAbility","args":{payload}}}]}}}}"#
    ))
}

fn granted(payload: &str) -> Result<Ability, String> {
    match ability::ability(&grant(payload))? {
        Ability::Static(s) => match s.changes.as_slice() {
            [Change::GrantAbility(a)] => Ok((**a).clone()),
            other => panic!("expected one grant, got {other:?}"),
        },
        other => panic!("expected a static, got {other:?}"),
    }
}

/// CR 702.79a, 702.93a, 702.100a, 702.135a, 702.91a: each proved
/// trigger mechanic lowers to a granted trigger, bare or under a presentation.
#[test]
fn a_proved_trigger_mechanic_lowers_to_a_granted_trigger() {
    for (name, n) in [
        ("Persist", None),
        ("Undying", None),
        ("Evolve", None),
        ("Afterlife", Some(1)),
        ("BattleCry", None),
    ] {
        let got = granted(&mech(name, n)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(matches!(got, Ability::Triggered { .. }), "{name}: {got:?}");
        let wrapped = format!(
            r#"{{"kind":"WithPresentation","args":{{"ability":{},"presentation":null}}}}"#,
            mech(name, n)
        );
        let got = granted(&wrapped).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(matches!(got, Ability::Triggered { .. }), "{name}: {got:?}");
    }
}

/// A trigger mechanic with no proof of its granted form refuses by name.
#[test]
fn an_unproved_trigger_mechanic_refuses_by_name() {
    for (name, n) in [("LivingWeapon", None), ("Soulshift", Some(2))] {
        assert_eq!(
            granted(&mech(name, n)).expect_err("refused"),
            format!("shape:granted {name}")
        );
    }
}

/// Bushido lowers to two triggers (`bushido::abilities`), not one: it keeps
/// its own refusal here.
#[test]
fn bushido_keeps_its_own_refusal() {
    assert_eq!(
        granted(&mech("Bushido", Some(1))).expect_err("refused"),
        "engine:mechanic Bushido"
    );
}

/// A mechanic that is not a trigger keeps the change's name.
#[test]
fn a_mechanic_that_is_not_a_trigger_keeps_the_refusal() {
    assert_eq!(
        granted(&mech("Convoke", None)).expect_err("refused"),
        "Change::GrantAbility"
    );
}

/// CR 702.116a, 113.10, 613.1f: myriad lowers to the bare keyword (its trigger
/// is built by the compile for each holder), so a grant of it is a granted
/// keyword ability, bare or under a presentation.
#[test]
fn granted_myriad_lowers_to_the_keyword_ability() {
    use gx_ir::keyword::Keyword;
    let got = granted(&mech("Myriad", None)).unwrap_or_else(|e| panic!("myriad: {e}"));
    assert!(matches!(got, Ability::Keyword(Keyword::Myriad)), "{got:?}");
    let wrapped = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{},"presentation":null}}}}"#,
        mech("Myriad", None)
    );
    let got = granted(&wrapped).unwrap_or_else(|e| panic!("myriad: {e}"));
    assert!(matches!(got, Ability::Keyword(Keyword::Myriad)), "{got:?}");
}

/// CR 614.1c, 702.136a, 702.155a: a granted "as it enters" choice
/// lowers to the entry (or keyword) the mechanic prints.
#[test]
fn a_granted_entry_choice_lowers_to_its_entry() {
    use gx_ir::enter::Choose;
    for (name, want) in [("Riot", Choose::Riot)] {
        match granted(&mech(name, None)) {
            Ok(Ability::Enter(e)) => assert_eq!(e.choose, Some(want), "{name}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    let got = granted(&mech("ReadAhead", None));
    assert!(matches!(got, Ok(Ability::Keyword(gx_ir::keyword::Keyword::ReadAhead))), "{got:?}");
}

/// CR 702.98a: unleash's second ability, the bar on blocking, is not granted
/// yet, so a granted unleash refuses by its name rather than lower half of it.
#[test]
fn a_granted_unleash_is_refused_by_name() {
    let got = granted(&mech("Unleash", None));
    assert!(matches!(&got, Err(e) if e == "shape:granted Unleash"), "{got:?}");
}
