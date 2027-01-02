//! The M1L-22 sweep through `lower::judge` (the census path), on the
//! release's own JSON for each Oracle id named beside it: "can't be blocked by
//! more than one creature" for the creatures you control with power 4 or
//! greater (78cb1f05, CR 509.1b), "Clues you control have exalted"
//! (84275aab, CR 702.83a, 613.1f) and "if it had counters on it" for a
//! permanent that left the battlefield (2579e9e0, CR 603.10a, 603.4).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;

/// 78cb1f05: each creature you control with power 4 or greater can't be
/// blocked by more than one creature.
const BIG: &str = r#"{"abilities":[{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"property":"Power","test":{"args":{"comparison":"GreaterOrEqual","value":{"args":4,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"CombatGroup":{"amount":{"args":1,"kind":"Constant"},"comparison":"LessOrEqual","others_only":false,"participants":{"kind":"Any"},"role":"BlockedAttacker"}},"kind":"Rule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Green"}],"power_toughness":[6,5],"subtypes":["Troll"],"supertypes":[]}}"#;

/// 84275aab: Clues you control have exalted.
const CLUES: &str = r#"{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"action":{"Investigate":{"times":null}},"actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":"Battlefield","objects":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Token"},"kind":"Not"}],"kind":"AllOf"},"to":"Graveyard"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},{"args":{"ability":{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Clue","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"args":{"amount":null,"cost":null,"filter":null,"mechanic":"Exalted"},"kind":"Mechanic"},"kind":"GrantAbility"}],"kind":"Ordinary"},"kind":"Static"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"White"},{"Color":"White"}],"power_toughness":[2,5],"subtypes":["Angel","Detective"],"supertypes":[]}}"#;

/// 2579e9e0: whenever another permanent you control leaves the battlefield,
/// if it had counters on it, investigate.
const COUNTERS: &str = r#"{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"},{"args":{"ability":{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"action":{"Investigate":{"times":null}},"actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}]},"event":{"Object":{"event":"LeavesBattlefield","objects":{"args":[{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}],"kind":"AllOf"}}},"intervening_if":{"args":{"filter":{"args":{"comparison":"Greater","kind":null,"value":{"args":0,"kind":"Constant"}},"kind":"Counters"},"object":{"kind":"EventSubject"}},"kind":"ObjectMatches"},"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"White"}],"power_toughness":[2,3],"subtypes":["Angel","Advisor"],"supertypes":[]}}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("sweep_m1l_22: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The one static of a lowered face.
fn changes(card: &str) -> Option<Vec<Change>> {
    let l = judge(card)?.expect("the face lowers through the census");
    let statics: Vec<_> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s.changes.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(statics.len(), 1, "{:?}", l.card.abilities);
    Some(statics[0].clone())
}

/// CR 509.1b: "can't be blocked by more than one creature" is a maximum of
/// one blocker, not a rule bit.
#[test]
fn at_most_one_blocker_lowers_to_a_maximum() {
    let Some(c) = changes(BIG) else { return };
    assert_eq!(c, vec![Change::Rule(Box::new(Rule::MaxBlockers(1)))]);
}

/// CR 509.1b: "at most two" keeps its own number.
#[test]
fn the_maximum_is_the_printed_number() {
    let two = BIG.replace(
        r#""args":1,"kind":"Constant""#,
        r#""args":2,"kind":"Constant""#,
    );
    let Some(c) = changes(&two) else { return };
    assert_eq!(c, vec![Change::Rule(Box::new(Rule::MaxBlockers(2)))]);
}

/// CR 509.1b, 702.111a: "can't be blocked except by N or more creatures" lowers
/// to a minimum of N blockers for both `Any` and `CardType(Creature)`
/// participants (`n >= 2`).
#[test]
fn at_least_three_blockers_lowers_to_a_minimum() {
    let min3_any = BIG.replace("LessOrEqual", "GreaterOrEqual").replace(
        r#""args":1,"kind":"Constant""#,
        r#""args":3,"kind":"Constant""#,
    );
    let min3_cre = min3_any.replace(
        r#""participants":{"kind":"Any"}"#,
        r#""participants":{"args":"Creature","kind":"CardType"}"#,
    );
    for card in [min3_any, min3_cre] {
        let Some(c) = changes(&card) else { return };
        assert_eq!(c, vec![Change::Rule(Box::new(Rule::MinBlockers(3)))]);
    }
}

/// CR 509.1b: another comparison, amount or participant set is another rule
/// and refuses.
#[test]
fn other_blocker_limits_refuse() {
    let zero = BIG.replace(
        r#""args":1,"kind":"Constant""#,
        r#""args":0,"kind":"Constant""#,
    );
    let least = BIG.replace("LessOrEqual", "GreaterOrEqual");
    let others = BIG.replace(r#""others_only":false"#, r#""others_only":true"#);
    let creatures = BIG.replace(
        r#""participants":{"kind":"Any"}"#,
        r#""participants":{"kind":"Source"}"#,
    );
    for (what, card) in [
        ("zero", zero),
        ("least", least),
        ("others", others),
        ("participants", creatures),
    ] {
        let Some(r) = judge(&card) else { return };
        assert!(r.is_err(), "{what} lowered");
    }
}

/// `BIG` with the group of `amount`, `comparison` and `role`.
fn group(amount: &str, comparison: &str, others: bool, role: &str) -> String {
    BIG.replace(
        r#""args":1,"kind":"Constant""#,
        &format!(r#""args":{amount},"kind":"Constant""#),
    )
    .replace("LessOrEqual", comparison)
    .replace(
        r#""others_only":false"#,
        &format!(r#""others_only":{others}"#),
    )
    .replace("BlockedAttacker", role)
}

/// CR 506.5, 508.1c, 509.1b: how many others must or may be declared with a creature. A group that
/// is not of the others only counts the creature itself.
#[test]
fn a_group_of_attackers_or_blockers_is_how_many_others() {
    for (amount, comparison, others, role, want) in [
        ("1", "Greater", false, "Attacker", (false, 1, None)),
        ("1", "GreaterOrEqual", true, "Blocker", (true, 1, None)),
        ("2", "GreaterOrEqual", true, "Attacker", (false, 2, None)),
        ("1", "Equal", false, "Attacker", (false, 0, Some(0))),
        ("1", "LessOrEqual", false, "Blocker", (true, 0, Some(0))),
        ("2", "LessOrEqual", false, "Attacker", (false, 0, Some(1))),
    ] {
        let Some(c) = changes(&group(amount, comparison, others, role)) else {
            return;
        };
        let (blocks, least, most) = want;
        let rule = Rule::Company {
            blocks,
            least,
            most,
            others: gx_ir::filter::Filter::Any,
        };
        assert_eq!(c, [Change::Rule(Box::new(rule))], "{amount} {comparison} {role}");
    }
}

/// A limit of three, a limit of none, "at least one" of a group that counts the creature itself and
/// "exactly two" are other rules and refuse.
#[test]
fn another_group_of_attackers_refuses() {
    for (amount, comparison) in [
        ("3", "LessOrEqual"),
        ("0", "LessOrEqual"),
        ("1", "GreaterOrEqual"),
        ("2", "Equal"),
    ] {
        let Some(r) = judge(&group(amount, comparison, false, "Attacker")) else {
            return;
        };
        assert!(r.is_err(), "{amount} {comparison} lowered");
    }
}

/// CR 702.83a, 613.1f: a granted exalted is a layer 6 keyword.
#[test]
fn granted_exalted_lowers_to_the_keyword() {
    let Some(l) = judge(CLUES) else { return };
    let l = l.expect("the whole face lowers");
    let grants: Vec<_> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s.changes.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(grants, vec![vec![Change::GrantKeyword(Keyword::Exalted)]]);
}

/// CR 702.83a: a granted mechanic with a cost, an amount or a filter is not
/// the bare keyword and refuses.
#[test]
fn a_granted_mechanic_with_an_amount_refuses() {
    let with = CLUES.replace(
        r#""amount":null"#,
        r#""amount":{"args":2,"kind":"Constant"}"#,
    );
    let Some(r) = judge(&with) else { return };
    assert!(r.is_err());
}

/// CR 603.10a, 603.4: the intervening if on a leaves-the-battlefield trigger
/// reads the subject's last-known counters.
#[test]
fn had_counters_lowers_to_the_subjects_last_known_counters() {
    let Some(r) = judge(COUNTERS) else { return };
    let l = r.expect("the face lowers through the census");
    let found = l.card.abilities.iter().any(|a| match a {
        Ability::Triggered { body, .. } => body
            .effects
            .contains(&Effect::Intervening(Cond::SubjectHadCounters)),
        _ => false,
    });
    assert!(found, "{:?}", l.card.abilities);
}

/// CR 603.4: "at least two counters" is not the any-counter test.
#[test]
fn a_counter_count_other_than_any_refuses() {
    let two = COUNTERS.replace(
        r#""value":{"args":0,"kind":"Constant"}"#,
        r#""value":{"args":1,"kind":"Constant"}"#,
    );
    let Some(r) = judge(&two) else { return };
    assert!(r.is_err());
}
