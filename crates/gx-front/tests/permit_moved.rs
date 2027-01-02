//! "Mill a card. You may play that card this turn" (CR 305.1, 601.3, 701.17a):
//! the permission over the card the mill just put in a graveyard lowers to
//! `Effect::MayPlayThisTurn` over `ObjSet::Moved(i)`, `i` the mill's effect
//! index; with a term or another duration it is an `Effect::PlayGrant` that carries it.
//! Any other shape (the mill not first, another result) keeps the shared refusal. Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, GrantCount, GrantPrice, GrantUntil, PlayGrant};
use gx_ir::filter::{CardType, Filter, ObjSet};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const MILL: &str = r#"{"kind": "Effect", "args": {"result": 0, "operation": {"kind": "Mill", "args": {
    "amount": {"args": 1, "kind": "Constant"},
    "players": {"args": {"kind": "AbilityController"}, "kind": "One"}}}}}"#;

/// The permission instruction: `action`, reading result `result`, for `duration`.
fn permission(action: &str, result: u32, duration: &str, terms: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "CreateContinuousEffect", "args": {{
    "affected": {{"Players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}}},
    "changes": [{{"kind": "PlayerRule", "args": {{"PlayPermission": {{
        "action": "{action}",
        "cards": {{"args": {{"args": {{"index": 0, "phase": "After", "result": {result}}}, "kind": "Result"}}, "kind": "One"}},
        "cast_effects": null, "counter_payment": null,
        "filter": {{"kind": "Any"}}, "origins": ["Exile", "Graveyard"], "terms": {terms}}}}}}}],
    "duration": "{duration}", "evaluation": "LiveObjects", "source": {{"kind": "Source"}}}}}}}}}}"#
    )
}

/// An artifact whose enters trigger runs `instructions`.
fn card(instructions: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics": {{"card_types": ["Artifact"], "supertypes": [], "subtypes": [],
            "mana_cost": [{{"Generic": 2}}], "power_toughness": null}},
        "abilities": [{{"kind": "Triggered", "args": {{
            "announcement": {{"modes": null, "targets": []}},
            "body": {{"instructions": [{instructions}]}},
            "event": {{"ZoneChange": {{"from": null, "objects": {{"args": {{"kind": "Source"}}, "kind": "SameObject"}}, "to": "Battlefield"}}}},
            "intervening_if": null, "limits": {{"per_turn": null, "total": null}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Ossuary Tablet".into(),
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

fn effects(instructions: &str) -> Result<Vec<Effect>, String> {
    let c = lower::lower(&card(instructions))?;
    let Ability::Triggered { body, .. } = &c.abilities[0] else {
        panic!("the card's one ability is triggered");
    };
    Ok(body.effects.clone())
}

/// `Either` is a play: the card may be cast or played as a land (CR 305.1).
#[test]
fn playing_the_milled_card_lowers() {
    let ins = format!("{MILL}, {}", permission("Either", 0, "EndOfTurn", "null"));
    let got = effects(&ins).expect("lowers");
    assert!(matches!(got[0], Effect::Mill(..)));
    assert_eq!(got[1], Effect::MayPlayThisTurn(ObjSet::Moved(0), false));
}

/// `CastSpell` is a cast only: a land is never offered (CR 305.1, 601.3).
#[test]
fn casting_the_milled_card_is_cast_only() {
    let ins = format!("{MILL}, {}", permission("CastSpell", 0, "EndOfTurn", "null"));
    assert_eq!(
        effects(&ins).expect("lowers")[1],
        Effect::MayPlayThisTurn(ObjSet::Moved(0), true)
    );
}

/// A permission for another instruction's result is not this mill's cards.
#[test]
fn another_result_refuses() {
    let ins = format!("{MILL}, {}", permission("Either", 7, "EndOfTurn", "null"));
    assert!(effects(&ins).is_err());
}

/// The one permission that `instructions` give, by its cards and terms.
fn granted(instructions: &str) -> PlayGrant {
    let got = effects(instructions).expect("lowers");
    let grants: Vec<_> = (got.iter())
        .filter_map(|e| match e {
            Effect::PlayGrant(g) => Some((**g).clone()),
            _ => None,
        })
        .collect();
    let [one] = grants.as_slice() else {
        panic!("one permission: {got:?}");
    };
    one.clone()
}

/// Over milled cards a longer window, a free cast and "one of them" are each a term of the permission
/// (CR 611.2a, 118.9, 601.3); a term nobody reads is refused, never dropped.
#[test]
fn another_duration_or_a_term_is_carried() {
    let next = permission("Either", 0, "EndOfTurn", "null").replace(
        r#""EndOfTurn""#,
        r#"{"UntilEndOfNextTurn": {"kind": "AbilityController"}}"#,
    );
    let next = granted(&format!("{MILL}, {next}"));
    assert_eq!((next.cards, next.play.until), (ObjSet::Moved(0), GrantUntil::EndOfNextTurn));
    let with = |terms: &str| format!("{MILL}, {}", permission("CastSpell", 0, "EndOfTurn", terms));
    let free = granted(&with(r#"{"cost": "Free"}"#));
    assert_eq!((free.cards, free.play.price), (ObjSet::Moved(0), GrantPrice::Free));
    let one = granted(&with(r#"{"cost": "Normal", "limit": {"Total": 1}}"#));
    assert_eq!((one.cards, one.play.count), (ObjSet::Moved(0), GrantCount::One));
    for refused in [r#"{"cost": "Normal", "limit": {"Total": 2}}"#, r#"{"cost": "Normal", "unheard": 1}"#] {
        assert!(effects(&with(refused)).is_err(), "{refused}");
    }
}

/// "You may cast a spell from among them", written as a special action that plays one card, is a permission
/// for one of the cards (CR 601.3). Once in each turn is once in all only within one turn, and one at any
/// time a player may act is none a permission gives.
#[test]
fn an_action_that_plays_one_card_is_a_permission_for_one() {
    let action = |limit: &str, duration: &str, instant: bool| {
        let play = format!(
            r#"{{"kind": "PlayerRule", "args": {{"SpecialAction": {{"instant_speed": {instant}, "limit": {{"{limit}": 1}},
    "body": {{"kind": "Program", "args": {{"instructions": [{{"kind": "Effect", "args": {{"result": 4294967295,
        "operation": {{"kind": "PlayCards", "args": {{"action": "CastSpell",
            "actor": {{"kind": "One", "args": {{"kind": "AbilityController"}}}},
            "cards": {{"kind": "Matching", "args": {{"filter": {{"kind": "CardType", "args": "Instant"}},
                "objects": {{"kind": "Transition", "args": {{"phase": "After", "result": 0}}}}}}}},
            "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}}, "terms": null}}}}}}}}]}}}}}}}}}}"#
        );
        let whole = permission("CastSpell", 0, "EndOfTurn", "null");
        let from = whole.find(r#"{"kind": "PlayerRule""#).expect("a change");
        let to = whole.find("],\n    \"duration\"").expect("the end of the changes");
        let whole = format!("{}{play}{}", &whole[..from], &whole[to..]);
        format!("{TOP}, {}", whole.replace(r#""EndOfTurn""#, duration))
    };
    let next = r#"{"UntilEndOfNextTurn": {"kind": "AbilityController"}}"#;
    for (limit, duration, until) in [
        ("Total", next, GrantUntil::EndOfNextTurn),
        ("EachTurn", r#""EndOfTurn""#, GrantUntil::EndOfTurn),
    ] {
        let play = granted(&action(limit, duration, false)).play;
        assert_eq!((play.count, play.until, play.cast_only), (GrantCount::One, until, true));
        assert_eq!(play.spells, Filter::Type(CardType::Instant));
    }
    assert!(effects(&action("EachTurn", next, false)).is_err());
    assert!(effects(&action("Total", next, true)).is_err());
}

/// "Exile target card from your graveyard. You may cast it until the end of your next turn" (CR 601.3,
/// 611.2a): the card the ability moved, for that window. From the top of a library the same words are
/// read by the reader of exiled top cards.
#[test]
fn a_card_moved_from_elsewhere_than_a_library_is_castable_until_the_end_of_the_next_turn() {
    let exiled = |result: u32| {
        format!(
            r#"{{"kind": "Effect", "args": {{"result": {result}, "operation": {{"kind": "Move", "args": {{
    "destination": {{"Exile": {{"arrival": {{"counters": [], "states": []}}, "visibility": "FaceUp"}}}},
    "objects": {{"kind": "One", "args": {{"kind": "Source"}}}}, "qualifiers": []}}}}}}}}"#
        )
    };
    let may_cast = permission("CastSpell", 0, "EndOfTurn", "null")
        .replace(r#"["Exile", "Graveyard"]"#, r#"["Exile"]"#)
        .replace(
            r#""EndOfTurn""#,
            r#"{"UntilEndOfNextTurn": {"kind": "AbilityController"}}"#,
        );
    let got = effects(&format!("{}, {may_cast}", exiled(0))).expect("lowers");
    let made = format!("{:?}", got[1]);
    assert!(made.contains("EndOfNextTurn") && made.contains("MovedWhere(0"), "{made}");
    // The permission is over the cards of another instruction.
    assert!(effects(&format!("{}, {may_cast}", exiled(3))).is_err());
}

/// The top card of your library exiled, as result 0.
const TOP: &str = r#"{"kind": "Effect", "args": {"result": 0, "operation": {"kind": "Move", "args": {
    "destination": {"Exile": {"arrival": {"counters": [], "states": []}, "visibility": "FaceUp"}},
    "objects": {"kind": "Take", "args": {"count": {"kind": "Constant", "args": 1}, "from": "Top",
        "objects": {"kind": "Zone", "args": {"filter": {"kind": "Any"}, "kind": "Card", "scope": {"Players": {
            "players": {"kind": "One", "args": {"kind": "AbilityController"}}, "zone": "Library"}}}}}},
    "qualifiers": []}}}}"#;

/// Several permissions of one effect are one permission each (CR 611.2a): the lands exiled may be
/// played, and spells cast, each for its own price.
#[test]
fn an_effect_of_two_permissions_gives_both() {
    let two = permission("PlayLand", 0, "EndOfTurn", "null")
        .replace(r#"["Exile", "Graveyard"]"#, r#"["Exile"]"#)
        .replace(
            r#"{"args": {"args": {"index": 0, "phase": "After", "result": 0}, "kind": "Result"}, "kind": "One"}"#,
            r#"{"args": {"phase": "After", "result": 0}, "kind": "Transition"}"#,
        );
    let from = two.find(r#"{"kind": "PlayerRule""#).expect("a change");
    let to = two.find(r#"],
    "duration""#);
    let to = to.expect("the end of the changes");
    let free = r#""terms": {"cast_filter": null, "condition": null, "cost": "Free", "during": null,
        "effects": [], "face_down": null, "flash": false, "into_exile": false, "limit": null,
        "may_look": false, "spend_as": null, "then": null}"#;
    let cast = two[from..to]
        .replace("PlayLand", "CastSpell")
        .replace(r#""terms": null"#, free);
    let two = format!("{}, {cast}{}", &two[..to], &two[to..]);
    let got = effects(&format!("{TOP}, {two}")).expect("lowers");
    let grants: Vec<_> = got
        .iter()
        .filter_map(|e| match e {
            Effect::PlayGrant(g) => Some((g.play.cast_only, g.play.price.clone(), g.play.spells.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(grants, [
            (false, GrantPrice::Own, Filter::Type(CardType::Land)),
            (true, GrantPrice::Free, Filter::Any)
        ]);
}

/// A card chosen at random and then moved is known to the permission after it (CR 608.2c).
#[test]
fn a_card_of_the_graveyard_exiled_at_random_may_be_played() {
    let exiled = r#"{"kind": "Effect", "args": {"result": 0, "operation": {"kind": "WithSelections", "args": {
    "action": {"kind": "Move", "args": {
        "destination": {"Exile": {"arrival": {"counters": [], "states": []}, "visibility": "FaceUp"}},
        "objects": {"kind": "Prepared", "args": 0}, "qualifiers": []}},
    "steps": [{"binding": 0, "chooser": "Chance", "constraints": [],
        "count": {"AsManyAsCan": {"kind": "Constant", "args": 1}},
        "objects": {"kind": "Zone", "args": {"filter": {"kind": "Any"}, "kind": "Card", "scope": {"Players": {
            "players": {"kind": "One", "args": {"kind": "AbilityController"}}, "zone": "Graveyard"}}}}}]}}}}"#;
    let play = |result| {
        permission("Either", result, "EndOfTurn", "null")
            .replace(r#"["Exile", "Graveyard"]"#, r#"["Exile"]"#)
    };
    let got = effects(&format!("{exiled}, {}", play(0))).expect("lowers");
    assert!(got.iter().any(|e| matches!(e, Effect::Kept(..))), "{got:?}");
    assert!(effects(&format!("{exiled}, {}", play(3))).is_err());
}

/// Any number of target cards of a graveyard whose owner the data does not say refuse, for any
/// graveyard would do (CR 115.1); with the owner they lower.
#[test]
fn any_number_of_cards_of_a_graveyard_need_its_owner() {
    let exile = r#"{"kind": "Effect", "args": {"result": 0, "operation": {"kind": "Move", "args": {
    "destination": {"Exile": {"arrival": {"counters": [], "states": []}, "visibility": "FaceUp"}},
    "objects": {"kind": "Targets", "args": 0}, "qualifiers": []}}}}"#;
    let play = permission("Either", 0, "EndOfTurn", "null")
        .replace(r#"["Exile", "Graveyard"]"#, r#"["Exile"]"#)
        .replace(
            r#"{"args": {"args": {"index": 0, "phase": "After", "result": 0}, "kind": "Result"}, "kind": "One"}"#,
            r#"{"args": {"phase": "After", "result": 0}, "kind": "Transition"}"#,
        );
    let of = |filter: &str| {
        let mut f = card(&format!("{exile}, {play}"));
        let target = format!(
            r#"[{{"chooser": null, "constraints": [], "count": "AnyNumber", "distribute": null,
            "filter": {filter}, "kind": {{"Object": {{"kind": "Card", "zones": ["Graveyard"]}}}},
            "players": null, "slot": 0}}]"#
        );
        let Value::Obj(m) = &mut f.card else { panic!("an object") };
        let all = m.iter_mut().find(|(k, _)| k == "abilities").expect("abilities");
        put_targets(&mut all.1, &json(&target));
        lower::lower(&f).map(|_| ())
    };
    let mine = r#"{"kind": "InZone", "args": {"Players": {"zone": "Graveyard",
        "players": {"kind": "One", "args": {"kind": "AbilityController"}}}}}"#;
    assert_eq!(of(mine), Ok(()));
    assert_eq!(
        of(r#"{"kind": "Any"}"#),
        Err("shape:permission over any number of cards of any graveyard".to_string())
    );
}

/// Sets each `targets` list in `v`.
fn put_targets(v: &mut Value, to: &Value) {
    match v {
        Value::Obj(m) => {
            for (k, x) in m {
                if k == "targets" {
                    *x = to.clone();
                } else {
                    put_targets(x, to);
                }
            }
        }
        Value::Arr(xs) => xs.iter_mut().for_each(|x| put_targets(x, to)),
        _ => {}
    }
}
