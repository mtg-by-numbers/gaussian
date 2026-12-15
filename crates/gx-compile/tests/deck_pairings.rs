//! The partner abilities lower (`gx_front::lower::cmdr::deck_rule`) and the deck
//! check's facts carry them (`gx_compile::layout::deck_facts`): pairings and
//! the Background and Time Lord Doctor kinds (CR 702.124a, 702.124h to
//! 702.124m). Every other deck rule refuses by name.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_compile::layout::deck_facts;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::card::{Kinds, Pairing};
use gx_prog::table::NameId;

/// A legendary face of `types` and `subtypes` whose one ability is the deck
/// rule `rule` (its JSON `args`), under a presentation wrapper as the parser
/// writes it; `rule` empty gives no ability.
fn face(types: &str, subtypes: &str, rule: &str) -> FaceRec {
    let abilities = if rule.is_empty() {
        String::new()
    } else {
        format!(
            r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"DeckRule","args":{rule}}},"label":null,"reminder":true}}}}"#
        )
    };
    let card = json::parse(
        format!(
            r#"{{
                "characteristics": {{
                    "card_types": [{types}],
                    "supertypes": ["Legendary"],
                    "subtypes": [{subtypes}],
                    "mana_cost": [{{"Generic": 2}}],
                    "power_toughness": [2, 2],
                    "loyalty": {{"args": 3, "kind": "Constant"}},
                    "color_indicator": []
                }},
                "abilities": [{abilities}]
            }}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses");
    FaceRec {
        oracle_id: "test-deck-pairings".into(),
        face_index: 0,
        name: "Standin Leader".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Known".into(),
        meld: None,
        pool: true,
        card,
    }
}

fn facts(f: &FaceRec) -> gx_prog::card::DeckFacts {
    let card = lower::lower(f).expect("lowers");
    deck_facts(NameId(1), &[&card])
}

/// CR 702.124h, 702.124i, 702.124k, 702.124m: each partner ability is the
/// card's first pairing, and only the same "partner—[text]" ids are equal.
#[test]
fn each_partner_ability_is_a_pairing() {
    let cases = [
        (r#"{"Partner":"Any"}"#, Pairing::Partner),
        (r#"{"Partner":"CharacterSelect"}"#, Pairing::PartnerText(1)),
        (r#"{"Partner":"FatherAndSon"}"#, Pairing::PartnerText(2)),
        (r#"{"Partner":"FriendsForever"}"#, Pairing::PartnerText(3)),
        (r#"{"Partner":"Survivors"}"#, Pairing::PartnerText(4)),
        (r#""ChooseBackground""#, Pairing::ChooseBackground),
        (r#""DoctorsCompanion""#, Pairing::DoctorsCompanion),
    ];
    for (rule, want) in cases {
        let f = facts(&face(r#""Creature""#, r#""Human""#, rule));
        assert_eq!(f.pairings, [want, Pairing::None], "{rule}");
    }
}

/// CR 702.124j: "partner with [name]" is a pairing on the named card's id when
/// the deck's table knows the name, and no pairing when it does not.
#[test]
fn partner_with_resolves_the_name_through_the_table() {
    use gx_compile::layout::deck_facts_named;
    let f = face(r#""Creature""#, r#""Human""#, r#"{"Partner":{"With":"Stand In Mate"}}"#);
    let card = lower::lower(&f).expect("lowers");
    let known = |n: &str| (n == "Stand In Mate").then_some(NameId(7));
    let got = deck_facts_named(NameId(1), &[&card], &known);
    assert_eq!(got.pairings, [Pairing::PartnerWith(NameId(7)), Pairing::None]);
    let unknown = deck_facts_named(NameId(1), &[&card], &|_| None);
    assert_eq!(unknown.pairings, [Pairing::None; 2]);
}

/// A card with no partner ability has no pairing.
#[test]
fn no_partner_ability_no_pairing() {
    let f = facts(&face(r#""Creature""#, r#""Human""#, ""));
    assert_eq!(f.pairings, [Pairing::None; 2]);
    assert_eq!(f.kinds, Kinds::CREATURE.or(Kinds::LEGENDARY));
}

/// CR 702.124k: a legendary Background enchantment card is a Background.
#[test]
fn a_background_enchantment_is_a_background() {
    let f = facts(&face(r#""Enchantment""#, r#""Background""#, ""));
    assert!(f.kinds.has(Kinds::BACKGROUND));
    let g = facts(&face(r#""Enchantment""#, r#""Aura""#, ""));
    assert!(!g.kinds.has(Kinds::BACKGROUND));
}

/// CR 702.124m: a Time Lord Doctor creature with no other creature types is
/// one; a Doctor with another type, or without Time Lord, is not.
#[test]
fn only_a_bare_time_lord_doctor_is_one() {
    let f = facts(&face(r#""Creature""#, r#""Time Lord", "Doctor""#, ""));
    assert!(f.kinds.has(Kinds::TIME_LORD_DOCTOR));
    for subtypes in [r#""Time Lord", "Doctor", "Human""#, r#""Human", "Doctor""#] {
        let g = facts(&face(r#""Creature""#, subtypes, ""));
        assert!(!g.kinds.has(Kinds::TIME_LORD_DOCTOR), "{subtypes}");
    }
}

/// CR 113.6n: a card's own "any number" or "up to N" text is its copy limit
/// in the deck facts; a card without such text keeps the row's.
#[test]
fn a_cards_own_text_sets_its_copy_limit() {
    use gx_prog::card::CopyLimit;
    let limit = |rule: &str| facts(&face(r#""Creature""#, r#""Human""#, rule)).copy_limit;
    assert_eq!(limit(r#""AnyNumberOfCopies""#), CopyLimit::Any);
    assert_eq!(limit(r#"{"UpToCopies":{"kind":"Constant","args":7}}"#), CopyLimit::UpTo(7));
    assert_eq!(limit(""), CopyLimit::Row);
}

/// CR 903.3a: "can be your commander" lowers and gives the card the deck
/// check's `CAN_BE_COMMANDER` kind, so a legendary planeswalker with it may
/// lead a Commander deck, which takes no planeswalker on its own; without it,
/// the same card may not.
#[test]
fn can_be_your_commander_lets_a_planeswalker_lead() {
    use gx_prog::card::{CardId, DeckFacts, Identity, LandTypes};
    use gx_prog::format::{Deck, DeckError, Entry, FORMATS, Legality, check};
    let walker = |rule: &str| {
        let mut f = facts(&face(r#""Planeswalker""#, r#""Walker""#, rule));
        // The callers add the type kinds (`gx-scenario::run::engine::oracle::facts_of`).
        f.kinds = f.kinds.or(Kinds::LEGENDARY).or(Kinds::PLANESWALKER);
        f.legality = Legality::ALL_LEGAL;
        f
    };
    let with = walker(r#""CanBeCommander""#);
    assert!(with.kinds.has(Kinds::CAN_BE_COMMANDER));
    let mut land = DeckFacts::new(NameId(2));
    land.kinds = Kinds::BASIC;
    land.legality = Legality::ALL_LEGAL;
    land.identity = Identity::from_bits(0);
    land.land_types = LandTypes::NONE;
    let main = [Entry {
        card: CardId(1),
        count: 99,
    }];
    let deck = Deck {
        commanders: &[CardId(0)],
        chosen: Identity::from_bits(0),
        main: &main,
        sideboard: &[],
    };
    assert_eq!(check(&FORMATS[0], &[with, land], &deck), Ok(()));
    let without = walker("");
    assert_eq!(
        check(&FORMATS[0], &[without, land], &deck),
        Err(DeckError::NotCommander(CardId(0)))
    );
}

/// The deck rules not lowered are refused by name, never dropped.
#[test]
fn other_deck_rules_refuse_by_name() {
    let cases = [
        (
            r#"{"Partner":{"NamedGroup":"Pair Name"}}"#,
            "PartnerKind::NamedGroup",
        ),
        (r#""Banned""#, "DeckRule::Banned"),
        (
            r#"{"CommanderPair":{"grants_source_eligibility":false,"partner":{"NamedCard":"Other Leader"}}}"#,
            "DeckRule::CommanderPair",
        ),
    ];
    for (rule, want) in cases {
        let err = lower::lower(&face(r#""Creature""#, r#""Human""#, rule)).unwrap_err();
        assert_eq!(err, want, "{rule}");
    }
}
