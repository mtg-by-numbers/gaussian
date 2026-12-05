//! "Exile the top N cards of your library. You may play them <until>" is two
//! instructions of the release (a `Move` of a `Take` from the top of the
//! controller's library to exile, then a `PlayPermission` over its result);
//! the impulse lane lowers the pair to one `Library::ExilePlayable` (CR 406.1,
//! 601.2, 305.1, 611.2a). A permission for another action, another origin,
//! another set of cards or another duration refuses by name; no clause is
//! dropped. Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::library::{Library, PlayUntil};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The exile instruction: the top `n` cards of the controller's library,
/// face up, result 0.
fn exile(n: u32) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 0, "operation": {{"kind": "Move", "args": {{
            "destination": {{"Exile": {{"arrival": {{"counters": [], "states": []}}, "visibility": "FaceUp"}}}},
            "objects": {{"kind": "Take", "args": {{
                "count": {{"args": {n}, "kind": "Constant"}},
                "from": "Top",
                "objects": {{"kind": "Zone", "args": {{
                    "filter": {{"kind": "Any"}},
                    "kind": "Card",
                    "scope": {{"Players": {{"players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}, "zone": "Library"}}}}
                }}}}
            }}}},
            "qualifiers": []
        }}}}}}}}"#
    )
}

/// The permission instruction over result 0.
fn permit(action: &str, cards: &str, origin: &str, duration: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "CreateContinuousEffect", "args": {{
            "affected": {{"Players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}}},
            "changes": [{{"kind": "PlayerRule", "args": {{"PlayPermission": {{
                "action": "{action}",
                "cards": {cards},
                "filter": {{"kind": "Any"}},
                "origins": ["{origin}"]
            }}}}}}],
            "duration": {duration},
            "evaluation": "LiveObjects",
            "source": {{"kind": "Source"}}
        }}}}}}}}"#
    )
}

const ONE: &str = r#"{"args": {"args": {"index": 0, "phase": "After", "result": 0}, "kind": "Result"}, "kind": "One"}"#;
const MANY: &str = r#"{"args": {"phase": "After", "result": 0}, "kind": "Transition"}"#;
const THIS_TURN: &str = r#""EndOfTurn""#;
const NEXT_TURN: &str = r#"{"UntilEndOfNextTurn": {"kind": "AbilityController"}}"#;
const END_STEP: &str = r#"{"UntilNext": {"players": {"args": {"kind": "AbilityController"}, "kind": "One"}, "point": "EndStepBegins"}}"#;

/// An artifact whose one spell-like ability is `instructions`: an upkeep
/// trigger.
fn card(instructions: &[String]) -> FaceRec {
    let body = instructions.join(",");
    let card = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Artifact"], "supertypes": [], "subtypes": [],
                "mana_cost": [{{"Generic": 2}}], "power_toughness": null
            }},
            "abilities": [{{"kind": "Triggered", "args": {{
                "announcement": {{"modes": null, "targets": []}},
                "body": {{"instructions": [{body}]}},
                "event": {{"Turn": {{"players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}, "point": "UpkeepBegins"}}}},
                "intervening_if": null,
                "limits": {{"per_turn": null, "total": null}}
            }}}}]
        }}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test Engine".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        card: json(&card),
    }
}

fn effects(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let card = lower::lower(&card(instructions))?;
    let Ability::Triggered { body, .. } = &card.abilities[0] else {
        panic!("the card's one ability is triggered");
    };
    Ok(body.effects.clone())
}

fn impulse(n: i32, until: PlayUntil) -> Vec<Effect> {
    vec![Effect::Library(Box::new(Library::ExilePlayable {
        player: PlayerRef::You,
        n: Num::Fixed(n),
        choose_one: false,
        until,
    }))]
}

/// CR 406.1, 601.2: exile the top card; you may play it this turn.
#[test]
fn one_card_this_turn() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", THIS_TURN)]);
    assert_eq!(got, Ok(impulse(1, PlayUntil::ThisTurn)));
}

/// CR 611.2a: "until the end of your next turn" over several cards.
#[test]
fn several_cards_until_the_end_of_your_next_turn() {
    let got = effects(&[exile(2), permit("Either", MANY, "Exile", NEXT_TURN)]);
    assert_eq!(got, Ok(impulse(2, PlayUntil::EndOfYourNextTurn)));
}

/// CR 513.1: "until your next end step".
#[test]
fn until_your_next_end_step() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", END_STEP)]);
    assert_eq!(got, Ok(impulse(1, PlayUntil::YourNextEndStep)));
}

/// Casting only is not "play": a permission for another action refuses.
#[test]
fn another_action_refuses() {
    let got = effects(&[exile(1), permit("CastSpell", ONE, "Exile", THIS_TURN)]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse permission"));
}

/// Another origin zone is not the exile the cards went to.
#[test]
fn another_origin_refuses() {
    let got = effects(&[exile(1), permit("Either", ONE, "Graveyard", THIS_TURN)]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse permission"));
}

/// A duration this lane does not read refuses by shape, never silently.
#[test]
fn another_duration_refuses() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", r#""Indefinite""#)]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse permission"));
}

/// An exile with no permission after it stays refused by the kind it uses.
#[test]
fn an_exile_without_a_permission_refuses() {
    let got = effects(&[exile(1)]);
    assert_eq!(got.err().as_deref(), Some("ObjectSet::Take"));
}

/// A later instruction that reads the exiled cards is a clause this lane
/// does not lower: refused by name, not dropped.
#[test]
fn a_later_read_of_the_result_refuses() {
    let got = effects(&[
        exile(1),
        permit("Either", ONE, "Exile", THIS_TURN),
        permit("Either", ONE, "Exile", THIS_TURN),
    ]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse result"));
}
