//! The discard event's lowering (#6647; CR 701.9a, 702.29c, 702.29d):
//! `EventSpec::Discard`, one trigger for each card, lowers to
//! `TriggerEvent::Discarded` with its players, whether only a cycled card and
//! whether only its own card; one trigger for all a player's cards and a
//! named cause refuse by name. A scope of every zone around a trigger on its
//! own card's discard is that trigger.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
const ANY: &str = r#"{"kind":"Any"}"#;
const EVERY_ZONE: &str = r#"["Battlefield","Graveyard","Hand","Library","Stack","Exile","Command","Ante"]"#;

/// An enchantment with the one ability `ability`.
fn card(ability: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{ability}]}}"#
    );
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
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

fn discard_event(grouping: &str, kind: &str, players: &str, cards: &str, own: bool) -> String {
    format!(
        r#"{{"Discard":{{"cards":{cards},"grouping":"{grouping}","kind":{kind},"players":{players},"source_only":{own}}}}}"#
    )
}

fn triggered(event: &str) -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},"event":{event},"body":{BODY},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}"#
    )
}

fn scoped(zones: &str, condition: &str, inner: &str) -> String {
    format!(r#"{{"kind":"Scoped","args":{{"ability":{inner},"condition":{condition},"zones":{zones}}}}}"#)
}

/// The lowered trigger event of the card's one ability, or the refusal.
fn event(ability: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ability))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn plain(kind: &str, players: &str, cards: &str, own: bool) -> Result<TriggerEvent, String> {
    event(&triggered(&discard_event("Card", kind, players, cards, own)))
}

/// CR 608.2c, 614.6: a move of the event's cards names no zone they are moved from, so
/// "from your graveyard" cannot be told from no qualifier; it refuses.
#[test]
fn a_move_of_the_discarded_cards_refuses_its_unnamed_zone() {
    let moved = triggered(&discard_event("Player", r#""Any""#, YOU, ANY, false)).replace(
        BODY,
        r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Move","args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"kind":"EventGroup"},"qualifiers":[]}}}}]}"#,
    );
    assert_eq!(
        event(&moved),
        Err("shape:move the event's cards from an unnamed zone".into())
    );
}

fn discarded(players: PlayerSet, cards: Filter, cycled: bool) -> TriggerEvent {
    TriggerEvent::Discarded { players, cards, cycled, by_player: false }
}

/// CR 701.9a, 702.29d: each card you, an opponent or any player discards.
#[test]
fn a_discard_lowers_with_its_players() {
    let you = PlayerSet::One(PlayerRef::You);
    assert_eq!(plain(r#""Any""#, YOU, ANY, false), Ok(discarded(you, Filter::Any, false)));
    let opponents = PlayerSet::Opponents(PlayerRef::You);
    assert_eq!(plain(r#""Any""#, OPPONENTS, ANY, false), Ok(discarded(opponents, Filter::Any, false)));
    assert_eq!(plain(r#""Any""#, r#"{"kind":"All"}"#, ANY, false), Ok(discarded(PlayerSet::All, Filter::Any, false)));
}

/// CR 702.29c: "cycle" asks for the cycling cost; "this card" is the source.
#[test]
fn a_cycle_and_this_card_lower() {
    let you = || PlayerSet::One(PlayerRef::You);
    let me = || Filter::SameObject(ObjRef::Source);
    assert_eq!(plain(r#""Cycling""#, YOU, ANY, false), Ok(discarded(you(), Filter::Any, true)));
    assert_eq!(plain(r#""Cycling""#, YOU, ANY, true), Ok(discarded(you(), me(), true)));
    assert_eq!(plain(r#""Any""#, YOU, ANY, true), Ok(discarded(you(), me(), false)));
    // A test of the card stays in the event, beside "this card".
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let ty = Filter::Type(CardType::Creature);
    assert_eq!(plain(r#""Any""#, YOU, creature, false), Ok(discarded(you(), ty.clone(), false)));
    assert_eq!(plain(r#""Any""#, YOU, creature, true), Ok(discarded(you(), Filter::AllOf(vec![me(), ty]), false)));
}

/// CR 603.2c: `DiscardGrouping::Player` lowers to a `Batch` for `You`, and to one for each player that
/// discards for every player. A discard that an opponent's spell or ability causes is the plain event;
/// its cause is the condition of the trigger (`caused_events`).
#[test]
fn a_grouped_discard_and_a_caused_one() {
    let you = PlayerSet::One(PlayerRef::You);
    let grouped_you = event(&triggered(&discard_event("Player", r#""Any""#, YOU, ANY, false)));
    assert_eq!(
        grouped_you,
        Ok(TriggerEvent::Batch(Box::new(discarded(you, Filter::Any, false))))
    );
    let grouped_all = event(&triggered(&discard_event("Player", r#""Any""#, r#"{"kind":"All"}"#, ANY, false)));
    let (players, cards) = (PlayerSet::All, Filter::Any);
    let each = TriggerEvent::Discarded { players, cards, cycled: false, by_player: true };
    assert_eq!(grouped_all, Ok(TriggerEvent::Batch(Box::new(each))));
    let cause = r#"{"CausedBy":{"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}}"#;
    assert_eq!(plain(cause, YOU, ANY, false), Ok(discarded(you, Filter::Any, false)));
}

/// CR 702.29c: the release scopes "when you cycle this card" to every zone;
/// it lowers as the trigger itself. Any other trigger in that scope, and a
/// scope with a condition, refuse.
#[test]
fn a_scope_of_every_zone_around_its_own_discard_is_the_trigger() {
    let own = triggered(&discard_event("Card", r#""Cycling""#, YOU, ANY, true));
    let want = discarded(PlayerSet::One(PlayerRef::You), Filter::SameObject(ObjRef::Source), true);
    assert_eq!(event(&scoped(EVERY_ZONE, "null", &own)), Ok(want));
    let other = triggered(&discard_event("Card", r#""Cycling""#, YOU, ANY, false));
    assert_eq!(event(&scoped(EVERY_ZONE, "null", &other)), Err("shape:scoped zones".into()));
    let cond = r#"{"kind":"Never"}"#;
    assert_eq!(event(&scoped(EVERY_ZONE, cond, &own)), Err("shape:scoped condition".into()));
    let two = r#"["Graveyard","Hand"]"#;
    assert_eq!(event(&scoped(two, "null", &own)), Err("shape:scoped zones".into()));
}

/// CR 701.9c, 603.7c: a card that returns itself in the next end step comes "from your graveyard",
/// which the release leaves out: the move asks whether the card is there.
#[test]
fn a_discarded_card_that_returns_itself_later_is_taken_out_of_the_graveyard() {
    let source = r#"{"kind":"One","args":{"kind":"Source"}}"#;
    let later = format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Move","args":{{"destination":{{"OwnersHand":{{"counters":[]}}}},"objects":{source},"qualifiers":[]}}}}}}}}]}},"event":{{"Turn":{{"players":{{"kind":"All"}},"point":"EndStepBegins"}}}},"start":"Immediately"}}}}}}}}]}}"#
    );
    let own = discard_event("Card", r#""Any""#, YOU, r#"{"kind":"SameObject","args":{"kind":"Source"}}"#, false);
    let ability = scoped(EVERY_ZONE, "null", &triggered(&own).replace(BODY, &later));
    let c = lower::lower(&card(&ability)).expect("lowers");
    let read = format!("{:?}", c.abilities);
    assert!(read.contains("Graveyard") && read.contains("If"), "{read}");
}
