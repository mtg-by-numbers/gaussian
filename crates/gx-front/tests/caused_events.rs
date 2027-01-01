//! "Whenever a spell or ability causes ..." lowers from the card data (CR 603.2, 608.2): the event itself, and
//! `Cond::Caused` of the event with who controls the cause and what it is. A shape that is not read refuses.
//!
//! The samples are written by hand: no card text.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, PlayerDeed, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::flow::{CausedBy, Cond};

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(card_json),
    }
}

/// An enchantment that has its controller gain 1 life whenever `cause` causes `event`.
fn caused(cause: &str, event: &str) -> Result<(TriggerEvent, Cond), String> {
    lead(&[r#"{"Caused":{"cause":"#, cause, r#","event":"#, event, "}}"].concat())
}

/// The event and its condition of an enchantment that has its controller gain 1 life at `event`.
fn lead(event: &str) -> Result<(TriggerEvent, Cond), String> {
    let s = [
        r#"{"characteristics":{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],
        "mana_cost":[{"Generic":1}],"power_toughness":null},"abilities":[{"kind":"Triggered","args":{
        "announcement":{"modes":null,"targets":[]},"intervening_if":null,
        "limits":{"per_turn":null,"total":null},"event":"#,
        event,
        r#","body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":
        {"kind":"GainLife","args":{"amount":{"kind":"Constant","args":1},
        "players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}}}]}"#,
    ]
    .concat();
    let card = lower::lower(&face_rec(&s)).map_err(|e| format!("{e:?}"))?;
    let [Ability::Triggered { event, body }] = card.abilities.as_slice() else {
        panic!("one trigger: {:?}", card.abilities);
    };
    let Some(Effect::Intervening(Cond::OnEvent(c))) = body.effects.first() else {
        panic!("a condition of the event: {:?}", body.effects);
    };
    Ok((event.clone(), (**c).clone()))
}

const ANY: &str = r#"{"kind":"Any"}"#;
const YOURS: &str =
    r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
const COUNTERED: &str = r#"{"Object":{"event":"Countered","objects":{"kind":"Any"}}}"#;

/// The player event `event` of `players`.
fn player(event: &str, players: &str) -> String {
    [
        r#"{"Player":{"event":""#,
        event,
        r#"","objects":null,"players":"#,
        players,
        "}}",
    ]
    .concat()
}

/// CR 603.2, 701.24a: any player's shuffle, whoever's spell or ability it is.
#[test]
fn a_shuffle_that_anything_causes_lowers() {
    let (event, c) = caused(ANY, &player("Shuffles", r#"{"kind":"All"}"#)).expect("lowers");
    assert_eq!(
        event,
        TriggerEvent::Does(PlayerDeed::Shuffles, PlayerSet::All)
    );
    assert_eq!(c, Cond::Caused(CausedBy::Anyone, None));
}

/// CR 603.2: "causes its controller to shuffle" is a shuffle of the player who controls the cause.
#[test]
fn a_shuffle_its_controller_makes_names_the_events_player() {
    let its = r#"{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventStackObject"}}}"#;
    let (event, c) = caused(ANY, &player("Shuffles", its)).expect("lowers");
    assert_eq!(
        event,
        TriggerEvent::Does(PlayerDeed::Shuffles, PlayerSet::All)
    );
    assert_eq!(c, Cond::Caused(CausedBy::EventPlayer, None));
    assert!(caused(YOURS, &player("Shuffles", its)).is_err());
}

/// CR 701.6a: a spell or ability of yours counters any spell, a copy too.
#[test]
fn a_spell_that_yours_counters_lowers() {
    let (event, c) = caused(YOURS, COUNTERED).expect("lowers");
    assert_eq!(
        event,
        TriggerEvent::Countered {
            players: PlayerSet::All,
            spells: Filter::Any,
        }
    );
    assert_eq!(c, Cond::Caused(CausedBy::You, None));
}

/// CR 603.2, 605.3b: what is described is a spell; one of "a white source" is not read and refuses.
#[test]
fn a_cause_that_is_described_is_a_spell() {
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let white = r#"{"kind":"Color","args":"White"}"#;
    let spell = [
        r#"{"kind":"AllOf","args":[{"kind":"OnStack","args":"Spell"},"#,
        white,
        "]}",
    ]
    .concat();
    let (event, c) = caused(&spell, &player("GainsLife", you)).expect("lowers");
    assert_eq!(
        event,
        TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You))
    );
    let Cond::Caused(CausedBy::Anyone, Some(is)) = c else {
        panic!("a spell of anyone: {c:?}");
    };
    assert!(matches!(*is, Filter::AllOf(ref of) if of.contains(&Filter::Spell)));
    assert!(caused(white, &player("GainsLife", you)).is_err());
}

/// CR 603.2, 701.9a: a discard that a spell or ability of an opponent causes is the discard whatever causes it, and
/// the condition.
#[test]
fn a_discard_an_opponent_causes_lowers_as_the_discard_with_a_cause() {
    let theirs = r#"{"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
    let discard = |kind: &str| {
        [
            r#"{"Discard":{"cards":{"kind":"Any"},"grouping":"Card","kind":"#,
            kind,
            r#","players":{"kind":"One","args":{"kind":"AbilityController"}},"source_only":false}}"#,
        ]
        .concat()
    };
    let inner = [r#"{"CausedBy":"#, theirs, "}"].concat();
    let found = lead(&discard(&inner)).expect("lowers");
    assert_eq!(found, caused(theirs, &discard(r#""Any""#)).expect("lowers"));
    assert_eq!(found.1, Cond::Caused(CausedBy::Opponent, None));
}
