//! `Change::LosesAbility` (CR 613.1f): static abilities and continuous effects
//! that remove a keyword in layer 6 lower to `Change::LoseKeyword`.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::Effect;
use gx_front::ir::keyword::Keyword;
use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{ability, effects};
use gx_front::ogram::{self, Release};

/// Static enchantment: all creatures lose flying (CR 613.1f).
const STATIC_ALL_LOSE_FLYING: &str = "8ddf93fe-980b-4dc4-b56f-6a2ee50100a6";
/// Aura: enchanted creature has defender and loses flying (CR 613.1f).
const AURA_LOSES_FLYING: &str = "06548af1-4fda-435c-ac32-bbf7afafb34e";
/// Instant: deals 2 damage to target creature with flying and it loses flying
/// until end of turn (CR 613.1f, 611.2a).
const INSTANT_LOSES_FLYING: &str = "1dabfade-79e5-44e2-afa6-b20498c6bb8b";
/// Instant: deals 5 damage to target creature or planeswalker and it loses
/// indestructible until end of turn (CR 613.1f, 611.2a).
const INSTANT_LOSES_INDESTRUCTIBLE: &str = "1ef73b3b-ab4a-494b-b969-dcde995cee34";
/// Creature with defender: activated ability removes defender and sets type
/// until end of turn (CR 613.1f, 613.1d).
const CREATURE_LOSES_DEFENDER: &str = "19ff1424-6505-4702-86ad-2d7518b584f6";
/// Land: activated ability makes target creature lose landwalk until end of
/// turn (CR 613.1f, 702.14a).
const LAND_LOSES_LANDWALK: &str = "c7476beb-7923-4994-8476-bc69187ecb72";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn static_loses(form: &str, operands: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary",
            "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{{"kind":"LosesAbility","args":{{"kind":"Term","args":{{
                "family":"CheckHasable","form":{form:?},"operands":[{operands}]}}}}}}]}}}}"#
    ))
}

fn effect_loses(form: &str) -> Value {
    json(&format!(
        r#"{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{{"kind":"LosesAbility","args":{{"kind":"Term","args":{{
                "family":"CheckHasable","form":{form:?},"operands":[]}}}}}}],
            "duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}"#
    ))
}

#[test]
fn static_and_effect_lower_supported_keywords() {
    let cases = [
        ("Flying", Keyword::Flying),
        ("Reach", Keyword::Reach),
        ("FirstStrike", Keyword::FirstStrike),
        ("DoubleStrike", Keyword::DoubleStrike),
        ("Deathtouch", Keyword::Deathtouch),
        ("Lifelink", Keyword::Lifelink),
        ("Trample", Keyword::Trample),
        ("Vigilance", Keyword::Vigilance),
        ("Haste", Keyword::Haste),
        ("Menace", Keyword::Menace),
        ("Defender", Keyword::Defender),
        ("Indestructible", Keyword::Indestructible),
        ("Infect", Keyword::Infect),
        ("Wither", Keyword::Wither),
        ("Fear", Keyword::Fear),
        ("Intimidate", Keyword::Intimidate),
        ("Shadow", Keyword::Shadow),
        ("Horsemanship", Keyword::Horsemanship),
        ("Skulk", Keyword::Skulk),
        ("Decayed", Keyword::Decayed),
        ("Flash", Keyword::Flash),
        ("AnyHexproof", Keyword::Hexproof),
        ("Shroud", Keyword::Shroud),
        ("Exalted", Keyword::Exalted),
        ("Flanking", Keyword::Flanking),
        ("Phasing", Keyword::Phasing),
        ("AnyProtection", Keyword::Protection(0)),
        ("AnyWard", Keyword::Ward(ManaCost::default())),
        ("AnyLandwalk", Keyword::Landwalk(0)),
    ];
    for (form, expected) in cases {
        let Ability::Static(s) = ability::ability(&static_loses(form, "")).expect("static lowers")
        else {
            panic!("not a static");
        };
        assert_eq!(s.changes, vec![Change::LoseKeyword(expected.clone())]);

        let effs = effects::effects_of(&effect_loses(form)).expect("effect lowers");
        let [Effect::Continuous(c)] = effs.as_slice() else {
            panic!("expected one continuous effect");
        };
        assert_eq!(c.changes, vec![Change::LoseKeyword(expected)]);
    }
}

#[test]
fn unsupported_loses_ability_forms_refuse_by_kind() {
    for form in [
        "ThisAbility",
        "NonManaAbility",
        "TheChosenAbility",
        "Banding",
        "AnyBandsWithOthers",
        "Devoid",
        "TrampleOverPlaneswalkers",
        "Hexproof",
    ] {
        let err = ability::ability(&static_loses(form, "")).expect_err("must refuse");
        assert_eq!(err, format!("Operand::Term[CheckHasable/{form}]"));
    }

    // Parameterised forms with operands refuse instead of dropping their operands.
    let island = r#"{"kind":"Vocabulary","args":{"family":"Color","form":"Black"}}"#;
    let err =
        ability::ability(&static_loses("ProtectionFromColor", island)).expect_err("must refuse");
    assert_eq!(err, "Operand::Term[CheckHasable/ProtectionFromColor]");

    let err = ability::ability(&static_loses("Landwalk", island)).expect_err("must refuse");
    assert_eq!(err, "Operand::Term[CheckHasable/Landwalk]");

    // A non-Term operand (e.g. an inline Ability node) refuses by Operand kind.
    let ab_node = json(
        r#"{"kind":"Static","args":{"kind":"Ordinary",
            "affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},
            "changes":[{"kind":"LosesAbility","args":{"kind":"Ability","args":{"kind":"Keyword","args":{"kind":"Flying"}}}}]}}"#,
    );
    assert_eq!(
        ability::ability(&ab_node).expect_err("must refuse"),
        "Operand::Ability"
    );
}

#[test]
fn real_loses_ability_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("loses_ability: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for id in [
        STATIC_ALL_LOSE_FLYING,
        AURA_LOSES_FLYING,
        INSTANT_LOSES_FLYING,
        INSTANT_LOSES_INDESTRUCTIBLE,
        CREATURE_LOSES_DEFENDER,
        LAND_LOSES_LANDWALK,
    ] {
        let lowered = ix
            .lower_one(id)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("oracle id {id} should lower"));
        let has_lose = lowered.card.abilities.iter().any(|a| match a {
            Ability::Static(s) => s
                .changes
                .iter()
                .any(|c| matches!(c, Change::LoseKeyword(_))),
            Ability::Spell(b) | Ability::Activated { body: b, .. } => b.effects.iter().any(|e| {
                matches!(
                    e,
                    Effect::Continuous(c)
                        if c.changes.iter().any(|ch| matches!(ch, Change::LoseKeyword(_)))
                )
            }),
            _ => false,
        });
        assert!(
            has_lose,
            "oracle id {id} should contain Change::LoseKeyword"
        );
    }
}

/// CR 113.11: "loses [keyword] and can't have or gain [keyword]" is one change; a ban on another keyword than
/// the one lost, or with no loss, refuses.
#[test]
fn a_loss_with_a_ban_is_one_change() {
    let term = |form: &str| {
        format!(r#"{{"kind":"Term","args":{{"family":"CheckHasable","form":{form:?},"operands":[]}}}}"#)
    };
    let of = |changes: String| {
        ability::ability(&json(&format!(
            r#"{{"kind":"Static","args":{{"kind":"Ordinary",
                "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},"changes":[{changes}]}}}}"#
        )))
    };
    let lost = |f| format!(r#"{{"kind":"LosesAbility","args":{}}}"#, term(f));
    let ban = |f| format!(r#"{{"kind":"Rule","args":{{"CantGainAbility":{}}}}}"#, term(f));
    let both = of(format!("{},{}", lost("AnyHexproof"), ban("AnyHexproof")));
    let Ok(Ability::Static(s)) = both else {
        panic!("a static: {both:?}");
    };
    assert_eq!(s.changes, [Change::CantHaveKeyword(Keyword::Hexproof)]);
    assert!(of(format!("{},{}", lost("Flying"), ban("Trample"))).is_err());
    assert!(of(ban("Flying")).is_err());
}
