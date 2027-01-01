//! "Exile target creature. Return it to the battlefield under its owner's
//! control at the beginning of the next end step" is two instructions of the
//! release (a `Move` to exile with result `r`, then a `CreateDelayedTrigger`
//! at the next end step whose body moves the `Transition` of `r` from exile to
//! the battlefield); the delayed lane lowers the pair to the exile and one
//! `Effect::ReturnAtNextEndStep` (CR 603.7, 603.7a, 610.3, 400.7). A delayed
//! trigger of any other start, event, arrival or controller refuses by name;
//! no clause is dropped. Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// "Exile target creature", result 0.
const EXILE: &str = r#"{"kind": "Effect", "args": {"result": 0, "operation": {"kind": "Move", "args": {
    "destination": {"Exile": {"arrival": {"counters": [], "states": []}, "visibility": "FaceUp"}},
    "objects": {"kind": "One", "args": {"kind": "Target", "args": {"index": 0, "slot": 0}}},
    "qualifiers": []}}}}"#;

/// The delayed return of the exiled card, with the knobs a test turns.
fn delayed(start: &str, point: &str, players: &str, arrival: &str, controller: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967294, "operation": {{"kind": "CreateDelayedTrigger", "args": {{
        "body": {{"instructions": [{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "Move", "args": {{
            "destination": {{"Battlefield": {{"arrival": {arrival}, "controller": {controller}}}}},
            "objects": {{"kind": "InZone", "args": {{
                "objects": {{"kind": "Transition", "args": {{"phase": "After", "result": 0}}}},
                "zone": "Exile"}}}},
            "qualifiers": []}}}}}}}}]}},
        "event": {{"Turn": {{"players": {players}, "point": "{point}"}}}},
        "expires": null, "intervening_if": null, "start": "{start}"}}}}}}}}"#
    )
}

const PLAIN: &str = r#"{"controller": null, "counters": [], "states": [], "tapped": false}"#;
const ALL: &str = r#"{"kind": "All"}"#;

fn plain() -> String {
    delayed("Immediately", "EndStepBegins", ALL, PLAIN, r#""Owner""#)
}

/// A sorcery whose one spell ability is `instructions`, one creature target.
fn card(instructions: &[&str]) -> FaceRec {
    let body = instructions.join(",");
    let card = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"], "supertypes": [], "subtypes": [],
                "mana_cost": [{{"Generic": 2}}], "power_toughness": null
            }},
            "abilities": [{{"kind": "Spell", "args": {{
                "announcement": {{"modes": null, "targets": [{{
                    "chooser": null, "constraints": [],
                    "count": {{"Exactly": {{"args": 1, "kind": "Constant"}}}},
                    "distribute": null,
                    "filter": {{"args": "Creature", "kind": "CardType"}},
                    "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
                    "players": null, "slot": 0}}]}},
                "body": {{"instructions": [{body}]}}
            }}}}]
        }}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test Return".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: json(&card),
    }
}

fn effects(instructions: &[&str]) -> Result<Vec<Effect>, String> {
    let card = lower::lower(&card(instructions))?;
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("the card's one ability is a spell");
    };
    Ok(body.effects.clone())
}

fn refused(d: &str) -> String {
    effects(&[EXILE, d]).expect_err("a shape the lane does not lower refuses")
}

/// CR 603.7, 610.3: the exile, then the return of what it moved, at the next
/// end step under the owner's control.
#[test]
fn exile_then_return_at_the_next_end_step() {
    let got = effects(&[EXILE, &plain()]);
    let exile = Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile);
    let back = Effect::ReturnAtNextEndStep {
        set: ObjSet::Moved(0),
        under_owner: true,
    };
    assert_eq!(got, Ok(vec![exile, back]));
}

/// CR 603.7: immediate returns at another step/seat lower to a held
/// `DelayedTrigger`; `NextTurn` at end step still refuses.
#[test]
fn a_return_at_another_point_lowers_or_refuses() {
    use gx_ir::ability::{Step, TriggerEvent};
    use gx_ir::filter::{PlayerRef, PlayerSet};
    let one = r#"{"args": {"kind": "AbilityController"}, "kind": "One"}"#;
    let mine = delayed("Immediately", "EndStepBegins", one, PLAIN, r#""Owner""#);
    let got = effects(&[EXILE, &mine]).expect("your next end step return lowers");
    assert!(matches!(&got[1], Effect::DelayedTrigger(d)
        if d.event == TriggerEvent::Step { step: Step::End, players: PlayerSet::One(PlayerRef::You) }
        && d.once && d.next && d.hold == Some(ObjSet::Moved(0))));
    let upkeep = delayed("Immediately", "UpkeepBegins", ALL, PLAIN, r#""Owner""#);
    let got = effects(&[EXILE, &upkeep]).expect("next upkeep return lowers");
    assert!(matches!(&got[1], Effect::DelayedTrigger(d)
        if d.event == TriggerEvent::Step { step: Step::Upkeep, players: PlayerSet::All }
        && d.once && d.next && d.hold == Some(ObjSet::Moved(0))));
    let later = delayed("NextTurn", "EndStepBegins", ALL, PLAIN, r#""Owner""#);
    assert!(refused(&later).starts_with("shape:delayed return"));
}

/// CR 400.7: tapped, under-your-control, and +1/+1 counter returns lower to
/// held `DelayedTrigger`; unknown counter shapes still refuse.
#[test]
fn a_changed_arrival_or_controller_lowers_or_refuses() {
    use gx_ir::effect::Counter;
    let tapped = r#"{"controller": null, "counters": [], "states": [], "tapped": true}"#;
    let d = delayed("Immediately", "EndStepBegins", ALL, tapped, r#""Owner""#);
    let got = effects(&[EXILE, &d]).expect("tapped return lowers");
    assert!(matches!(&got[1], Effect::DelayedTrigger(d) if d.hold == Some(ObjSet::Moved(0))));
    let plus_one = r#"{"controller": null, "counters": [[{"PowerToughness": [1, 1]}, {"args": 1, "kind": "Constant"}]], "states": [], "tapped": false}"#;
    let d = delayed("Immediately", "EndStepBegins", ALL, plus_one, r#""Owner""#);
    let got = effects(&[EXILE, &d]).expect("counter return lowers");
    assert!(matches!(&got[1], Effect::DelayedTrigger(d)
        if d.hold == Some(ObjSet::Moved(0))
        && d.body.effects == [Effect::PutWithCounter { set: ObjSet::Held, counter: Counter::PlusOne }]));
    let counter = r#"{"controller": null, "counters": [{"x": 1}], "states": [], "tapped": false}"#;
    let d = delayed("Immediately", "EndStepBegins", ALL, counter, r#""Owner""#);
    assert!(effects(&[EXILE, &d]).is_err());
    let d = delayed(
        "Immediately",
        "EndStepBegins",
        ALL,
        PLAIN,
        r#"{"Player": {"kind": "AbilityController"}}"#,
    );
    let got = effects(&[EXILE, &d]).expect("under your control return lowers");
    assert!(matches!(&got[1], Effect::DelayedTrigger(d) if d.hold == Some(ObjSet::Moved(0))));
}

/// CR 608.2c: a delayed return of a result no earlier exile made refuses.
#[test]
fn a_return_of_no_exile_refuses() {
    let got = effects(&[&plain()]);
    assert!(
        got.expect_err("no exile")
            .starts_with("shape:delayed return")
    );
}

/// CR 111.1, 603.7c, 701.21a: `CreateTokens` then next-end-step delayed
/// sacrifice/exile of `Created(0)` lowers to `DelayedTrigger` holding `Created(0)`
/// with `ObjSet::Held` in the delayed body.
#[test]
fn create_tokens_then_delayed_sacrifice_or_exile_holds_created() {
    let make = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"CreateTokens","args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"kind":"One","args":{"kind":"AbilityController"}},"tokens":[{"amount":{"kind":"Constant","args":1},"recipe":{"Defined":{"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["Red"],"name":"FromSubtypes","power_toughness":[{"kind":"Constant","args":2},{"kind":"Constant","args":1}],"subtypes":["Elemental"],"supertypes":[]}},"words":"CreatingEffect"}]}}}}"#;
    let delay = |op: &str| format!(r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{op}}}}}]}} ,"event":{{"Turn":{{"players":{{"kind":"All"}},"point":"EndStepBegins"}}}},"expires":null,"intervening_if":null,"start":"Immediately"}}}}}}}}"#);
    let sac = delay(r#"{"kind":"Sacrifice","args":{"choose":null,"objects":{"kind":"Created","args":0},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#);
    let exile = delay(r#"{"kind":"Move","args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"kind":"Created","args":0},"qualifiers":[]}}"#);
    let got = effects(&[make, &sac]).expect("created token delayed sacrifice lowers");
    assert!(matches!(&got[1], Effect::DelayedTrigger(d) if d.next && d.once && d.hold == Some(ObjSet::Created(0))
        && matches!(d.body.effects.as_slice(), [Effect::Sacrifice { set: ObjSet::Held, one: false, .. }])));
    let got = effects(&[make, &exile]).expect("created token delayed exile lowers");
    assert!(matches!(&got[1], Effect::DelayedTrigger(d) if d.hold == Some(ObjSet::Created(0))
        && d.body.effects == [Effect::Move(ObjSet::Held, Destination::Exile)]));
}

/// CR 603.7a, 603.7b, 603.7c: generic `DelayedStart::Immediately` lowers for
/// any supported event, `null` or `EndOfTurn` expiry, held creating target,
/// held exiled card (any arrival/step), held created tokens on non-end events,
/// and event-targeted triggers.
#[test]
fn generic_immediate_delayed_triggers_lower() {
    use gx_ir::ability::{Step, TriggerEvent};
    use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let draw = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{you}}}}}}}}}"#
    );
    let make_cdt = |ev: &str, exp: &str, body_ins: &str| {
        format!(
            r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{body_ins}]}} ,"event":{ev},"expires":{exp},"intervening_if":null,"start":"Immediately"}}}}}}}}"#
        )
    };
    // 1. Your next upkeep (plain, no expiry).
    let upk_you = format!(r#"{{"Turn":{{"players":{you},"point":"UpkeepBegins"}}}}"#);
    let got = effects(&[&make_cdt(&upk_you, "null", &draw)]).expect("your next upkeep lowers");
    assert!(matches!(&got[0], Effect::DelayedTrigger(d)
        if d.event == TriggerEvent::Step { step: Step::Upkeep, players: PlayerSet::One(PlayerRef::You) }
        && d.once && d.next && d.subject.is_none() && d.hold.is_none()));

    // 2. Beginning of combat this turn (`expires: EndOfTurn`).
    let combat = r#"{"Turn":{"players":{"kind":"All"},"point":"CombatBegins"}}"#;
    let got = effects(&[&make_cdt(combat, r#""EndOfTurn""#, &draw)]).expect("combat this turn lowers");
    assert!(matches!(&got[0], Effect::DelayedTrigger(d)
        if d.event == TriggerEvent::Step { step: Step::BeginCombat, players: PlayerSet::All }
        && d.once && !d.next && d.subject.is_none() && d.hold.is_none()));

    // 3. Held creating target (`One(Target(0))` sacrificed at next end step).
    let sac_tgt = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Sacrifice","args":{{"choose":null,"objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}},"players":{you}}}}}}}}}"#
    );
    let end_all = r#"{"Turn":{"players":{"kind":"All"},"point":"EndStepBegins"}}"#;
    let got = effects(&[&make_cdt(end_all, "null", &sac_tgt)]).expect("held target lowers");
    assert!(matches!(&got[0], Effect::DelayedTrigger(d)
        if d.once && d.next && d.hold == Some(ObjSet::One(ObjRef::Target(0)))
        && matches!(d.body.effects.as_slice(), [Effect::Sacrifice { set: ObjSet::Held, one: false, .. }])));

    // 4. Named creating target in event (`LeavesBattlefield(SameObject(Target(0)))`).
    let leaves_tgt = r#"{"Object":{"event":"LeavesBattlefield","objects":{"kind":"SameObject","args":{"kind":"Target","args":{"index":0,"slot":0}}}}}"#;
    let got = effects(&[&make_cdt(leaves_tgt, "null", &draw)]).expect("named event target lowers");
    assert!(matches!(&got[0], Effect::DelayedTrigger(d)
        if d.event == TriggerEvent::Leaves(Filter::Any) && d.subject == Some(gx_ir::ability::Followed::Target(0)) && d.once && d.next && d.hold.is_none()));
}
