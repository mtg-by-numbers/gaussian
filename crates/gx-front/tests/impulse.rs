//! "Exile the top N cards of your library. You may play them <until>" is two
//! instructions of the release (a `Move` of a `Take` from the top of the
//! controller's library to exile, then a `PlayPermission` over its result);
//! `player_rule::top` lowers the pair to one `Library::ExilePlayable` (CR 406.1,
//! 601.2, 305.1, 611.2a). A permission for another action, another origin,
//! another set of cards or another duration refuses by name; no clause is
//! dropped. Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::effect::{Counter, Effect, ExiledGain, GrantPrice, GrantUntil, PlayTerms};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::players::Seats;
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
        meld: None,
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

/// The exile of `owner`'s top `n` cards, for the controller to play as `play` says.
fn playable(owner: PlayerRef, n: i32, choose_one: bool, play: PlayTerms) -> Vec<Effect> {
    let n = Num::Fixed(n);
    vec![Effect::Library(Box::new(Library::ExilePlayable { owner, n, choose_one, play }))]
}

fn impulse(n: i32, until: GrantUntil) -> Vec<Effect> {
    playable(PlayerRef::You, n, false, PlayTerms::plain(PlayerRef::You, until))
}

/// CR 406.1, 601.2: exile the top card; you may play it this turn.
#[test]
fn one_card_this_turn() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", THIS_TURN)]);
    assert_eq!(got, Ok(impulse(1, GrantUntil::EndOfTurn)));
}

/// CR 611.2a: "until the end of your next turn" over several cards.
#[test]
fn several_cards_until_the_end_of_your_next_turn() {
    let got = effects(&[exile(2), permit("Either", MANY, "Exile", NEXT_TURN)]);
    assert_eq!(got, Ok(impulse(2, GrantUntil::EndOfNextTurn)));
}

/// CR 513.1: "until your next end step".
#[test]
fn until_your_next_end_step() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", END_STEP)]);
    assert_eq!(got, Ok(impulse(1, GrantUntil::NextEndStep)));
}

/// Casting only is not "play": a cast-only permission for a turn is a held
/// exile with the cast-only mark (CR 601.2, 305.1).
#[test]
fn cast_only_for_a_turn_is_held_cast_only() {
    let got = effects(&[exile(1), permit("CastSpell", ONE, "Exile", THIS_TURN)]);
    assert_eq!(got, Ok(held(PlayerRef::You, 1, GrantUntil::EndOfTurn, true, GrantPrice::Own)));
}

/// Another origin zone is not the exile the cards went to.
#[test]
fn another_origin_refuses() {
    let got = effects(&[exile(1), permit("Either", ONE, "Graveyard", THIS_TURN)]);
    assert_eq!(got.err().as_deref(), Some("shape:permission to play named cards"));
}

/// The one permission of an effect that the reader of named cards takes, beside the exile.
fn named(got: Result<Vec<Effect>, String>) -> Vec<PlayTerms> {
    let grants = got.expect("lowers").into_iter().filter_map(|e| match e {
        Effect::PlayGrant(g) => Some(g.play),
        _ => None,
    });
    grants.collect()
}

/// With no stated end the permission lasts for as long as the card is there (CR 611.2a, 400.7); a duration nobody
/// reads refuses by shape, never silently.
#[test]
fn no_stated_end_is_while_the_card_is_there() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", r#""Indefinite""#)]);
    let plain = PlayTerms::plain(PlayerRef::You, GrantUntil::WhileThere);
    assert_eq!(got, Ok(playable(PlayerRef::You, 1, false, plain)));
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", r#""UntilTheMoonRises""#)]);
    assert!(got.is_err(), "{got:?}");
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

/// A later instruction that reads the exiled cards too: each has its own effect, none is dropped.
#[test]
fn a_later_read_of_the_result_is_an_effect_of_its_own() {
    let got = effects(&[
        exile(1),
        permit("Either", ONE, "Exile", THIS_TURN),
        permit("CastSpell", ONE, "Exile", THIS_TURN),
    ]);
    let play = named(got);
    assert_eq!(play.iter().map(|p| p.cast_only).collect::<Vec<_>>(), [false, true]);
}

/// CR 406.1, 611.2a: the cards of exile that the move made are the same cards
/// as its `Transition`.
#[test]
fn the_cards_of_exile_in_the_result_set() {
    let got = effects(&[exile(2), permit("Either", IN_SET, "Exile", END_STEP)]);
    assert_eq!(got, Ok(impulse(2, GrantUntil::NextEndStep)));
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
    let Library::ExilePlayable { n, play, .. } = &**l else {
        panic!("an impulse exile");
    };
    assert!(matches!(n, Num::Count(_)), "{n:?}");
    assert_eq!(play.until, GrantUntil::NextEndStep);
}

const SOURCE_POWER: &str = r#"{"kind":"ObjectProperty","args":{"information":"CurrentOrLastKnown","property":"Power","object":{"kind":"Source"}}}"#;
const KINDS: &str = r#"{"args":{"objects":{"args":{"filter":{"args":{"args":"Land","kind":"CardType"},"kind":"Not"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"property":"CardTypes"},"kind":"CountDistinct"}"#;
const ATTACKED: &str = r#"{"args":{"args":{"attacker":{"kind":"AbilityController"},"window":"ThisTurn"},"kind":"OpponentsAttackedBy"},"kind":"CountPlayers"}"#;

/// The permission pair of a count `count` until the next turn's end.
fn counted_pair(count: &str) -> Result<Vec<Effect>, String> {
    effects(&[
        exile_counting(count),
        permit("Either", IN_SET, "Exile", NEXT_TURN),
    ])
}

/// CR 107.1b, 608.2h: "exile as many as ..." with a number the shared lowering
/// reads as the instruction runs: the opponents attacked this turn (a7fcdbab),
/// a sum with one more (10dda10f), the source's power (6677cd5a), X (f4aa0f64).
#[test]
fn a_computed_number_is_read_as_the_instruction_runs() {
    let sum = format!(r#"{{"kind":"Add","args":[{SOURCE_POWER},{{"kind":"Constant","args":1}}]}}"#);
    for count in [ATTACKED, SOURCE_POWER, KINDS, r#"{"kind":"AnnouncedX"}"#, &sum] {
        let got = counted_pair(count).unwrap_or_else(|e| panic!("{count}: {e}"));
        let [Effect::Library(l)] = &got[..] else {
            panic!("one library effect: {got:?}");
        };
        let Library::ExilePlayable { n, play, .. } = &**l else {
            panic!("an impulse exile: {l:?}");
        };
        assert!(matches!(n, Num::Expr(_) | Num::X), "{count}: {n:?}");
        assert_eq!(play.until, GrantUntil::EndOfNextTurn);
    }
}

/// A number that reads the exile's own result, a negative constant and the amount of no event refuse by
/// name. A number of players is one the exile reads by itself (CR 608.2h).
#[test]
fn another_number_refuses() {
    let own = r#"{"kind":"CountObjects","args":{"kind":"Transition","args":{"result":0,"edge":"After"}}}"#;
    let all = r#"{"args":{"kind":"All"},"kind":"CountPlayers"}"#;
    let negative = r#"{"kind":"Constant","args":-1}"#;
    assert_eq!(named(counted_pair(all)), [PlayTerms::plain(PlayerRef::You, GrantUntil::EndOfNextTurn)]);
    for count in [own, negative, r#"{"kind":"EventAmount"}"#] {
        let got = counted_pair(count);
        assert!(got.is_err(), "{count}: {got:?}");
    }
}

fn held(owner: PlayerRef, n: i32, until: GrantUntil, cast_only: bool, price: GrantPrice) -> Vec<Effect> {
    let plain = PlayTerms::plain(PlayerRef::You, until);
    playable(owner, n, false, PlayTerms { cast_only, price, ..plain })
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
        let mut want = held(PlayerRef::You, 1, GrantUntil::WhileThere, false, GrantPrice::Own);
        let [Effect::Library(l)] = &mut want[..] else { unreachable!() };
        let Library::ExilePlayable { play, .. } = &mut **l else { unreachable!() };
        play.cond = Some(Cond::Compare(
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

/// Each variation refuses by name: a number above 1, another
/// comparison, window, measure or event, or a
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
        attacked(named, ge(1), "ThisTurn", "Occurrences"),
        attacked(YOUR_TOKEN, ge(1), "ThisTurn", "Occurrences").replace("Attacks", "Blocks"),
    ];
    for c in conds {
        let t = with_condition(&c);
        let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &t)]);
        // The one reader of a watched count names what it can't read, a permission what it can't ask.
        assert!(got.is_err(), "{got:?} of {c}");
    }
    // Whoever attacked with one is kept as said, for the compile to take or refuse.
    let t = with_condition(&attacked(theirs, ge(1), "ThisTurn", "Occurrences"));
    let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &t)]);
    let got = format!("{:?}", got.expect("the count lowers"));
    assert!(got.contains("WatchedBy { who: All, edge: Attacked"), "{got}");
}

/// CR 611.2a, 400.7: "for as long as it remains exiled" of the controller's own
/// library lowers with its own window.
#[test]
fn while_exiled_of_your_library() {
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", WHILE_ONE)]);
    assert_eq!(got, Ok(held(PlayerRef::You, 1, GrantUntil::WhileThere, false, GrantPrice::Own)));
}

/// CR 611.2a: "while any of them remain exiled" holds each card as long as it stays.
#[test]
fn while_any_exiled_of_many_cards() {
    for d in [WHILE_MANY, WHILE_ANY] {
        let got = effects(&[exile(3), permit("Either", MANY, "Exile", d)]);
        assert_eq!(got, Ok(held(PlayerRef::You, 3, GrantUntil::WhileThere, false, GrantPrice::Own)), "{d}");
    }
}

/// CR 601.2: casting only (no land play) lowers with the permission's own mark.
#[test]
fn cast_only_while_exiled() {
    let got = effects(&[exile(1), permit("CastSpell", ONE, "Exile", WHILE_ONE)]);
    assert_eq!(got, Ok(held(PlayerRef::You, 1, GrantUntil::WhileThere, true, GrantPrice::Own)));
}

/// CR 609.4b, 107.4c: mana of any colour and mana of any type are two marks,
/// with a normal cost.
#[test]
fn mana_of_any_type() {
    for (kind, any) in [("AnyColor", GrantPrice::AnyColour), ("AnyType", GrantPrice::AnyType)] {
        let t = terms(&format!("\"{kind}\""));
        let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", WHILE_ONE, &t)]);
        assert_eq!(got, Ok(held(PlayerRef::You, 1, GrantUntil::WhileThere, false, any)), "{kind}");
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
        assert_eq!(got, Ok(held(owner, 1, GrantUntil::WhileThere, true, GrantPrice::Own)), "{who}");
    }
}

/// Another player's library with a window that ends on time keeps "play".
#[test]
fn another_players_library_for_a_turn() {
    let got = effects(&[
        exile_from(r#"{"args": 3, "kind": "Constant"}"#, TARGET),
        permit("Either", MANY, "Exile", THIS_TURN),
    ]);
    assert_eq!(got, Ok(held(PlayerRef::Target(0), 3, GrantUntil::EndOfTurn, false, GrantPrice::Own)));
}

/// Mana of any type for a card that may be played this turn (CR 609.4b, 611.2a): the price is a term
/// of the permission itself, as f749a6d6 has it.
#[test]
fn any_type_for_a_turn() {
    let t = terms("\"AnyType\"");
    let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", THIS_TURN, &t)]);
    let got = got.expect("the permission lowers");
    let [Effect::Library(_), Effect::PlayGrant(p)] = &got[..] else {
        panic!("not an exile and a permission: {got:?}");
    };
    let p = &p.play;
    assert_eq!((p.player, p.until, p.cast_only), (PlayerRef::You, GrantUntil::EndOfTurn, false));
    assert_eq!((p.price.clone(), &p.cond), (GrantPrice::AnyType, &None));
}

/// A condition with a window that ends on time keeps its refusal: no card has the two together.
#[test]
fn a_condition_for_a_turn_refuses() {
    let t = with_condition(&attacked(YOUR_TOKEN, ("GreaterOrEqual", 1), "ThisTurn", "Occurrences"));
    let got = effects(&[exile(1), permit_with("Either", ONE, "Exile", THIS_TURN, &t)]);
    assert_eq!(got.err().as_deref(), Some("shape:permission to play named cards"));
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
        let want = match key {
            "may_look" => "shape:impulse face down",
            // The reader of a condition's number names what it can't read.
            "condition" => "NumberTest::?",
            _ => "shape:permission to play named cards",
        };
        assert_eq!(got.err().as_deref(), Some(want), "{key}");
    }
}

/// A `WhileExiled` of another result is not this exile's cards.
#[test]
fn while_exiled_of_another_result_refuses() {
    let other = WHILE_ONE.replace(r#""result": 0"#, r#""result": 7"#);
    let got = effects(&[exile(1), permit("Either", ONE, "Exile", &other)]);
    assert_eq!(got.err().as_deref(), Some("shape:permission to play named cards"));
}

/// [`exile_from`] face down (CR 406.3).
fn exile_down(n: u32, who: &str) -> String {
    exile_from(&format!(r#"{{"args": {n}, "kind": "Constant"}}"#), who).replace("FaceUp", "FaceDown")
}

/// [`permit_with`] beside a look at `seen` for `audience`.
fn permit_look(cards: &str, duration: &str, (seen, audience): (&str, &str)) -> String {
    let look = format!(
        r#""changes": [{{"kind": "PlayerRule", "args": {{"Visibility": {{
            "audience": "{audience}", "objects": {seen}}}}}}}, "#
    );
    permit_with("Either", cards, "Exile", duration, &terms("\"AnyColor\""))
        .replace(r#""changes": ["#, &look)
}

/// The held exile of `n` cards, face down, of `owner`'s library.
fn hidden(owner: PlayerRef, n: i32) -> Effect {
    let plain = PlayTerms::plain(PlayerRef::You, GrantUntil::WhileThere);
    let play = PlayTerms { price: GrantPrice::AnyColour, look: true, ..plain };
    playable(owner, n, false, play).remove(0)
}

/// CR 406.3: a face-down exile lowers when the permission beside it lets the same
/// player look at the same cards, for one card and for many.
#[test]
fn face_down_with_a_look() {
    let look = (ONE, "AffectedPlayer");
    let got = effects(&[exile_down(1, SUBJECT), permit_look(ONE, WHILE_ONE, look)]);
    assert_eq!(got, Ok(vec![hidden(PlayerRef::EventSubject, 1)]));
    let look = (MANY, "AffectedPlayer");
    let got = effects(&[exile_down(2, TARGET), permit_look(MANY, WHILE_ANY, look)]);
    assert_eq!(got, Ok(vec![hidden(PlayerRef::Target(0), 2)]));
}

/// CR 406.3: face down without the look, a look at other cards, a look for
/// another audience, a look beside a face-up exile and a window that ends on
/// time each refuse by name: no player is shown, or kept from, a card by default.
#[test]
fn a_face_down_exile_without_its_look_refuses() {
    let seven = ONE.replace(r#""result": 0"#, r#""result": 7"#);
    let mine = "AffectedPlayer";
    for (what, exile, permit) in [
        ("no look", exile_down(1, SUBJECT), permit("Either", ONE, "Exile", WHILE_ONE)),
        ("other cards", exile_down(1, SUBJECT), permit_look(ONE, WHILE_ONE, (&seven, mine))),
        ("everyone", exile_down(1, SUBJECT), permit_look(ONE, WHILE_ONE, (ONE, "Everyone"))),
        ("face up", exile(1), permit_look(ONE, WHILE_ONE, (ONE, mine))),
    ] {
        let got = effects(&[exile, permit]);
        assert_eq!(got.err().as_deref(), Some("shape:impulse face down"), "{what}");
    }
}

/// The instruction that `who` may look at `seen` for as long as `seen` stays in exile.
fn look_after(seen: &str, who: &str) -> String {
    let look = permit_look(seen, WHILE_ONE, (seen, "AffectedPlayer"));
    let (head, rest) = look.split_once(r#"{"kind": "PlayerRule", "args": {"PlayPermission""#).expect("two changes");
    let (_, tail) = rest.split_once("\"duration\"").expect("a duration");
    let head = head.trim_end().trim_end_matches(',');
    format!("{head}], \"duration\"{tail}").replacen(r#"{"kind": "AbilityController"}"#, who, 1)
}

/// CR 406.3: the look at a card exiled face down is a term of the permission of the same player to play it,
/// whether it is said beside a permission for the turn or as an effect of its own; with no such permission it
/// is a look alone, and one of another player refuses.
#[test]
fn a_look_after_a_face_down_exile() {
    let timed = permit_look(ONE, THIS_TURN, (ONE, "AffectedPlayer")).replace("\"AnyColor\"", "null");
    let of = |until| PlayTerms { look: true, ..PlayTerms::plain(PlayerRef::You, until) };
    let you = r#"{"kind": "AbilityController"}"#;
    for (rest, until) in [
        (vec![timed], GrantUntil::EndOfTurn),
        (vec![look_after(ONE, you), permit("Either", ONE, "Exile", NEXT_TURN)], GrantUntil::EndOfNextTurn),
    ] {
        let got = effects(&[vec![exile_down(1, SUBJECT)], rest].concat());
        let got = got.expect("lowers");
        let [Effect::Library(_), Effect::PlayGrant(p)] = &got[..] else {
            panic!("an exile and a permission: {got:?}");
        };
        assert_eq!(p.play, of(until));
    }
    let got = effects(&[exile_down(1, SUBJECT), look_after(ONE, you)]).expect("lowers");
    assert!(matches!(got[1], Effect::ExiledGains(_, ExiledGain::Look)), "{got:?}");
    let owner = r#"{"kind": "EventSubject"}"#;
    assert!(effects(&[exile_down(1, SUBJECT), look_after(ONE, owner)]).is_err());
}

/// The loop's own player.
const BOUND: &str = r#"{"args": {"args": 0, "kind": "Bound"}, "kind": "One"}"#;
const OPPONENTS: &str = r#"{"args": {"kind": "AbilityController"}, "kind": "OpponentsOf"}"#;

/// "Each of `players`" doing `body`, its player bound as 0.
fn each(players: &str, body: &[String]) -> String {
    let body = body.join(",");
    format!(
        r#"{{"kind": "ForEachPlayer", "args": {{"binding": 0, "in_chosen_direction": false,
            "players": {players}, "starting_with": null, "body": {{"instructions": [{body}]}}}}}}"#
    )
}

/// The opponents with `test` poison counters, the counted player bound as `who`.
fn poisoned(who: u32, named: &str) -> String {
    format!(
        r#"{{"kind": "Intersection", "args": [{OPPONENTS}, {{"kind": "Matching", "args": {{
            "binding": 0, "condition": {{"kind": "Compare", "args": {{
                "left": {{"kind": "CountCounters", "args": {{
                    "information": "CurrentOrLastKnown", "kind": {{"Named": "{named}"}},
                    "recipients": {{"kind": "Players", "args": {{
                        "kind": "One", "args": {{"kind": "Bound", "args": {who}}}}}}}}}}},
                "test": {{"kind": "Compare", "args": {{"comparison": "GreaterOrEqual",
                    "value": {{"kind": "Constant", "args": 3}}}}}}}}}}}}}}]}}"#
    )
}

/// The one loop of `got`: whom it visits and its body.
fn one_loop(got: Result<Vec<Effect>, String>) -> (Seats, Vec<Effect>) {
    match &got.expect("lowers")[..] {
        [Effect::ForEachPlayer(x)] => (x.seats, x.body.clone()),
        other => panic!("one loop: {other:?}"),
    }
}

/// CR 608.2c, 611.2a: one permission after the loop over the cards of every
/// pass is the same as one with each pass, so it goes inside.
#[test]
fn one_permission_after_a_loop_over_the_opponents() {
    let look = (MANY, "AffectedPlayer");
    let after = permit_look(MANY, WHILE_ANY, look);
    let got = effects(&[each(OPPONENTS, &[exile_down(1, BOUND)]), after.clone()]);
    let body = vec![hidden(PlayerRef::Bound(0), 1)];
    assert_eq!(one_loop(got), (Seats::Opponents, body.clone()));
    let three = each(&poisoned(0, "PoisonCounter"), &[exile_down(1, BOUND)]);
    let (seats, got) = one_loop(effects(&[three, after]));
    let poison = Expr::PlayerCounters(Counter::Poison, PlayerSet::One(PlayerRef::Bound(0)));
    let some = Effect::If {
        cond: Cond::Compare(Num::Expr(Box::new(poison)), Cmp::Ge, Num::Fixed(3)),
        then: body,
        otherwise: Vec::new(),
    };
    assert_eq!((seats, got), (Seats::Opponents, vec![some]));
}

/// A second instruction in the loop, one between the two, a permission over one
/// card of the loop's, another player's library and a later read of the cards
/// are not the pair: each refuses.
#[test]
fn a_loop_that_is_not_exactly_the_exile_refuses() {
    let after = permit_look(MANY, WHILE_ANY, (MANY, "AffectedPlayer"));
    let down = || exile_down(1, BOUND);
    let one = permit_look(ONE, WHILE_ONE, (ONE, "AffectedPlayer"));
    let other = BOUND.replace(r#""args": 0"#, r#""args": 1"#);
    for (what, ins) in [
        ("two in the loop", vec![each(OPPONENTS, &[down(), exile(1)]), after.clone()]),
        ("one between", vec![each(OPPONENTS, &[down()]), exile(1), after.clone()]),
        ("one card", vec![each(OPPONENTS, &[down()]), one]),
        ("not its player", vec![each(OPPONENTS, &[exile_down(1, &other)]), after.clone()]),
        ("a later read", vec![each(OPPONENTS, &[down()]), after.clone(), after.clone()]),
    ] {
        assert!(effects(&ins).is_err(), "{what}");
    }
}

/// CR 608.2c: only a condition of the loop's own player is read; one of another player keeps the
/// refusal, and a counter the reader does not know refuses by its name.
#[test]
fn another_condition_on_the_players_refuses() {
    let after = permit_look(MANY, WHILE_ANY, (MANY, "AffectedPlayer"));
    let matching = "shape:player set Matching";
    for (set, why) in [
        (poisoned(0, "EnergyCounter"), "CounterName::EnergyCounter"),
        (poisoned(1, "PoisonCounter"), matching),
        (poisoned(0, "PoisonCounter").replace(r#""binding": 0"#, r#""binding": 1"#), matching),
    ] {
        let got = effects(&[each(&set, &[exile_down(1, BOUND)]), after.clone()]);
        assert_eq!(got.err().as_deref(), Some(why), "{set}");
    }
}

/// CR 608.2c, 701.34a: a pass that could give a later player poison counters is
/// not read player by player: the players are found before the first of them acts.
#[test]
fn a_pass_that_changes_the_condition_finds_the_players_first() {
    let proliferate = r#"{"kind": "Effect", "args": {"result": 4294967295, "operation": {
        "kind": "Keyword", "args": {"action": {"Proliferate": {"times": null}},
            "actor": {"kind": "One", "args": {"kind": "AbilityController"}}}}}}"#;
    let all = effects(&[each(OPPONENTS, &[proliferate.to_owned()])]);
    assert_eq!(one_loop(all), (Seats::Opponents, vec![Effect::Proliferate(PlayerRef::You)]));
    let got = effects(&[each(&poisoned(0, "PoisonCounter"), &[proliferate.to_owned()])]);
    let me = PlayerRef::Bound(0);
    let poison = Expr::PlayerCounters(Counter::Poison, PlayerSet::One(me));
    let three = Cond::Compare(Num::Expr(Box::new(poison)), Cmp::Ge, Num::Fixed(3));
    let when = |cond, then| vec![Effect::If { cond, then: vec![then], otherwise: Vec::new() }];
    let [Effect::ForEachPlayer(find), Effect::ForEachPlayer(act)] = &got.expect("lowers")[..] else {
        panic!("two loops");
    };
    assert_eq!((find.seats, act.seats), (Seats::Opponents, Seats::Opponents));
    assert_eq!(find.body, when(three, Effect::KeepPlayer(me)));
    assert_eq!(act.body, when(Cond::Kept(me), Effect::Proliferate(PlayerRef::You)));
}

/// The pick of "choose one of them" over the exile's cards (result 0), by `who`,
/// with the count node `count`, result 1.
fn pick_of(who: &str, count: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 1, "operation": {{"kind": "ChooseObjects", "args": {{
            "constraints": [], "count": {count}, "objects": {MANY},
            "player": {who}}}}}}}}}"#
    )
}

const AS_ONE: &str = r#"{"AsManyAsCan": {"args": 1, "kind": "Constant"}}"#;
const YOU: &str = r#"{"kind": "AbilityController"}"#;
/// The permission's card: the one the pick (result 1) chose.
const CHOSEN: &str = r#"{"args": {"args": {"index": 0, "phase": "After", "result": 1}, "kind": "Result"}, "kind": "One"}"#;

fn chosen(n: i32, until: GrantUntil) -> Vec<Effect> {
    playable(PlayerRef::You, n, true, PlayTerms::plain(PlayerRef::You, until))
}

/// CR 608.2d, 406.1: "exile the top two cards, then choose one of them; you may
/// play that card until the end of your next turn" is one exile with one card
/// marked.
#[test]
fn choose_one_of_the_exiled_cards() {
    let got = effects(&[
        exile(2),
        pick_of(YOU, AS_ONE),
        permit("Either", CHOSEN, "Exile", NEXT_TURN),
    ]);
    assert_eq!(got, Ok(chosen(2, GrantUntil::EndOfNextTurn)));
}

/// CR 608.2d, 601.3, 611.2a: another player chooses the card, and the permission is yours over the
/// one card they chose.
#[test]
fn a_card_another_player_chose_is_yours_to_play() {
    use gx_front::ir::filter::ObjSet;
    let other = r#"{"kind": "EventSubject"}"#;
    let got = effects(&[exile(2), pick_of(other, AS_ONE), permit("Either", CHOSEN, "Exile", NEXT_TURN)]);
    let got = got.expect("the pick and the permission lower");
    let [_, Effect::Pick(k), Effect::PlayGrant(p)] = &got[..] else {
        panic!("not an exile, a pick and a permission: {got:?}");
    };
    assert_eq!((k.by, k.up_to), (PlayerRef::EventSubject, false));
    assert_eq!((&p.cards, p.play.player), (&ObjSet::Moved(k.keep), PlayerRef::You));
    assert_eq!((p.play.until, p.play.cast_only), (GrantUntil::EndOfNextTurn, false));
}

/// The shapes next to it stay refused by name, never lowered as the plain exile.
#[test]
fn choose_one_shapes_that_stay_refused() {
    let refused = |ins: &[String], what: &str| {
        let e = effects(ins).expect_err("refused");
        assert!(e.contains(what), "{e}");
    };
    // Two cards are chosen, not one: "that card" names neither.
    let two = r#"{"AsManyAsCan": {"args": 2, "kind": "Constant"}}"#;
    refused(
        &[exile(3), pick_of(YOU, two), permit("Either", CHOSEN, "Exile", NEXT_TURN)],
        "pick read",
    );
    // A face-down exile and a held window.
    refused(
        &[exile_down(2, CONTROLLER), pick_of(YOU, AS_ONE), permit("Either", CHOSEN, "Exile", NEXT_TURN)],
        "impulse face down",
    );
    let held = r#"{"WhileExiled": {"args": {"index": 0, "phase": "After", "result": 1}, "kind": "Result"}}"#;
    refused(
        &[exile(2), pick_of(YOU, AS_ONE), permit("CastSpell", CHOSEN, "Exile", held)],
        "impulse",
    );
    // Of another's library the exile, the pick and the permission are three effects.
    let theirs = exile_from(r#"{"args": 2, "kind": "Constant"}"#, TARGET);
    let got = effects(&[theirs, pick_of(YOU, AS_ONE), permit("Either", CHOSEN, "Exile", NEXT_TURN)]);
    assert_eq!(named(got), [PlayTerms::plain(PlayerRef::You, GrantUntil::EndOfNextTurn)]);
}
