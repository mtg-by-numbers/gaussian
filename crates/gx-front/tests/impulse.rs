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
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::filter::{Filter, PlayerRef};
use gx_ir::flow::Cond;
use gx_ir::library::{HeldUntil, Library, PlayUntil};
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The exile instruction: the top `n` cards of the controller's library,
/// face up, result 0.
fn exile(n: u32) -> String {
    exile_counting(&format!(r#"{{"args": {n}, "kind": "Constant"}}"#))
}

/// [`exile`] of the count node `count`.
fn exile_counting(count: &str) -> String {
    exile_from(count, CONTROLLER)
}

/// The player node of the controller.
const CONTROLLER: &str = r#"{"args": {"kind": "AbilityController"}, "kind": "One"}"#;
/// The player node of the player the trigger's event names.
const SUBJECT: &str = r#"{"args": {"kind": "EventSubject"}, "kind": "One"}"#;
/// The player node of the first target.
const TARGET: &str = r#"{"args": {"args": {"index": 0, "slot": 0}, "kind": "Target"}, "kind": "One"}"#;

/// [`exile`] of the count node `count` from the library of the `One` node `who`.
fn exile_from(count: &str, who: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 0, "operation": {{"kind": "Move", "args": {{
            "destination": {{"Exile": {{"arrival": {{"counters": [], "states": []}}, "visibility": "FaceUp"}}}},
            "objects": {{"kind": "Take", "args": {{
                "count": {count},
                "from": "Top",
                "objects": {{"kind": "Zone", "args": {{
                    "filter": {{"kind": "Any"}},
                    "kind": "Card",
                    "scope": {{"Players": {{"players": {who}, "zone": "Library"}}}}
                }}}}
            }}}},
            "qualifiers": []
        }}}}}}}}"#
    )
}

/// The permission instruction over result 0.
fn permit(action: &str, cards: &str, origin: &str, duration: &str) -> String {
    permit_with(action, cards, origin, duration, "null")
}

/// [`permit`] with the permission's `terms` node.
fn permit_with(action: &str, cards: &str, origin: &str, duration: &str, terms: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "CreateContinuousEffect", "args": {{
            "affected": {{"Players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}}},
            "changes": [{{"kind": "PlayerRule", "args": {{"PlayPermission": {{
                "action": "{action}",
                "cards": {cards},
                "filter": {{"kind": "Any"}},
                "origins": ["{origin}"],
                "terms": {terms}
            }}}}}}],
            "duration": {duration},
            "evaluation": "LiveObjects",
            "source": {{"kind": "Source"}}
        }}}}}}}}"#
    )
}

const ONE: &str = r#"{"args": {"args": {"index": 0, "phase": "After", "result": 0}, "kind": "Result"}, "kind": "One"}"#;
/// The cards of exile that are in the exile's result: a `Zone` of cards.
const IN_SET: &str = r#"{"args": {"filter": {"args": {"args": {"phase": "After", "result": 0}, "kind": "Transition"}, "kind": "InSet"}, "kind": "Card", "scope": {"Shared": "Exile"}}, "kind": "Zone"}"#;
/// "the number of creatures you control with power 4 or greater".
const POWER_FOUR: &str = r#"{"args": {"args": {"filter": {"args": [{"args": "Creature", "kind": "CardType"}, {"args": {"args": {"kind": "AbilityController"}, "kind": "One"}, "kind": "ControlledBy"}, {"args": {"property": "Power", "test": {"args": {"comparison": "GreaterOrEqual", "value": {"args": 4, "kind": "Constant"}}, "kind": "Compare"}}, "kind": "Property"}], "kind": "AllOf"}, "kind": "Permanent", "scope": {"Shared": "Battlefield"}}, "kind": "Zone"}, "kind": "CountObjects"}"#;
const MANY: &str = r#"{"args": {"phase": "After", "result": 0}, "kind": "Transition"}"#;
/// "for as long as it remains exiled", of the one card and of the many.
const WHILE_ONE: &str = r#"{"WhileExiled": {"args": {"index": 0, "phase": "After", "result": 0}, "kind": "Result"}}"#;
const WHILE_MANY: &str = r#"{"WhileExiled": {"args": {"phase": "After", "result": 0}, "kind": "Transition"}}"#;
const WHILE_ANY: &str = r#"{"WhileAnyExiled": {"args": {"phase": "After", "result": 0}, "kind": "Transition"}}"#;
/// A normal cost, with `spend_as` `kind`.
fn terms(spend_as: &str) -> String {
    format!(
        r#"{{"cast_filter": null, "condition": null, "cost": "Normal", "during": null, "effects": [],
            "face_down": null, "flash": false, "into_exile": false, "limit": null, "may_look": false,
            "spend_as": {spend_as}, "then": null}}"#
    )
}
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

/// An exile with no permission after it is not paired as an impulse exile:
/// it lowers through `lower::library` to `Library::ExileTop` (CR 401.1, 406.1).
#[test]
fn an_exile_without_a_permission_is_not_impulse() {
    let got = effects(&[exile(1)]);
    assert_eq!(
        got,
        Ok(vec![Effect::Library(Box::new(Library::ExileTop {
            player: PlayerRef::You,
            n: Num::Fixed(1),
        }))])
    );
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

/// CR 406.1, 611.2a: the cards of exile that the move made are the same cards
/// as its `Transition`.
#[test]
fn the_cards_of_exile_in_the_result_set() {
    let got = effects(&[exile(2), permit("Either", IN_SET, "Exile", END_STEP)]);
    assert_eq!(got, Ok(impulse(2, PlayUntil::YourNextEndStep)));
}

/// The in-set spelling of another result is not this move's cards: the pair
/// is not rewritten and the trailing permission refuses.
#[test]
fn the_in_set_of_another_result_refuses() {
    let other = IN_SET.replace(r#""result": 0"#, r#""result": 7"#);
    let got = effects(&[exile(2), permit("Either", &other, "Exile", END_STEP)]);
    assert_eq!(got.err().as_deref(), Some("Duration::UntilNext"));
}

/// The in-set spelling over another zone's cards is not the exile: the pair
/// is not rewritten and the trailing permission refuses.
#[test]
fn the_in_set_over_another_zone_refuses() {
    let other = IN_SET.replace("Shared\": \"Exile", "Shared\": \"Graveyard");
    let got = effects(&[exile(2), permit("Either", &other, "Exile", END_STEP)]);
    assert_eq!(got.err().as_deref(), Some("Duration::UntilNext"));
}

/// "Exile the top X cards, where X is the number of ...": the count is read
/// as the instruction runs (CR 107.1b), not folded into a constant.
#[test]
fn a_counted_exile() {
    let got = effects(&[
        exile_counting(POWER_FOUR),
        permit("Either", IN_SET, "Exile", END_STEP),
    ])
    .expect("lowers");
    let [Effect::Library(l)] = &got[..] else {
        panic!("one library effect: {got:?}");
    };
    let Library::ExilePlayable { n, until, .. } = &**l else {
        panic!("an impulse exile");
    };
    assert!(matches!(n, Num::Count(_)), "{n:?}");
    assert_eq!(*until, PlayUntil::YourNextEndStep);
}

fn held(owner: PlayerRef, n: i32, until: HeldUntil, cast_only: bool, any: (bool, bool)) -> Vec<Effect> {
    vec![Effect::Library(Box::new(Library::ExileHeld {
        owner,
        n: Num::Fixed(n),
        player: PlayerRef::You,
        until,
        cast_only,
        any_mana: any.0,
        any_colour: any.1,
        face_down: false,
        condition: None,
    }))]
}

/// "During any turn you attacked with `objects`": this turn's `Attacks` of
/// them, compared as `cmp` with `n`, within `window` and measured as `measure`.
fn attacked(objects: &str, (cmp, n): (&str, i64), window: &str, measure: &str) -> String {
    format!(
        r#"{{"kind": "Compare", "args": {{
            "left": {{"kind": "EventHistory", "args": {{
                "event": {{"Object": {{"event": "Attacks", "objects": {objects}}}}},
                "measure": "{measure}", "window": "{window}"}}}},
            "test": {{"kind": "Compare", "args": {{"comparison": "{cmp}",
                "value": {{"kind": "Constant", "args": {n}}}}}}}}}}}"#
    )
}

/// Objects you control that are tokens.
const YOUR_TOKEN: &str = r#"{"kind": "AllOf", "args": [
    {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}},
    {"kind": "Token"}]}"#;
/// Objects you control that are Goblins.
const YOUR_GOBLIN: &str = r#"{"kind": "AllOf", "args": [
    {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}},
    {"kind": "Subtype", "args": "Goblin"}]}"#;

/// The terms of a permission with the `condition` node.
fn with_condition(c: &str) -> String {
    terms("null").replace("\"condition\": null", &format!("\"condition\": {c}"))
}

/// CR 508.1a, 611.2a: "for as long as it remains exiled, during any turn you
/// attacked with a token, you may play that card": the held form with the
/// watched attack, the condition kept in the IR.
#[test]
fn a_held_permission_during_a_turn_you_attacked() {
    for (objects, filter) in [
        (YOUR_TOKEN, Filter::Token),
        (YOUR_GOBLIN, Filter::Subtype("Goblin".into())),
    ] {
        let c = with_condition(&attacked(objects, ("GreaterOrEqual", 1), "ThisTurn", "Occurrences"));
        let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &c)]);
        let mut want = held(PlayerRef::You, 1, HeldUntil::WhileExiled, false, (false, false));
        let [Effect::Library(l)] = &mut want[..] else { unreachable!() };
        let Library::ExileHeld { condition, .. } = &mut **l else { unreachable!() };
        *condition = Some(Cond::Compare(
            Num::Expr(Box::new(Expr::Watched {
                edge: WatchEdge::Attacked,
                filter: Box::new(filter),
            })),
            Cmp::Ge,
            Num::Fixed(1),
        ));
        assert_eq!(got, Ok(want), "{objects}");
    }
}

/// The condition and mana of any type, with another player's library, in one
/// permission.
#[test]
fn a_condition_with_any_type_mana() {
    let c = terms("\"AnyType\"").replace(
        "\"condition\": null",
        &format!("\"condition\": {}", attacked(YOUR_TOKEN, ("GreaterOrEqual", 1), "ThisTurn", "Occurrences")),
    );
    let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &c)]).expect("lowers");
    let [Effect::Library(l)] = &got[..] else { panic!("{got:?}") };
    assert!(matches!(&**l, Library::ExileHeld { any_mana: true, condition: Some(_), .. }), "{l:?}");
}

/// Each variation keeps `shape:impulse permission`: a number above 1, another
/// comparison, window, measure or event, objects that are not only yours, or a
/// filter that reads more than characteristics, and any condition with a window
/// that ends on time (its mark has no bit for one).
#[test]
fn every_other_condition_refuses() {
    let ge = |n| ("GreaterOrEqual", n);
    let theirs = r#"{"kind": "AllOf", "args": [{"kind": "Token"}]}"#;
    let named = r#"{"kind": "AllOf", "args": [
        {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}},
        {"kind": "Name", "args": "Test"}]}"#;
    let conds = [
        attacked(YOUR_TOKEN, ge(2), "ThisTurn", "Occurrences"),
        attacked(YOUR_TOKEN, ("Equal", 1), "ThisTurn", "Occurrences"),
        attacked(YOUR_TOKEN, ge(1), "ThisCombat", "Occurrences"),
        attacked(YOUR_TOKEN, ge(1), "ThisTurn", "TotalAmount"),
        attacked(theirs, ge(1), "ThisTurn", "Occurrences"),
        attacked(named, ge(1), "ThisTurn", "Occurrences"),
        attacked(YOUR_TOKEN, ge(1), "ThisTurn", "Occurrences").replace("Attacks", "Blocks"),
    ];
    for c in conds {
        let t = with_condition(&c);
        let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &t)]);
        assert_eq!(got.err().as_deref(), Some("shape:impulse permission"), "{c}");
    }
    let t = with_condition(&attacked(YOUR_TOKEN, ge(1), "ThisTurn", "Occurrences"));
    let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", THIS_TURN, &t)]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse permission"));
}

/// CR 611.2a, 400.7: "for as long as it remains exiled" of the controller's own
/// library lowers with its own window.
#[test]
fn while_exiled_of_your_library() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", WHILE_ONE)]);
    assert_eq!(got, Ok(held(PlayerRef::You, 1, HeldUntil::WhileExiled, false, (false, false))));
}

/// CR 611.2a: "while any of them remain exiled" holds each card as long as it stays.
#[test]
fn while_any_exiled_of_many_cards() {
    for d in [WHILE_MANY, WHILE_ANY] {
        let got = effects(&[exile(3), permit("Either", MANY, "Exile", d)]);
        assert_eq!(got, Ok(held(PlayerRef::You, 3, HeldUntil::WhileExiled, false, (false, false))), "{d}");
    }
}

/// CR 601.2: casting only (no land play) lowers with the permission's own mark.
#[test]
fn cast_only_while_exiled() {
    let got = effects(&[exile(1), permit("CastSpell", ONE, "Exile", WHILE_ONE)]);
    assert_eq!(got, Ok(held(PlayerRef::You, 1, HeldUntil::WhileExiled, true, (false, false))));
}

/// CR 609.4b, 107.4c: mana of any colour and mana of any type are two marks,
/// with a normal cost.
#[test]
fn mana_of_any_type() {
    for (kind, any) in [("AnyColor", (false, true)), ("AnyType", (true, false))] {
        let t = terms(&format!("\"{kind}\""));
        let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &t)]);
        assert_eq!(got, Ok(held(PlayerRef::You, 1, HeldUntil::WhileExiled, false, any)), "{kind}");
    }
}

/// CR 108.3, 406.3: the library of the event's player or of a target; the
/// controller plays and the cards stay their owner's.
#[test]
fn another_players_library() {
    for (who, owner) in [(SUBJECT, PlayerRef::EventSubject), (TARGET, PlayerRef::Target(0))] {
        let got = effects(&[
            exile_from(r#"{"args": 1, "kind": "Constant"}"#, who),
            permit("CastSpell", ONE, "Exile", WHILE_ONE),
        ]);
        assert_eq!(got, Ok(held(owner, 1, HeldUntil::WhileExiled, true, (false, false))), "{who}");
    }
}

/// Another player's library with a window that ends on time keeps "play".
#[test]
fn another_players_library_for_a_turn() {
    let got = effects(&[
        exile_from(r#"{"args": 3, "kind": "Constant"}"#, TARGET),
        permit("Either", MANY, "Exile", THIS_TURN),
    ]);
    assert_eq!(got, Ok(held(PlayerRef::Target(0), 3, HeldUntil::ThisTurn, false, (false, false))));
}

/// The mark of a window that ends on time has no bit for cast only or any type.
#[test]
fn cast_only_for_a_turn_refuses() {
    let got = effects(&[exile(1), permit("CastSpell", ONE, "Exile", THIS_TURN)]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse permission"));
    let t = terms("\"AnyType\"");
    let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", THIS_TURN, &t)]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse permission"));
}

/// Any other term refuses by name: a condition, a limit, an added cost, a
/// look, a free cast, a flash grant.
#[test]
fn every_other_term_refuses() {
    for (key, value) in [
        ("condition", r#"{"args": {}, "kind": "Compare"}"#),
        ("limit", r#""OncePerTurn""#),
        ("then", r#"{"kind": "Draw"}"#),
        ("may_look", "true"),
        ("flash", "true"),
        ("cost", r#""Free""#),
        ("face_down", r#""Look""#),
        ("spend_as", r#""Colorless""#),
    ] {
        let t = terms("null").replace(&format!("\"{key}\":"), &format!("\"{key}\": {value}, \"x_{key}\":"));
        let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &t)]);
        assert_eq!(got.err().as_deref(), Some("shape:impulse permission"), "{key}");
    }
}

/// A `WhileExiled` of another result is not this exile's cards.
#[test]
fn while_exiled_of_another_result_refuses() {
    let other = WHILE_ONE.replace(r#""result": 0"#, r#""result": 7"#);
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", &other)]);
    assert_eq!(got.err().as_deref(), Some("shape:impulse permission"));
}
