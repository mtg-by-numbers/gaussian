//! The M1P-4 play permissions through `lower::judge` (the census path), on the
//! release's own JSON for each Oracle id named beside it: look at the top card
//! of the library and cast creature spells from it with mana of any type
//! (4f890d42, CR 601.3, 401.5, 609.4b), the same with a power floor and a
//! granted haste rider (a1602bd0), cast spells from the hand without paying
//! their mana costs (730e39e6, CR 118.9) and a land plus one permanent spell
//! of each type from the graveyard each turn (e4625704, CR 305.2, 601.3).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::Scope;

/// 4f890d42: look at the top card, cast creature spells from it, mana of any type.
const TOP: &str = r#"{"abilities":[{"args":{"affected":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}},"changes":[{"args":{"Visibility":{"audience":"AffectedPlayer","objects":{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"}}},"kind":"PlayerRule"},{"args":{"PlayPermission":{"action":"CastSpell","cards":{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"},"cast_effects":null,"counter_payment":null,"filter":{"args":"Creature","kind":"CardType"},"origins":["Library"],"terms":null}},"kind":"PlayerRule"},{"args":{"SpendManaAs":{"on":{"Spells":{"args":"Creature","kind":"CardType"}},"spend_as":"AnyColor"}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Green"}],"power_toughness":[3,4],"subtypes":["Snake","Cleric"],"supertypes":[]}}"#;

/// a1602bd0: the same for power 4 or greater, such a spell gains haste.
const TOP_RIDER: &str = r#"{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"},{"args":{"affected":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}},"changes":[{"args":{"Visibility":{"audience":"AffectedPlayer","objects":{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"}}},"kind":"PlayerRule"},{"args":{"PlayPermission":{"action":"CastSpell","cards":{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"},"cast_effects":null,"counter_payment":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"property":"Power","test":{"args":{"comparison":"GreaterOrEqual","value":{"args":4,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"}],"kind":"AllOf"},"origins":["Library"],"terms":{"cast_filter":null,"condition":null,"cost":"Normal","during":null,"effects":[{"args":[{"args":{"family":"SpellEffect","form":"AddAbilityUntil","operands":[{"args":{"args":{"kind":"Haste"},"kind":"Keyword"},"kind":"Ability"},{"args":"EndOfTurn","kind":"Duration"}]},"kind":"Term"}],"kind":"List"}],"face_down":null,"flash":false,"into_exile":false,"limit":null,"may_look":false,"spend_as":null,"then":null}}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Red"}],"power_toughness":[4,4],"subtypes":["Dragon"],"supertypes":[]}}"#;

/// 730e39e6: cast spells from the hand without paying their mana costs.
const FREE: &str = r#"{"abilities":[{"args":{"affected":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}},"changes":[{"args":{"PlayPermission":{"action":"CastSpell","cards":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"},"cast_effects":null,"counter_payment":null,"filter":{"kind":"Any"},"origins":["Hand"],"terms":{"cast_filter":null,"condition":null,"cost":"Free","during":null,"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":null,"may_look":false,"spend_as":null,"then":null}}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":7},{"Color":"Blue"},{"Color":"Blue"},{"Color":"Blue"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// e4625704: a land and one permanent spell of each type from the graveyard.
const YARD: &str = r#"{"abilities":[{"args":{"ability":{"args":{"affected":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}},"changes":[{"args":{"PlayPermission":{"action":"Either","cards":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"},"cast_effects":null,"counter_payment":null,"filter":{"kind":"Any"},"origins":["Graveyard"],"terms":{"cast_filter":null,"condition":null,"cost":"Normal","during":{"args":{"kind":"AbilityController"},"kind":"One"},"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":{"OnePerCardType":"Permanent"},"may_look":false,"spend_as":null,"then":null}}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Black"},{"Color":"Green"},{"Color":"Blue"}],"power_toughness":[6,6],"subtypes":["Elemental","Avatar"],"supertypes":["Legendary"]}}"#;

/// Play lands from your graveyard, and from the top of your library.
fn play_land(zone: &str) -> String {
    let (cards, origin) = if zone == "Library" {
        (
            r#"{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"}"#,
            "Library",
        )
    } else {
        (
            r#"{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}"#,
            "Graveyard",
        )
    };
    format!(
        r#"{{"abilities":[{{"args":{{"affected":{{"Players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"changes":[{{"args":{{"PlayPermission":{{"action":"PlayLand","cards":{cards},"cast_effects":null,"counter_payment":null,"filter":{{"kind":"Any"}},"origins":["{origin}"],"terms":null}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}],"characteristics":{{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

/// One use each turn of a cast permission: `zone` and `cost` as the terms
/// name them, `during` and `limit` as given ("null" for none).
fn each_turn(zone: &str, cost: &str, during: &str, limit: &str) -> String {
    let cards = if zone == "Library" {
        r#"{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"}"#.to_string()
    } else {
        format!(
            r#"{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{{"args":{{"kind":"Affected"}},"kind":"One"}},"zone":"{zone}"}}}}}},"kind":"Zone"}}"#
        )
    };
    format!(
        r#"{{"abilities":[{{"args":{{"affected":{{"Players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"changes":[{{"args":{{"PlayPermission":{{"action":"CastSpell","cards":{cards},"cast_effects":null,"counter_payment":null,"filter":{{"args":"Creature","kind":"CardType"}},"origins":["{zone}"],"terms":{{"cast_filter":null,"condition":null,"cost":"{cost}","during":{during},"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":{limit},"may_look":false,"spend_as":null,"then":null}}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}],"characteristics":{{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

const MINE: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const AFFECTED: &str = r#"{"args":{"kind":"Affected"},"kind":"One"}"#;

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
        println!("play_permits: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The one static of a lowered face: its subject and changes.
fn the_static(card: &str) -> Option<(Scope, Vec<Change>)> {
    let l = judge(card)?.expect("the face lowers through the census");
    let statics: Vec<_> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some((s.scope.clone(), s.changes.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(statics.len(), 1, "{:?}", l.card.abilities);
    Some(statics[0].clone())
}

fn you() -> Scope {
    Scope::Players(PlayerSet::One(PlayerRef::You))
}

/// CR 601.3, 401.5, 609.4b: the top card may be looked at, creature spells may
/// be cast from it, and mana of any type pays for them.
#[test]
fn look_and_cast_from_the_top_lowers_to_play_from_top() {
    let Some((scope, changes)) = the_static(TOP) else {
        return;
    };
    assert_eq!(scope, you());
    assert_eq!(
        changes,
        vec![Change::PlayFromTop {
            filter: Box::new(Filter::Type(CardType::Creature)),
            look: true,
            any_mana_type: false,
            any_colour: true,
        }]
    );
}

/// CR 611.2c: the granted haste lowers to the permission that carries it, not
/// to a bare permission with the rider dropped.
#[test]
fn a_granted_rider_lowers_with_its_keyword() {
    let Some((scope, changes)) = the_static(TOP_RIDER) else {
        return;
    };
    assert_eq!(scope, you());
    let [
        Change::PlayFromTopGrant {
            filter,
            look,
            any_mana_type,
            any_colour,
            grant,
        },
    ] = changes.as_slice()
    else {
        panic!("one granting permission: {changes:?}");
    };
    assert!(matches!(**filter, Filter::AllOf(_)), "{filter:?}");
    assert!(*look && !*any_mana_type && !*any_colour, "the top card is looked at");
    assert_eq!(*grant, gx_ir::keyword::Keyword::Haste);
}

/// Any other rider refuses by name: another duration, and a second effect.
#[test]
fn another_rider_refuses_by_name() {
    let until = TOP_RIDER.replace("\"EndOfTurn\"", "\"UntilYourNextTurn\"");
    let Some(r) = judge(&until) else { return };
    let got = r.err().unwrap_or_default();
    assert!(!got.is_empty(), "a changed duration must not lower");
    assert!(
        got.iter()
            .any(|k| k == "shape:play permission rider"),
        "{got:?}"
    );
}

/// CR 118.9, 601.3: a free cast from the hand covers every spell.
#[test]
fn a_free_cast_from_the_hand_lowers() {
    let Some((scope, changes)) = the_static(FREE) else {
        return;
    };
    assert_eq!(scope, you());
    assert_eq!(
        changes,
        vec![Change::CastFromHandFree(Box::new(Filter::Any))]
    );
}

/// CR 305.2, 601.3, 205.2a: one land and one permanent spell of each type.
#[test]
fn a_land_and_a_spell_of_each_type_from_the_graveyard_lowers() {
    let Some((scope, changes)) = the_static(YARD) else {
        return;
    };
    assert_eq!(scope, you());
    assert_eq!(changes, vec![Change::PlayFromGraveyardPerType]);
}

/// CR 305.1, 305.2: playing lands from the graveyard is one permission with
/// the filter; from the top of the library it is the top permission limited
/// to land cards.
#[test]
fn playing_lands_from_the_graveyard_or_the_top_lowers() {
    if let Some((scope, changes)) = the_static(&play_land("Graveyard")) {
        assert_eq!(scope, you());
        assert_eq!(
            changes,
            vec![Change::PlayLandsFromGraveyard(Box::new(Filter::Any))]
        );
    }
    if let Some((_, changes)) = the_static(&play_land("Library")) {
        assert_eq!(
            changes,
            vec![Change::PlayFromTop {
                filter: Box::new(Filter::Type(CardType::Land)),
                look: false,
                any_mana_type: false,
                any_colour: false,
            }]
        );
    }
}

/// CR 305.1, 305.2: the zone's own land filter (type, or a land subtype) joins
/// the permission's filter; a filter that could pass a nonland card refuses.
#[test]
fn the_zones_land_filter_is_taken_for_lands_from_the_graveyard() {
    let any = r#""filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Graveyard"}}"#;
    let base = play_land("Graveyard");
    assert!(base.contains(any));
    let with = |f: &str| {
        base.replace(
            any,
            &format!(
                r#""filter":{f},"kind":"Card","scope":{{"Players":{{"players":{{"args":{{"kind":"Affected"}},"kind":"One"}},"zone":"Graveyard"}}}}"#
            ),
        )
    };
    let land = with(r#"{"args":"Land","kind":"CardType"}"#);
    if let Some((_, changes)) = the_static(&land) {
        assert_eq!(
            changes,
            vec![Change::PlayLandsFromGraveyard(Box::new(Filter::Type(CardType::Land)))]
        );
    }
    let forest = with(r#"{"args":"Forest","kind":"Subtype"}"#);
    if let Some((_, changes)) = the_static(&forest) {
        assert_eq!(
            changes,
            vec![Change::PlayLandsFromGraveyard(Box::new(Filter::Subtype("Forest".into())))]
        );
    }
    let elf = with(r#"{"args":"Elf","kind":"Subtype"}"#);
    if let Some(r) = judge(&elf) {
        assert!(r.is_err(), "a creature subtype could pass a nonland card");
    }
}

/// A spend-as over other spells than the permission's refuses by shape.
#[test]
fn a_spend_as_over_other_spells_refuses() {
    let other = TOP.replace(
        r#""on":{"Spells":{"args":"Creature","kind":"CardType"}}"#,
        r#""on":{"Spells":{"args":"Artifact","kind":"CardType"}}"#,
    );
    assert_ne!(other, TOP);
    let Some(r) = judge(&other) else { return };
    assert_eq!(
        r.err().unwrap_or_default(),
        vec!["shape:spend mana as".to_owned()]
    );
}

/// Cast effects and a counter payment on a permission (their own rules until
/// schema 238) refuse by shape, never dropped.
#[test]
fn cast_effects_and_a_counter_payment_refuse() {
    for (key, why) in [
        ("cast_effects", "shape:play permission cast effects"),
        ("counter_payment", "shape:play permission counter payment"),
    ] {
        let other = FREE.replace(
            &format!(r#""{key}":null"#),
            &format!(r#""{key}":{{"x":1}}"#),
        );
        assert_ne!(other, FREE);
        let Some(r) = judge(&other) else { return };
        assert_eq!(r.err().unwrap_or_default(), vec![why.to_owned()], "{key}");
    }
}

/// A permission whose terms name a limit this lane does not read refuses.
#[test]
fn an_unread_term_refuses() {
    let other = FREE.replace(
        r#""limit":null"#,
        r#""limit":{"OnePerCardType":"Permanent"}"#,
    );
    assert_ne!(other, FREE);
    let Some(r) = judge(&other) else { return };
    assert_eq!(
        r.err().unwrap_or_default(),
        vec!["shape:play permission terms".to_owned()]
    );
}

/// CR 118.9, 601.3, 514.2: "once each turn" from each zone lowers to one
/// limited permission, with the turn and cost terms it names.
#[test]
fn a_once_each_turn_cast_lowers_by_zone() {
    use gx_ir::filter::Zone;
    for (zone, cost, during, from, free, your_turn) in [
        ("Graveyard", "Normal", MINE, Zone::Graveyard, false, true),
        ("Graveyard", "Normal", "null", Zone::Graveyard, false, false),
        ("Library", "Normal", MINE, Zone::Library, false, true),
        ("Library", "Free", "null", Zone::Library, true, false),
        ("Hand", "Free", MINE, Zone::Hand, true, true),
        // The affected player's own turn, who is the controller (#6742).
        ("Hand", "Free", AFFECTED, Zone::Hand, true, true),
    ] {
        let card = each_turn(zone, cost, during, r#"{"EachTurn":1}"#);
        let Some((scope, changes)) = the_static(&card) else {
            return;
        };
        assert_eq!(scope, you(), "{zone} {cost}");
        assert_eq!(
            changes,
            vec![Change::PlayLimited {
                from,
                filter: Box::new(Filter::Type(CardType::Creature)),
                free,
                your_turn,
                any_number: false,
                lands: false,
            }],
            "{zone} {cost}"
        );
    }
}

/// A once-each-turn shape outside the table refuses by name, never lowers:
/// two uses, a normal-cost cast from the hand, another `during`.
#[test]
fn another_once_each_turn_shape_refuses() {
    for (zone, cost, during, limit) in [
        ("Graveyard", "Normal", MINE, r#"{"EachTurn":2}"#),
        ("Hand", "Normal", MINE, r#"{"EachTurn":1}"#),
        (
            "Graveyard",
            "Normal",
            r#"{"args":{"kind":"All"},"kind":"One"}"#,
            r#"{"EachTurn":1}"#,
        ),
    ] {
        let card = each_turn(zone, cost, during, limit);
        let Some(r) = judge(&card) else { return };
        let got = r.err().unwrap_or_default();
        assert!(!got.is_empty(), "{zone} {cost} {during} {limit} lowered");
    }
}

/// "[Players] play with [cards] revealed": the subject, the cards and who sees them.
fn revealed(players: &str, hand: bool, audience: &str) -> String {
    let zone = if hand { "Hand" } else { "Library" };
    let cards = format!(
        r#"{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{AFFECTED},"zone":"{zone}"}}}}}},"kind":"Zone"}}"#
    );
    let objects = if hand {
        cards
    } else {
        format!(
            r#"{{"args":{{"count":{{"args":1,"kind":"Constant"}},"from":"Top","objects":{cards}}},"kind":"Take"}}"#
        )
    };
    format!(
        r#"{{"abilities":[{{"args":{{"affected":{{"Players":{players}}},"changes":[{{"args":{{"Visibility":{{"audience":"{audience}","objects":{objects}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}],"characteristics":{{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Color":"Green"}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},"name":"Stub","schema_version":246}}"#
    )
}

/// CR 401.5, 402.3, 701.20: cards every player sees, for you, your opponents or every player; a hand
/// that only its owner sees is no such rule, and the top card you may look at any time is one for you
/// alone.
#[test]
fn cards_played_with_revealed_lower_for_each_subject() {
    let all = r#"{"kind":"All"}"#;
    let foes = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    for (players, set) in [
        (MINE, PlayerSet::One(PlayerRef::You)),
        (foes, PlayerSet::Opponents(PlayerRef::You)),
        (all, PlayerSet::All),
    ] {
        for hand in [false, true] {
            let Some((scope, changes)) = the_static(&revealed(players, hand, "Everyone")) else {
                return;
            };
            assert_eq!(scope, Scope::Players(set));
            assert_eq!(changes, [Change::PlayRevealed { hand, alone: false }]);
        }
    }
    let top = the_static(&revealed(MINE, false, "AffectedPlayer")).expect("the release is there");
    let (hand, alone) = (false, true);
    assert_eq!(top, (you(), vec![Change::PlayRevealed { hand, alone }]));
    for (players, hand) in [(MINE, true), (all, false), (foes, false)] {
        assert!(judge(&revealed(players, hand, "AffectedPlayer")).is_none_or(|r| r.is_err()));
    }
}

/// CR 708.5: a look at creatures others control is one at their face-down ones; at your own, at others'
/// permanents of another type, or for every player, it is no such rule.
#[test]
fn a_look_at_others_face_down_creatures_lowers() {
    let look = |ty: &str, whose: &str, audience: &str| {
        let top = r#""args":{"count":"#;
        let card = revealed(MINE, false, audience);
        let at = card.find(top).expect("the top card") - 1;
        let end = card[at..].find(r#""kind":"Take"}"#).expect("its end") + at + 14;
        let zone = format!(
            r#"{{"args":{{"filter":{{"args":[{{"args":"{ty}","kind":"CardType"}},{{"args":{{"args":{{"kind":"AbilityController"}},"kind":"{whose}"}},"kind":"ControlledBy"}}],"kind":"AllOf"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}}"#
        );
        format!("{}{zone}{}", &card[..at], &card[end..])
    };
    for whose in ["OthersThan", "OpponentsOf"] {
        let Some(got) = the_static(&look("Creature", whose, "AffectedPlayer")) else {
            return;
        };
        assert_eq!(got, (you(), vec![Change::LookFaceDown]));
    }
    for (ty, whose, audience) in [
        ("Creature", "One", "AffectedPlayer"),
        ("Land", "OthersThan", "AffectedPlayer"),
        ("Creature", "OthersThan", "Everyone"),
    ] {
        assert!(judge(&look(ty, whose, audience)).is_none_or(|r| r.is_err()));
    }
}

/// CR 118.8, 601.2f: a permission to cast from the graveyard "by paying 1 life in addition" says so beside it. A cost of
/// instructions and not of parts refuses by its name.
#[test]
fn an_additional_cost_of_a_permission_lowers_beside_it() {
    let lower = |card: &str| {
        let card = json::parse(card.as_bytes()).expect("sample JSON parses");
        let all = card.get("abilities").and_then(json::Value::arr).expect("abilities");
        lower::ability::ability(&all[0])
    };
    let plain = each_turn("Graveyard", "Normal", "null", "null");
    assert!(lower(&plain).is_ok(), "the cards' own costs are read");
    let life = r#"{"Additional":{"args":{"parts":[{"Life":{"args":1,"kind":"Constant"}}]},"kind":"Cost"}}"#;
    let more = plain.replacen(r#""cost":"Normal""#, &format!(r#""cost":{life}"#), 1);
    assert_ne!(plain, more);
    let Ok(gx_ir::ability::Ability::Static(s)) = lower(&more) else {
        panic!("a static: {:?}", lower(&more));
    };
    let [Change::PlayLimited { free: false, .. }, Change::CastCost { cost, added: true }] = s.changes.as_slice() else {
        panic!("a permission and its cost: {:?}", s.changes);
    };
    assert!(matches!(cost, gx_ir::change::GivenCost::Parts(c) if c.parts.len() == 1), "{cost:?}");
    let odd = more.replacen(r#""kind":"Cost""#, r#""kind":"Program""#, 1);
    assert_eq!(lower(&odd).err().as_deref(), Some("PlayCost::Additional"));
}

/// A spell: look at the top two cards of a target opponent's library and exile them face down; the
/// player `who` may look at and play them while they are exiled.
fn hidden(who: &str) -> String {
    let moved = r#"{"args":{"phase":"After","result":1},"kind":"Transition"}"#;
    let target = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let looked = r#"{"args":{"objects":{"args":0,"kind":"Observed"},"zone":"Library"},"kind":"InZone"}"#;
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"kind":"Any"}},"kind":"Player","players":{{"args":{{"kind":"AbilityController"}},"kind":"OpponentsOf"}},"slot":0}}]}},"body":{{"instructions":[
        {{"args":{{"operation":{{"args":{{"objects":{{"args":{{"count":{{"args":2,"kind":"Constant"}},"from":"Top","objects":{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{target},"zone":"Library"}}}}}},"kind":"Zone"}}}},"kind":"Take"}},"player":{{"kind":"AbilityController"}}}},"kind":"LookAt"}},"result":0}},"kind":"Effect"}},
        {{"args":{{"operation":{{"args":{{"destination":{{"Exile":{{"arrival":{{"counters":[],"states":[]}},"visibility":"FaceDown"}}}},"objects":{looked},"qualifiers":[]}},"kind":"Move"}},"result":1}},"kind":"Effect"}},
        {{"args":{{"operation":{{"args":{{"affected":{{"Players":{who}}},"changes":[{{"args":{{"Visibility":{{"audience":"AffectedPlayer","objects":{moved}}}}},"kind":"PlayerRule"}},{{"args":{{"PlayPermission":{{"action":"Either","cards":{moved},"cast_effects":null,"counter_payment":null,"filter":{{"kind":"Any"}},"origins":["Exile"],"terms":{{"cast_filter":null,"condition":null,"cost":"Normal","during":null,"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":null,"may_look":false,"spend_as":null,"then":null}}}}}},"kind":"PlayerRule"}}],"duration":{{"WhileAnyExiled":{moved}}},"evaluation":"LiveObjects","source":{{"kind":"Source"}}}},"kind":"CreateContinuousEffect"}},"result":4294967295}},"kind":"Effect"}}]}}}},"kind":"Spell"}}],"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

/// CR 406.3: the player who looked may look at the cards already, so the leave to look says
/// nothing more; given to another player it is a right of its own, and refuses by name.
#[test]
fn a_leave_to_look_is_dropped_only_for_the_player_who_looked() {
    lower::lower(&face_rec(&hidden(MINE))).expect("the player who looked may look already");
    let other = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    assert_eq!(
        lower::lower(&face_rec(&hidden(other))).err().as_deref(),
        Some("shape:hidden cards another player may look at")
    );
}

/// A permission over the cards in exile that `filter` passes: what may be done with them, and its terms.
fn exiled(filter: &str, action: &str, (spend, flash, limit): (&str, bool, &str)) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"affected":{{"Players":{MINE}}},"changes":[{{"args":{{"PlayPermission":{{"action":"{action}","cards":{{"args":{{"filter":{filter},"kind":"Card","scope":{{"Shared":"Exile"}}}},"kind":"Zone"}},"cast_effects":null,"counter_payment":null,"filter":{{"kind":"Any"}},"origins":["Exile"],"terms":{{"cast_filter":null,"condition":null,"cost":"Normal","during":null,"effects":[],"face_down":null,"flash":{flash},"into_exile":false,"limit":{limit},"may_look":false,"spend_as":{spend},"then":null}}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}],"characteristics":{{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

/// CR 305.1, 601.3, 607.2a: "you may play cards exiled with this" and its terms; one spell each turn is a
/// limit no rule of the engine counts, so it refuses by name.
#[test]
fn a_permission_over_the_cards_exiled_with_this_lowers() {
    use gx_ir::filter::{ObjSet, Zone};
    let with = r#"{"args":{"kind":"Source"},"kind":"ExiledWith"}"#;
    let cards = Box::new(ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::ExiledWith { link: 0 },
    });
    for (action, lands, casts) in [
        ("Either", true, true),
        ("PlayLand", true, false),
        ("CastSpell", false, true),
    ] {
        for (spend, any_mana_type, flash) in [("null", false, true), (r#""AnyType""#, true, false)] {
            let Some((scope, got)) = the_static(&exiled(with, action, (spend, flash, "null")))
            else {
                return;
            };
            assert_eq!(scope, you());
            let want = Change::PlayFromExile {
                cards: cards.clone(),
                spells: Box::new(Filter::Any),
                lands,
                casts,
                any_mana_type,
                flash,
            };
            assert_eq!(got, [want], "{action}");
        }
    }
    // CR 406.3: a look at them beside the permission is a rule of its own; every player's isn't read.
    let look = |audience: &str| {
        let own = exiled(with, "CastSpell", ("null", false, "null"));
        let set = format!(r#"{{"args":{{"filter":{with},"kind":"Card","scope":{{"Shared":"Exile"}}}},"kind":"Zone"}}"#);
        let look = format!(r#""changes":[{{"args":{{"Visibility":{{"audience":"{audience}","objects":{set}}}}},"kind":"PlayerRule"}},"#);
        own.replacen(r#""changes":["#, &look, 1)
    };
    let (_, got) = the_static(&look("AffectedPlayer")).expect("the release is there");
    assert!(got.contains(&Change::LookExiled(cards.clone())) && got.len() == 2, "{got:?}");
    assert!(judge(&look("Everyone")).is_none_or(|r| r.is_err()));
    let once = exiled(with, "CastSpell", ("null", false, r#"{"EachTurn":1}"#));
    let why = judge(&once).expect("the release is there").err();
    assert_eq!(why, Some(vec!["shape:play permission limit".to_owned()]));
}

/// CR 118.9: what a spell cast from exile by a permission costs rather than its mana cost is read where it is life equal
/// to its mana value. The listing holds one such cost for a card, so another one refuses.
#[test]
fn a_card_in_exile_is_cast_for_life_equal_to_its_mana_value_alone() {
    use gx_ir::change::GivenCost;
    let with = r#"{"args":{"kind":"Source"},"kind":"ExiledWith"}"#;
    let own = exiled(with, "CastSpell", ("null", false, "null"));
    let rather = |part: &str| {
        let cost = format!(r#""cost":{{"Alternate":{{"args":{{"parts":[{part}]}},"kind":"Cost"}}}}"#);
        own.replacen(r#""cost":"Normal""#, &cost, 1)
    };
    let Some((_, got)) = the_static(&rather(r#""LifeEqualToOwnManaValue""#)) else {
        return;
    };
    let cost = Change::CastCost { cost: GivenCost::LifeOfManaValue, added: false };
    assert!(matches!(&got[..], [Change::PlayFromExile { .. }, c] if *c == cost), "{got:?}");
    let why = judge(&rather(r#"{"Life":{"args":2,"kind":"Constant"}}"#)).expect("the release is there").err();
    assert_eq!(why, Some(vec!["shape:play permission terms".to_owned()]));
}

/// "This spell has flash as long as you control a Merfolk" (4c3f87d7, CR 601.3d, 702.8a): the permission to
/// cast it then, and the flash it has while that is true. A count of mana values in a graveyard (da8a93c6)
/// isn't read for the second, so the whole refuses.
#[test]
fn flash_while_a_condition_holds_is_a_permission_and_a_static() {
    let face = |left: &str, n: u8| {
        format!(
            r#"{{"abilities":[{{"args":{{"args":{{"left":{left},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"kind":"FlashIf"}}],"characteristics":{{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Color":"Blue"}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
        )
    };
    let mine = |filter: &str, kind: &str, zone: &str| {
        format!(
            r#"{{"args":{{"filter":{filter},"kind":"{kind}","scope":{{"Players":{{"players":{MINE},"zone":"{zone}"}}}}}},"kind":"Zone"}}"#
        )
    };
    let merfolk = mine(r#"{"args":"Merfolk","kind":"Subtype"}"#, "Permanent", "Battlefield");
    let Some(one) = judge(&face(&format!(r#"{{"args":{merfolk},"kind":"CountObjects"}}"#), 1)) else {
        return;
    };
    let one = one.expect("lowers").card.abilities;
    assert!(matches!(&one[0], Ability::Casting(c) if matches!(&**c, Casting::If(_, r) if **r == Casting::FlashFor(vec![]))));
    assert!(matches!(&one[1], Ability::Static(s) if s.scope == Scope::This
        && s.changes == [Change::GrantKeyword(Keyword::Flash)] && s.cond.is_some()));
    let yard = mine(r#"{"kind":"Any"}"#, "Card", "Graveyard");
    let values = format!(r#"{{"args":{{"objects":{yard},"property":"ManaValue"}},"kind":"CountDistinct"}}"#);
    let refused = judge(&face(&values, 5)).expect("the release is there").expect_err("refuses");
    assert_eq!(refused, ["Expr::CountDistinct"]);
}

/// CR 601.3e: "as though they had flash" goes beside the permission over the top card, and an empty list of effects is
/// none.
#[test]
fn flash_from_the_top_lowers_beside_the_permission() {
    let card = each_turn("Library", "Normal", "null", "null");
    let flash = card.replace(r#""flash":false"#, r#""flash":true"#);
    assert_ne!(card, flash);
    let Some((_, plain)) = the_static(&card) else {
        return;
    };
    let (_, with) = the_static(&flash).expect("the release is there");
    let [top @ Change::PlayFromTop { .. }] = plain.as_slice() else {
        panic!("one permission: {plain:?}");
    };
    let rider = Change::CastEnters {
        tapped: false,
        finality: false,
        plus: false,
        exiled: false,
        heard: false,
        flash: true,
    };
    assert_eq!(with, vec![top.clone(), rider]);
}

/// CR 614.1a: a spell cast from the graveyard by a permission that says so is exiled after.
#[test]
fn spells_from_the_graveyard_that_are_exiled_after_lower() {
    let card = each_turn("Graveyard", "Normal", "null", "null");
    let after = card.replace(r#""into_exile":false"#, r#""into_exile":true"#);
    assert_ne!(card, after);
    let Some((_, plain)) = the_static(&card) else {
        return;
    };
    let (_, with) = the_static(&after).expect("the release is there");
    let rider = Change::CastEnters {
        tapped: false,
        finality: false,
        plus: false,
        exiled: true,
        heard: false,
        flash: false,
    };
    assert_eq!(plain.len(), 1, "{plain:?}");
    assert_eq!(with, vec![plain[0].clone(), rider]);
}
