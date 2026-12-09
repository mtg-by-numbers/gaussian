//! Block-all requirement lowering (`gx_front::lower::rule`, CR 509.1c, 613.11):
//! `RuleChange::RequireCombat` with `action: BeBlocked(CardType Creature)` (or
//! `Any`) and `amount: Each` lowers to `Change::Rule(Rule::MustBeBlockedByAll)`.
//! Filtered blocker sets refuse by shape (`shape:require block filter`); `Each`
//! with `Attack` or `Block` keeps `RuleChange::RequireCombat`.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::effect::Effect;
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::index::Index;
use gx_front::lower::{families, rule};
use gx_front::ogram::{self, Release};

/// Real creature with static "all creatures able to block it do so" (CR 509.1c).
const STATIC_SELF_ID: &str = "766787ef-654a-4544-b5d7-d2f96949edf1";
/// Real Aura with static "all creatures able to block enchanted creature do so".
const STATIC_AURA_ID: &str = "7a7425ba-4478-4bc4-855f-abf947ea4fa2";
/// Real sorcery granting "all creatures able to block target creature this turn do so".
const SPELL_GRANT_ID: &str = "50c52320-9f84-4655-a91a-e09b71f9025c";

fn change(text: &str) -> Option<Result<Change, String>> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    rule::change(&v)
}

fn refused(args: &str) -> String {
    change(&format!(r#"{{"kind":"Rule","args":{args}}}"#))
        .expect("asked")
        .expect_err("refused")
}

#[test]
fn be_blocked_each_lowers_to_must_be_blocked_by_all() {
    for action in [
        r#"{"BeBlocked":{"kind":"CardType","args":"Creature"}}"#,
        r#"{"BeBlocked":{"kind":"Any"}}"#,
    ] {
        let text = format!(
            r#"{{"kind":"Rule","args":{{"RequireCombat":{{"action":{action},"amount":"Each"}}}}}}"#
        );
        assert_eq!(
            change(&text),
            Some(Ok(Change::Rule(Box::new(Rule::MustBeBlockedByAll))))
        );
    }
    assert_eq!(Rule::MustBeBlockedByAll.code(), (10, 0));
    assert!(rule::KINDS.contains(&"RequirementAmount::Each"));
    assert!(families::lowered("RequirementAmount::Each"));
}

#[test]
fn filtered_be_blocked_each_refuses_by_shape_and_other_actions_keep_kind() {
    for args in [
        r#"{"RequireCombat":{"action":{"BeBlocked":{"kind":"Subtype","args":"Wall"}},"amount":"Each"}}"#,
        r#"{"RequireCombat":{"action":{"BeBlocked":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"HasKeyword","args":{"kind":"Flying"}}]}},"amount":"Each"}}"#,
    ] {
        assert_eq!(refused(args), "shape:require block filter", "{args}");
    }
    for args in [
        r#"{"RequireCombat":{"action":{"Attack":"Any"},"amount":"Each"}}"#,
        r#"{"RequireCombat":{"action":{"Block":{"kind":"Any"}},"amount":"Each"}}"#,
    ] {
        assert_eq!(refused(args), "RuleChange::RequireCombat", "{args}");
    }
}

#[test]
fn real_must_block_all_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("must_block_all: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let want = Change::Rule(Box::new(Rule::MustBeBlockedByAll));
    for id in [STATIC_SELF_ID, STATIC_AURA_ID] {
        let l = ix
            .lower_one(id)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("face {id} should lower"));
        assert!(
            l.card
                .abilities
                .iter()
                .any(|a| matches!(a, Ability::Static(s) if s.changes.contains(&want))),
            "face {id} should carry MustBeBlockedByAll static"
        );
    }
    let sp = ix
        .lower_one(SPELL_GRANT_ID)
        .expect("lower_one succeeds")
        .expect("spell grant face should lower");
    assert!(sp.card.abilities.iter().any(|a| matches!(
        a,
        Ability::Spell(b) if b.effects.iter().any(|e| matches!(
            e, Effect::Continuous(c) if c.changes.contains(&want)
        ))
    )));
}
