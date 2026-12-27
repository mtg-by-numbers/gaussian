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
    for (name, want) in [("Riot", Choose::Riot), ("Unleash", Choose::Unleash)] {
        match granted(&mech(name, None)) {
            Ok(Ability::Enter(e)) => assert_eq!(e.choose, Some(want), "{name}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    let got = granted(&mech("ReadAhead", None));
    assert!(matches!(got, Ok(Ability::Keyword(gx_ir::keyword::Keyword::ReadAhead))), "{got:?}");
}

/// A static granted to the objects of `grant()` whose own subject is `affected`
/// and whose one change is `change`.
fn granted_static(affected: &str, change: &str) -> String {
    format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{affected},"changes":[{change}]}}}}"#
    )
}

const SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
const CANT_BE_BLOCKED: &str = r#"{"kind":"Rule","args":{"Prohibit":{"BeBlocked":{"kind":"Any"}}}}"#;

/// CR 613.1f, 113.10, 509.1b: a granted static that is only a rule about the
/// grantee ("this creature can't be blocked") stays a granted ability, one the
/// compile puts in layer 6 so a later loss of all abilities removes it (CR 613.7).
#[test]
fn a_granted_rule_about_the_grantee_is_a_change_of_the_granter() {
    let Ability::Static(s) =
        ability::ability(&grant(&granted_static(SELF, CANT_BE_BLOCKED))).expect("lowers")
    else {
        panic!("a static")
    };
    let [Change::GrantAbility(g)] = s.changes.as_slice() else {
        panic!("{:?}", s.changes)
    };
    let Ability::Static(g) = &**g else { panic!("{g:?}") };
    assert!(matches!(g.changes.as_slice(), [Change::Rule(_)]), "{:?}", g.changes);
}

/// The wrong lowering gives nothing (scenario mutant `GrantedSelfRuleDropped`).
#[test]
fn the_wrong_compile_toggle_drops_the_granted_rule() {
    gx_front::toggle::with(Some("granted-self-rule-dropped"), || {
        let Ability::Static(s) =
            ability::ability(&grant(&granted_static(SELF, CANT_BE_BLOCKED))).expect("lowers")
        else {
            panic!("a static")
        };
        assert!(
            matches!(s.changes.as_slice(), [Change::Pump { .. }]),
            "{:?}",
            s.changes
        );
    });
}

/// CR 113.10, 613.1f: a granted static of a layered change lowers to
/// `Change::GrantAbility(Ability::Static(..))`; an invalid static payload
/// (e.g., an object rule over a player subject) still refuses.
#[test]
fn a_granted_static_of_a_layered_change_lowers_and_invalid_subject_refuses() {
    let pump = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}}"#;
    let all_players = r#"{"Players":{"kind":"All"}}"#;
    let Ability::Static(s) = ability::ability(&grant(&granted_static(SELF, pump))).expect("lowers")
    else {
        panic!("a static")
    };
    assert!(
        matches!(s.changes.as_slice(), [Change::GrantAbility(a)] if matches!(**a, Ability::Static(_))),
        "{:?}",
        s.changes
    );
    assert!(ability::ability(&grant(&granted_static(all_players, CANT_BE_BLOCKED))).is_err());
}

/// CR 702.164a-b, 613.1f: a granted `toxic N` lowers to `Change::GrantKeyword(Keyword::Toxic(N))`,
/// bare or under a presentation; non-positive or non-constant toxic keeps `engine:mechanic Toxic`.
#[test]
fn granted_toxic_lowers_to_grant_keyword() {
    use gx_ir::keyword::Keyword;
    for n in [1i64, 2] {
        let payload = mech("Toxic", Some(n));
        let wrapped = format!(
            r#"{{"kind":"WithPresentation","args":{{"ability":{payload},"presentation":null}}}}"#
        );
        for p in [payload, wrapped] {
            let Ability::Static(s) = ability::ability(&grant(&p)).expect("lowers") else {
                panic!("a static")
            };
            assert_eq!(s.changes, [Change::GrantKeyword(Keyword::Toxic(n as u8))]);
        }
    }
    assert_eq!(
        ability::ability(&grant(&mech("Toxic", Some(0)))).unwrap_err(),
        "engine:mechanic Toxic"
    );
    gx_front::toggle::with(Some("granted-toxic-always-one"), || {
        let Ability::Static(s) = ability::ability(&grant(&mech("Toxic", Some(2)))).expect("lowers")
        else {
            panic!("a static")
        };
        assert_eq!(s.changes, [Change::GrantKeyword(Keyword::Toxic(1))]);
    });
}

/// CR 702.107a, 113.10b, 702.26a, 613.1f: a granted outlast is the
/// sorcery-speed activated ability; a granted phasing is a keyword grant; any other
/// unit-keyword mechanic (dethrone has no keyword bit; split second is not yet
/// read from a stack-scoped static) keeps a refusal by name.
#[test]
fn granted_outlast_and_phasing_lower() {
    use gx_ir::keyword::Keyword;
    let outlast = r#"{"kind":"Mechanic","args":{"amount":null,"cost":{"parts":[{"Mana":[{"Generic":2}]}]},"filter":null,"mechanic":"Outlast"}}"#;
    let Ability::Activated { limits, .. } = granted(outlast).expect("outlast lowers") else {
        panic!("an activated ability")
    };
    assert!(limits.sorcery, "outlast is sorcery speed");
    gx_front::toggle::with(Some("granted-outlast-any-speed"), || {
        let Ability::Activated { limits, .. } = granted(outlast).expect("lowers") else {
            panic!("an activated ability")
        };
        assert!(!limits.sorcery);
    });
    let Ability::Static(s) = ability::ability(&grant(&mech("Phasing", None))).expect("lowers")
    else {
        panic!("a static")
    };
    assert_eq!(s.changes, [Change::GrantKeyword(Keyword::Phasing)]);
    gx_front::toggle::with(Some("granted-phasing-is-haste"), || {
        let Ability::Static(s) = ability::ability(&grant(&mech("Phasing", None))).expect("lowers")
        else {
            panic!("a static")
        };
        assert_eq!(s.changes, [Change::GrantKeyword(Keyword::Haste)]);
    });
    for name in ["Dethrone", "SplitSecond"] {
        let got = granted(&mech(name, None));
        assert_eq!(got.err(), Some(format!("shape:granted {name}")), "{name}");
    }
}
