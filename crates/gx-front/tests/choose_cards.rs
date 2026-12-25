//! Choosing cards of a player's own hand or graveyard and moving them
//! (`gx_front::lower::lanes::m1_t15`, CR 608.2d, 400.3, 609.3): `ChooseObjects`
//! over the chooser's hand or graveyard plus `Move(Selected)` lowers to
//! `Effect::ChooseCards`. All samples are hand-written JSON in the parser's
//! shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{ChooseCards, Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// `template` with each `@name@` placeholder replaced by its value.
fn fill(template: &str, pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .fold(template.to_string(), |s, (k, v)| s.replace(k, v))
}

const CHOOSE: &str = r#"{"kind":"Effect","args":{"result":@result@,"operation":{"kind":"ChooseObjects","args":{"player":@player@,"objects":@objects@,"count":@count@,"constraints":[]}}}}"#;
const MOVE: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Move","args":{"objects":{"kind":"Selected","args":@selected@},"destination":@dest@,"qualifiers":[]}}}}"#;
/// A `Zone` `Card` set of `@zone@` of the players `@players@`, filter `@filter@`.
const CARDS: &str = r#"{"kind":"Zone","args":{"kind":"Card","filter":@filter@,"scope":{"Players":{"players":{"kind":"One","args":@players@},"zone":"@zone@"}}}}"#;
const BATTLEFIELD: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":@tapped@},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
const HAND_DEST: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const EXILE: &str = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const TOP: &str = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Top"}}"#;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
const ANY: &str = r#"{"kind":"Any"}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

fn choose(player: &str, objects: &str, count: &str, result: u32) -> String {
    let n = result.to_string();
    fill(
        CHOOSE,
        &[
            ("@player@", player),
            ("@objects@", objects),
            ("@count@", count),
            ("@result@", &n),
        ],
    )
}

fn mv(selected: u32, dest: &str) -> String {
    let n = selected.to_string();
    fill(MOVE, &[("@selected@", &n), ("@dest@", dest)])
}

fn cards(players: &str, zone: &str, filter: &str) -> String {
    fill(
        CARDS,
        &[
            ("@players@", players),
            ("@zone@", zone),
            ("@filter@", filter),
        ],
    )
}

fn count(kind: &str, n: u32) -> String {
    format!(r#"{{"{kind}":{{"kind":"Constant","args":{n}}}}}"#)
}

fn body(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let b = json(&format!(
        r#"{{"instructions":[{}]}}"#,
        instructions.join(",")
    ));
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

fn one(effects: Result<Vec<Effect>, String>) -> ChooseCards {
    let Ok(effects) = effects else {
        panic!("the pair lowers: {effects:?}");
    };
    let [Effect::ChooseCards(x)] = effects.as_slice() else {
        panic!("one ChooseCards, got {effects:?}");
    };
    (**x).clone()
}

fn zone_set(zone: Zone, player: PlayerRef, filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone,
        players: Some(PlayerSet::One(player)),
        filter,
    }
}

/// CR 608.2d, 400.3: "return a creature card from your graveyard to your
/// hand" is one `ChooseCards` of one card of your graveyard to your hand.
#[test]
fn a_card_of_your_graveyard_to_your_hand_lowers() {
    let got = one(body(&[
        choose(
            YOU,
            &cards(YOU, "Graveyard", CREATURE),
            &count("AsManyAsCan", 1),
            0,
        ),
        mv(0, HAND_DEST),
    ]));
    assert_eq!(got.player, PlayerRef::You);
    assert_eq!(
        got.set,
        zone_set(
            Zone::Graveyard,
            PlayerRef::You,
            Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)])
        )
    );
    assert_eq!((got.n, got.upto), (1, false));
    assert_eq!(got.to, Some(Destination::Hand));
}

/// CR 608.2d: "target opponent exiles two cards from their hand": the target
/// chooses among their own hand.
#[test]
fn a_target_player_exiles_cards_of_their_hand() {
    let got = one(body(&[
        choose(
            TARGET,
            &cards(TARGET, "Hand", ANY),
            &count("AsManyAsCan", 2),
            0,
        ),
        mv(0, EXILE),
    ]));
    assert_eq!(got.player, PlayerRef::Target(0));
    assert_eq!((got.n, got.upto), (2, false));
    assert_eq!(got.to, Some(Destination::Exile));
}

/// "Up to two" keeps its `upto`, and a put onto the battlefield is `to: None`
/// with the arrival's tapped flag (CR 110.2a, 614.1d).
#[test]
fn up_to_and_onto_the_battlefield_lower() {
    let tapped = fill(BATTLEFIELD, &[("@tapped@", "true")]);
    let got = one(body(&[
        choose(
            YOU,
            &cards(YOU, "Graveyard", CREATURE),
            &count("UpTo", 2),
            0,
        ),
        mv(0, &tapped),
    ]));
    assert_eq!((got.n, got.upto), (2, true));
    assert_eq!((got.to, got.tapped), (None, true));
    let got = one(body(&[
        choose(YOU, &cards(YOU, "Hand", ANY), &count("Exactly", 1), 0),
        mv(0, TOP),
    ]));
    assert_eq!(got.to, Some(Destination::LibraryTop));
    // CR 608.2d, 400.3: "put a card from your hand on top of your library"
    // (`AsManyAsCan(1)` to a non-battlefield destination) also lowers to `ChooseCards`.
    let got = one(body(&[
        choose(YOU, &cards(YOU, "Hand", ANY), &count("AsManyAsCan", 1), 0),
        mv(0, TOP),
    ]));
    assert_eq!((got.n, got.upto), (1, false));
    assert_eq!(got.to, Some(Destination::LibraryTop));
}

/// Every shape it does not take keeps its refusal: another player's cards, a
/// battlefield put chosen by another player, two choices of cards in a row,
/// and a count that is not a constant.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let x = r#"{"UpTo":{"kind":"X"}}"#;
    let plain = fill(BATTLEFIELD, &[("@tapped@", "false")]);
    let a = count("AsManyAsCan", 1);
    for (label, got) in [
        (
            "your chooser, their hand",
            body(&[
                choose(YOU, &cards(TARGET, "Hand", ANY), &a, 0),
                mv(0, EXILE),
            ]),
        ),
        (
            "their put from a hand onto your battlefield",
            body(&[
                choose(TARGET, &cards(TARGET, "Hand", ANY), &a, 0),
                mv(0, &plain),
            ]),
        ),
        (
            "two choices in a row",
            body(&[
                choose(YOU, &cards(YOU, "Graveyard", CREATURE), &a, 0),
                mv(0, HAND_DEST),
                choose(YOU, &cards(YOU, "Graveyard", ANY), &a, 1),
                mv(1, HAND_DEST),
            ]),
        ),
        (
            "a count of X",
            body(&[
                choose(YOU, &cards(YOU, "Graveyard", ANY), x, 0),
                mv(0, HAND_DEST),
            ]),
        ),
    ] {
        // Refused, or the plain pick of `pick_set.rs`.
        let plain = matches!(got.as_deref(), Ok([Effect::Pick(_), ..]));
        assert!(got.is_err() || plain, "{label}: {got:?}");
    }
}

const CREATE: &str = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"CreateTokens","args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"kind":"One","args":{"kind":"AbilityController"}},"tokens":[{"amount":{"kind":"Constant","args":1},"recipe":{"Defined":{"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":[],"name":"FromSubtypes","power_toughness":[{"kind":"Constant","args":1},{"kind":"Constant","args":1}],"subtypes":["Thopter"],"supertypes":[]}},"words":"CreatingEffect"}]}}}}"#;
const CHOOSE_CREATED: &str = r#"{"kind":"Effect","args":{"result":1,"operation":{"kind":"ChooseObjects","args":{"constraints":[],"count":{"AsManyAsCan":{"kind":"Constant","args":1}},"objects":{"kind":"Created","args":0},"player":{"kind":"AbilityController"}}}}}"#;
const ATTACH: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Attach","args":{"attachments":{"kind":"One","args":{"kind":"Source"}},"host":{"kind":"Result","args":{"index":0,"phase":"After","result":1}}}}}}"#;

/// CR 701.3a, 111.1: "create a token, then attach this Equipment to it" is
/// one `CreateTokenAndAttach`; without the attach the choice keeps refusing.
#[test]
fn create_a_token_then_attach_this_to_it_lowers() {
    let got = body(&[CREATE.into(), CHOOSE_CREATED.into(), ATTACH.into()]);
    let Ok(effects) = got else {
        panic!("the triple lowers: {got:?}");
    };
    assert!(
        matches!(effects.as_slice(), [Effect::CreateTokenAndAttach(_)]),
        "{effects:?}"
    );
    let got = body(&[CREATE.into(), CHOOSE_CREATED.into()]);
    assert!(got.is_err(), "{got:?}");
}

/// CR 608.2d, 400.3: "put a creature card from your hand or graveyard onto the
/// battlefield" is one `ChooseCards` over the union of the two zones, not two
/// choices; a pair whose zones are another player's keeps its refusal.
#[test]
fn a_card_of_your_hand_or_graveyard_lowers_to_one_choice() {
    let both = |a: &str, b: &str, p: &str| {
        format!(
            r#"{{"kind":"Union","args":[{},{}]}}"#,
            cards(p, a, CREATURE),
            cards(p, b, CREATURE)
        )
    };
    let tapped = fill(BATTLEFIELD, &[("@tapped@", "true")]);
    let got = one(body(&[
        choose(
            YOU,
            &both("Hand", "Graveyard", YOU),
            &count("AsManyAsCan", 1),
            0,
        ),
        mv(0, &tapped),
    ]));
    let creature = Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]);
    assert_eq!(
        got.set,
        ObjSet::Union(vec![
            zone_set(Zone::Hand, PlayerRef::You, creature.clone()),
            zone_set(Zone::Graveyard, PlayerRef::You, creature),
        ])
    );
    assert_eq!((got.n, got.upto, got.to, got.tapped), (1, false, None, true));
    // Another player's two zones, or two hands, are not "your hand or graveyard".
    for set in [
        both("Hand", "Graveyard", TARGET),
        both("Hand", "Hand", YOU),
    ] {
        let r = body(&[
            choose(YOU, &set, &count("AsManyAsCan", 1), 0),
            mv(0, &tapped),
        ]);
        assert!(r.is_err(), "{set} must refuse, got {r:?}");
    }
}

/// CR 303.4h, 608.2d: "put an Aura or Equipment card from your hand or graveyard
/// onto the battlefield attached to this" is one `ChooseCards` over the union of
/// the two zones arriving attached to the source; any other state, or another
/// controller's arrival, keeps its refusal.
#[test]
fn a_card_of_your_hand_or_graveyard_enters_attached_to_the_source() {
    let both = format!(
        r#"{{"kind":"Union","args":[{},{}]}}"#,
        cards(YOU, "Hand", ANY),
        cards(YOU, "Graveyard", ANY)
    );
    let attached = |state: &str, who: &str| {
        format!(
            r#"{{"Battlefield":{{"arrival":{{"controller":null,"counters":[],"states":[{state}],"tapped":false}},"controller":{{"Player":{who}}}}}}}"#
        )
    };
    let host = r#"{"AttachedTo":{"kind":"Source"}}"#;
    let got = one(body(&[
        choose(YOU, &both, &count("AsManyAsCan", 1), 0),
        mv(0, &attached(host, YOU)),
    ]));
    assert_eq!(
        got.to,
        Some(Destination::BattlefieldAttached(
            gx_front::ir::filter::ObjRef::Source
        ))
    );
    assert_eq!((got.n, got.upto, got.tapped), (1, false, false));
    // Attached to the target, or under another player's control: refused.
    for dest in [
        attached(r#"{"AttachedTo":{"kind":"Target","args":{"index":0,"slot":0}}}"#, YOU),
        attached(host, r#"{"kind":"TargetPlayer"}"#),
        attached(&format!("{host},{host}"), YOU),
    ] {
        let r = body(&[
            choose(YOU, &both, &count("AsManyAsCan", 1), 0),
            mv(0, &dest),
        ]);
        assert!(r.is_err(), "{dest} must refuse, got {r:?}");
    }
}
