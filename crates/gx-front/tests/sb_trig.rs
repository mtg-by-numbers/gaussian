//! Two trigger events lowered by the `sb_trig` lane (sb-run4). "Whenever you
//! cast a spell that targets this creature" (heroic; CR 601.2, 115.9b): the
//! release's `TargetsAny(Objects(set))` spell filter, alone or in a top-level
//! `AllOf`, lowers to `TriggerEvent::CastTargeting` with the rest of the spell
//! filter and the targets' filter; a player target, a `TargetsAny` under
//! `AnyOf`, or two of them refuse. "When this creature is turned face up"
//! (CR 708.8) lowers to `TriggerEvent::TurnedFaceUp`.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const THIS: &str = r#"{"kind":"TargetsAny","args":{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}}}"#;
const CREATURE_YOU_CONTROL: &str = r#"{"kind":"TargetsAny","args":{"kind":"Objects","args":{"kind":"Zone","args":{"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}}"#;
const A_PLAYER: &str = r#"{"kind":"TargetsAny","args":{"kind":"Players","args":{"kind":"One","args":{"kind":"AbilityController"}}}}"#;
const AURA: &str = r#"{"kind":"Subtype","args":"Aura"}"#;

/// The cast event spec of a spell passing `spells`.
fn cast(spells: &str) -> String {
    format!(r#"{{"Spell":{{"event":"Cast","players":{YOU},"spells":{spells}}}}}"#)
}

/// The turned-face-up event spec of an object passing `objects`.
fn face_up(objects: &str) -> String {
    format!(r#"{{"Object":{{"event":"TurnsFaceUp","objects":{objects}}}}}"#)
}

/// A triggered ability waiting for `event` that draws a card.
fn triggered(event: &str) -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"event":{event},"intervening_if":null,"limits":{{"per_turn":null,"total":null}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}}}}}}"#
    )
}

/// A creature with the one ability `ability`.
fn card(ability: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}],"power_toughness":[2,2]}},"abilities":[{ability}]}}"#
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

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(&triggered(ev)))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

/// CR 115.9b: heroic is a cast by you of any spell with this object among
/// its targets.
#[test]
fn heroic_lowers_to_a_cast_that_targets_this() {
    assert_eq!(
        event(&cast(THIS)),
        Ok(TriggerEvent::CastTargeting {
            players: you(),
            spells: Filter::Any,
            targets: Filter::SameObject(ObjRef::Source),
        })
    );
}

/// "An Aura spell that targets this creature": the rest of the `AllOf` stays
/// the spell filter.
#[test]
fn the_rest_of_an_all_of_is_the_spell_filter() {
    let spells = format!(r#"{{"kind":"AllOf","args":[{AURA},{THIS}]}}"#);
    assert_eq!(
        event(&cast(&spells)),
        Ok(TriggerEvent::CastTargeting {
            players: you(),
            spells: Filter::Subtype("Aura".into()),
            targets: Filter::SameObject(ObjRef::Source),
        })
    );
}

/// "A spell that targets a creature you control": a battlefield set's filter.
#[test]
fn a_battlefield_set_is_a_battlefield_filter() {
    let Ok(TriggerEvent::CastTargeting { targets, .. }) = event(&cast(CREATURE_YOU_CONTROL)) else {
        panic!("cast targeting expected");
    };
    assert_eq!(
        targets,
        Filter::AllOf(vec![
            Filter::Zone(Zone::Battlefield),
            Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                ]),
            ]),
        ])
    );
}

/// A player target, one under `AnyOf`, and two targets tests keep refusing.
#[test]
fn other_spell_target_shapes_refuse() {
    assert!(matches!(
        event(&cast(A_PLAYER)),
        Ok(TriggerEvent::Cast {
            spells: Filter::HasTargetPlayer(Some(Relation::You)),
            ..
        })
    ));
    let any_of = format!(r#"{{"kind":"AnyOf","args":[{AURA},{THIS}]}}"#);
    assert!(matches!(
        event(&cast(&any_of)),
        Ok(TriggerEvent::Cast {
            spells: Filter::AnyOf(_),
            ..
        })
    ));
    let twice = format!(r#"{{"kind":"AllOf","args":[{THIS},{CREATURE_YOU_CONTROL}]}}"#);
    assert_eq!(
        event(&cast(&twice)),
        Err("shape:spell targets twice".into())
    );
}

/// CR 708.8: "when this creature is turned face up".
#[test]
fn turned_face_up_lowers_with_its_object_filter() {
    let this = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
    assert_eq!(
        event(&face_up(this)),
        Ok(TriggerEvent::TurnedFaceUp(Filter::SameObject(
            ObjRef::Source
        )))
    );
    assert_eq!(
        event(&face_up(r#"{"kind":"Any"}"#)),
        Ok(TriggerEvent::TurnedFaceUp(Filter::Any))
    );
    // CR 708.8: a redundant top-level State("FaceDown") on a TurnsFaceUp trigger
    // is stripped (TurnFaceUp clears FACE_DOWN before triggers observe it), while
    // other conjuncts stay intact.
    let fd_you = r#"{"kind":"AllOf","args":[{"kind":"State","args":"FaceDown"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;
    assert_eq!(
        event(&face_up(fd_you)),
        Ok(TriggerEvent::TurnedFaceUp(Filter::Controller(
            gx_ir::filter::Relation::You
        )))
    );
    // Negated State("FaceDown") is not stripped.
    let not_fd = r#"{"kind":"Not","args":{"kind":"State","args":"FaceDown"}}"#;
    assert_eq!(
        event(&face_up(not_fd)),
        Ok(TriggerEvent::TurnedFaceUp(Filter::Not(Box::new(
            Filter::FaceDown
        ))))
    );
}

/// CR 601.2, 115.9b: uncounted `SpellTargeting` lowers; counted refuses.
#[test]
fn spell_targeting_event_lowers_uncounted_and_refuses_counted() {
    let opp_c = r#"{"kind":"Zone","args":{"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}"#;
    let ev = format!(r#"{{"SpellTargeting":{{"count":null,"players":{YOU},"spells":{AURA},"targets":{opp_c}}}}}"#);
    let Ok(TriggerEvent::CastTargeting { players, spells, targets }) = event(&ev) else { panic!() };
    assert_eq!((players, spells), (you(), Filter::Subtype("Aura".into())));
    assert!(format!("{targets:?}").contains("Opponent"));
    let counted = format!(r#"{{"SpellTargeting":{{"count":["GreaterOrEqual",{{"kind":"Constant","args":1}}],"players":{YOU},"spells":{{"kind":"Any"}},"targets":null}}}}"#);
    assert_eq!(event(&counted), Err("EventSpec::SpellTargeting".into()));
}

const SINGLE: &str = r#"{"kind":"OnStack","args":"SingleTarget"}"#;

/// CR 115.9b, 707.10: "a spell that targets only a single creature you
/// control" lowers to the exactly-one-target cast event, with the rest of the
/// `AllOf` as the spell filter; without the single-target member it stays
/// `CastTargeting`, and a lone single-target member refuses.
#[test]
fn only_a_single_target_lowers_to_its_own_event() {
    let spells = format!(r#"{{"kind":"AllOf","args":[{SINGLE},{AURA},{CREATURE_YOU_CONTROL}]}}"#);
    let Ok(TriggerEvent::CastTargetingOnly { players, spells, targets }) = event(&cast(&spells)) else {
        panic!("cast targeting only expected: {:?}", event(&cast(&spells)));
    };
    assert_eq!((players, spells), (you(), Filter::Subtype("Aura".into())));
    assert!(format!("{targets:?}").contains("Creature"));
    let alone = format!(r#"{{"kind":"AllOf","args":[{SINGLE},{AURA}]}}"#);
    assert!(matches!(
        event(&cast(&alone)),
        Ok(TriggerEvent::Cast {
            spells: Filter::AllOf(_),
            ..
        })
    ));
    let twice = format!(r#"{{"kind":"AllOf","args":[{SINGLE},{THIS},{THIS}]}}"#);
    assert_eq!(event(&cast(&twice)), Err("shape:spell targets twice".into()));
}

/// CR 708.7: "whenever you turn a permanent face up" names who does it, and no kind of permanent.
#[test]
fn a_player_who_turns_a_permanent_face_up_lowers() {
    let ev = |objects: &str| {
        format!(
            r#"{{"Player":{{"event":"TurnsFaceUp","objects":{objects},"players":{YOU}}}}}"#
        )
    };
    assert_eq!(
        event(&ev(r#"{"kind":"Any"}"#)),
        Ok(TriggerEvent::TurnsFaceUp {
            players: you(),
            objects: Filter::Any,
        })
    );
    assert!(event(&ev(r#"{"kind":"CardType","args":"Creature"}"#)).is_err());
}

/// CR 702.170a, 113.6b: "when this card becomes plotted" works in every zone, so its scope says nothing;
/// a scope of exile alone stays one.
#[test]
fn a_plotted_trigger_of_every_zone_has_no_scope() {
    let lower = |zones: &str| {
        let this = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
        let event = format!(r#"{{"Object":{{"event":"Plotted","objects":{this}}}}}"#);
        let body = r#"{"instructions":[{"kind":"Effect","args":{"result":0,"operation":{"kind":"Draw","args":{"player":{"kind":"AbilityController"},"count":{"kind":"Constant","args":1}}}}}]}"#;
        let inner = format!(r#"{{"kind":"Triggered","args":{{"event":{event},"body":{body}}}}}"#);
        let x = format!(r#"{{"zones":[{zones}],"ability":{inner}}}"#);
        gx_front::lower::discard::own_scope(&json::parse(x.as_bytes()).expect("json"))
    };
    let every = r#""Battlefield","Graveyard","Hand","Library","Stack","Exile","Command","Ante""#;
    let Some(got) = lower(every) else {
        panic!("a scope of every zone is the trigger's own");
    };
    // The answer is the trigger's, never one about its zones.
    assert!(!matches!(got, Err(ref r) if r.contains("scoped")), "{got:?}");
    assert!(lower(r#""Exile""#).is_none());
}

/// CR 702.170a: "when this card becomes plotted".
#[test]
fn a_card_that_becomes_plotted_lowers() {
    let this = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
    assert_eq!(
        event(&format!(r#"{{"Object":{{"event":"Plotted","objects":{this}}}}}"#)),
        Ok(TriggerEvent::BecomesPlotted(Filter::SameObject(
            ObjRef::Source
        )))
    );
}

/// CR 108.2b, 603.2c: a card put into exile from anywhere is a card (neither token nor copy),
/// any other object from anywhere is refused, and "from your library and/or your graveyard" is
/// one event over both zones.
#[test]
fn a_card_put_into_exile_lowers_with_its_zones() {
    use gx_ir::filter::Zone;
    let to_exile = |from: &str, objects: &str| {
        format!(r#"{{"ZoneChange":{{"from":{from},"objects":{objects},"to":"Exile"}}}}"#)
    };
    let any = r#"{"kind":"Any"}"#;
    let change = |objects| TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Exile,
        objects,
    };
    assert_eq!(event(&to_exile("null", any)), Ok(change(Filter::Card)));
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    assert_eq!(
        event(&to_exile("null", creature)),
        Err("shape:put into exile from anywhere".into())
    );
    let either = |last: &str| {
        let (a, b) = (to_exile(r#""Graveyard""#, any), to_exile(last, any));
        format!(r#"{{"Batch":{{"event":{{"AnyOf":[{a},{b}]}},"per":"Whole"}}}}"#)
    };
    assert_eq!(
        event(&either(r#""Library""#)),
        Ok(TriggerEvent::Batch(Box::new(change(Filter::AnyOf(vec![
            Filter::AllOf(vec![Filter::Card, Filter::Zone(Zone::Graveyard)]),
            Filter::AllOf(vec![Filter::Card, Filter::Zone(Zone::Library)]),
        ])))))
    );
    assert!(event(&either("null")).is_err());
}
