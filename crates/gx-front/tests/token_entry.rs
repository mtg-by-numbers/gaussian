//! `CreateTokens` whose `entry.states` is one `Attacking` lowers to
//! `EnterState::Attacking` (CR 508.4, 506.3, 111.1), tapped or not, for
//! the controller's choice or the loop's player. Hand-written samples.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::PlayerRef;
use gx_front::ir::tokens::EnterState;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

const RECIPE: &str = r#"{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":{
    "abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,
    "chosen_creature_type":false,"colors":["White"],"name":"FromSubtypes",
    "power_toughness":[{"args":1,"kind":"Constant"},{"args":1,"kind":"Constant"}],
    "subtypes":["Soldier"],"supertypes":[]}},"words":"CreatingEffect"}"#;

const ONE: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const BOUND0: &str = r#"{"args":0,"kind":"Bound"}"#;

fn op(state: &str, tapped: bool, players: &str, tokens: &str) -> Value {
    parse(text(state, tapped, players, tokens).as_bytes()).expect("sample JSON parses")
}

fn text(state: &str, tapped: bool, players: &str, tokens: &str) -> String {
    format!(
        r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],
        "states":[{state}],"tapped":{tapped}}},"players":{players},"tokens":[{tokens}]}}}}"#
    )
}

fn attacking(player: &str, walker: bool) -> String {
    format!(r#"{{"Attacking":{{"or_planeswalker":{walker},"player":{player}}}}}"#)
}

fn made(v: &Value) -> Result<(bool, Option<PlayerRef>), String> {
    match effects_of(v)?.as_slice() {
        [Effect::TokensEnter(x)] => match x.state {
            EnterState::Attacking(at) => Ok((
                matches!(&x.make, Effect::CreateTokens(k) if k.face.tapped),
                at,
            )),
            s => Err(format!("{s:?}")),
        },
        x => Err(format!("{x:?}")),
    }
}

fn refused(v: &Value, why: &str) {
    assert_eq!(effects_of(v), Err(why.to_owned()));
}

#[test]
fn a_token_tapped_and_attacking_lowers_with_the_controllers_choice() {
    let v = op(&attacking("null", false), true, ONE, RECIPE);
    assert_eq!(made(&v), Ok((true, None)));
}

#[test]
fn a_token_attacking_untapped_keeps_it_untapped() {
    let v = op(&attacking("null", false), false, ONE, RECIPE);
    assert_eq!(made(&v), Ok((false, None)));
}

#[test]
fn a_token_attacking_the_loops_player_names_it() {
    let v = op(&attacking(BOUND0, false), true, ONE, RECIPE);
    assert_eq!(made(&v), Ok((true, Some(PlayerRef::Bound(0)))));
}

#[test]
fn a_named_player_or_a_planeswalker_they_control_lowers() {
    let v = op(&attacking(BOUND0, true), true, ONE, RECIPE);
    assert!(matches!(
        effects_of(&v).as_deref(),
        Ok([Effect::TokensEnter(x)])
            if x.state == EnterState::AttackingOrWalker(PlayerRef::Bound(0))
                && matches!(&x.make, Effect::CreateTokens(k) if k.face.tapped)
    ));
    refused(&op(&attacking("null", true), true, ONE, RECIPE), "engine:token entry");
}

#[test]
fn a_player_the_event_names_lowers() {
    let ev = r#"{"args":null,"kind":"EventSubject"}"#;
    let v = op(&attacking(ev, false), true, ONE, RECIPE);
    assert_eq!(made(&v), Ok((true, Some(PlayerRef::EventSubject))));
}

#[test]
fn a_second_state_or_a_bare_attacking_stays_refused() {
    let two = format!(
        r#"{},{{"AttachedTo":{{"kind":"Source"}}}}"#,
        attacking("null", false)
    );
    refused(&op(&two, true, ONE, RECIPE), "engine:token entry");
    refused(&op(r#"{"Attacking":null}"#, true, ONE, RECIPE), "engine:token entry");
}

#[test]
fn several_recipes_or_players_stay_refused() {
    let two = format!("{RECIPE},{RECIPE}");
    refused(&op(&attacking("null", false), true, ONE, &two), "engine:token several");
    let all = r#"{"kind":"All"}"#;
    refused(&op(&attacking("null", false), true, all, RECIPE), "engine:token controller");
}

const COPY_RECIPE: &str = r#"{"amount":{"args":1,"kind":"Constant"},"recipe":{"Copy":{
    "exceptions":[],"object":{"kind":"Source"}}},"words":"CreatingEffect"}"#;

fn move_bf(tapped: bool, counters: &str, state: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Move","args":{{"destination":{{"Battlefield":{{"arrival":{{
        "controller":null,"counters":[{counters}],"states":[{state}],"tapped":{tapped}}},
        "controller":{{"Player":{{"kind":"AbilityController"}}}}}}}},
        "objects":{{"args":{{"kind":"Source"}},"kind":"One"}},"qualifiers":[]}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn token_copy_and_card_put_attacking_lower() {
    use gx_front::ir::{effect::Counter, library::Library::PutAttacking};
    let c = op(&attacking("null", false), true, ONE, COPY_RECIPE);
    assert!(matches!(effects_of(&c).as_deref(), Ok([Effect::TokensEnter(x)])
        if x.state == EnterState::Attacking(None) && matches!(&x.make, Effect::CreateTokenCopies(k) if k.tapped)));
    let plain = move_bf(true, "", &attacking("null", false));
    assert!(matches!(effects_of(&plain).as_deref(), Ok([Effect::Library(l)]) if matches!(&**l, PutAttacking { tapped: true, counters: None, at: None, .. })));
    let plus = r#"[{"PowerToughness":[1,1]},{"args":1,"kind":"Constant"}]"#;
    let ctr = move_bf(true, plus, &attacking("null", false));
    assert!(matches!(effects_of(&ctr).as_deref(), Ok([Effect::Library(l)]) if matches!(&**l, PutAttacking { tapped: true, counters: Some((Counter::PlusOne, _)), at: None, .. })));
}

/// The one instruction `op`, with these counters in its entry.
fn with_counters(op: &str, counters: &str) -> Result<Vec<Effect>, String> {
    let op = op.replace(r#""counters":[]"#, &format!(r#""counters":[{counters}]"#));
    let body = format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{op},"result":4294967295}}}}]}}"#
    );
    let body = parse(body.as_bytes()).expect("sample JSON parses");
    gx_front::lower::ability::body(Some(&body), Vec::new()).map(|b| b.effects)
}

/// CR 122.6, 614.1c: the counters are on what the creation makes as it enters, one effect a kind.
#[test]
fn a_token_that_enters_with_counters_is_the_creation_and_then_its_counters() {
    use gx_front::ir::{effect::Counter, filter::ObjSet};
    const PLUS: &str = r#"[{"PowerToughness":[1,1]},{"args":2,"kind":"Constant"}]"#;
    let made = with_counters(&text("", false, ONE, RECIPE), PLUS).expect("lowers");
    assert!(
        matches!(&made[..], [Effect::CreateTokens(_), Effect::AddCounters { on: ObjSet::Entering(0), counter: Counter::PlusOne, .. }]),
        "{made:?}"
    );
    let made = with_counters(&text("", false, ONE, COPY_RECIPE), PLUS).expect("lowers");
    assert!(matches!(&made[..], [Effect::CreateTokenCopies(_), Effect::AddCounters { .. }]), "{made:?}");
    // In combat, for each player, or of several kinds: no reader yet.
    let several = format!("{RECIPE},{RECIPE}");
    for v in [
        text(&attacking("null", false), true, ONE, RECIPE),
        text("", false, r#"{"kind":"All"}"#, RECIPE),
        text("", false, ONE, &several),
    ] {
        assert_eq!(with_counters(&v, PLUS), Err("engine:token entry".to_owned()));
    }
}

/// CR 101.4, 111.2: "each player creates a tapped token", or a copy: the creation once for each seat, the seat's
/// player its maker, and the tapping the token's own.
#[test]
fn tokens_of_several_players_are_one_creation_for_each_of_them() {
    use gx_front::ir::players::Seats;
    let opponents = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    for (players, seats) in [
        (r#"{"kind":"All"}"#, Seats::All),
        (opponents, Seats::Opponents),
    ] {
        for recipe in [RECIPE, COPY_RECIPE] {
            let v = effects_of(&op("", true, players, recipe)).expect("lowers");
            let [Effect::ForEachPlayer(x)] = &v[..] else {
                panic!("{v:?}");
            };
            let maker = PlayerRef::Bound(x.binding);
            assert_eq!(x.seats, seats);
            assert!(
                match &x.body[..] {
                    [Effect::CreateTokens(k)] => k.who == maker && k.face.tapped,
                    [Effect::CreateTokenCopies(k)] => k.who == maker && k.tapped,
                    _ => false,
                },
                "{v:?}"
            );
        }
    }
}

/// CR 608.2d, 707.2: "a copy of a creature you control" is a pick as the ability resolves, then the copy of it; for
/// more players than you nobody says who picks.
#[test]
fn a_copy_of_one_you_control_is_a_pick_and_then_the_copy() {
    use gx_front::ir::filter::ObjRef;
    let one = r#"{"amount":{"args":1,"kind":"Constant"},"recipe":{"CopyOne":{"exceptions":[],"objects":{
        "kind":"Zone","args":{"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]},"kind":"Permanent",
        "scope":{"Shared":"Battlefield"}}}}},"words":"CreatingEffect"}"#;
    let v = effects_of(&op("", false, ONE, one)).expect("lowers");
    assert!(
        matches!(&v[..], [Effect::ChoosePermanent(PlayerRef::You, _), Effect::CreateTokenCopies(k)]
            if k.of == ObjRef::Picked(u8::MAX) && !k.tapped),
        "{v:?}"
    );
    refused(
        &op("", false, r#"{"kind":"All"}"#, one),
        "engine:token controller",
    );
}

/// CR 611.2e: what a rule asks of the tokens for a time is asked as they enter; what they gain for a time they gain
/// once they have entered.
#[test]
fn a_token_changed_for_a_time_is_the_creation_and_the_change_on_what_enters() {
    use gx_front::ir::{effect::Recipient, filter::ObjSet};
    let attack = r#"{"kind":"Rule","args":{"RequireCombat":{"action":{"Attack":"Any"},"amount":{"AtLeast":{"kind":"Constant","args":1}}}}}"#;
    let haste = r#"{"kind":"GrantKeyword","args":{"kind":"Haste"}}"#;
    for (change, want) in [(attack, ObjSet::Entering(0)), (haste, ObjSet::Created(0))] {
        let state = format!(r#"{{"ChangesUntil":{{"changes":[{change}],"duration":"EndOfTurn"}}}}"#);
        let v = with_counters(&text(&state, false, ONE, RECIPE), "").expect("lowers");
        assert!(
            matches!(&v[..], [Effect::CreateTokens(_), Effect::Continuous(x)]
                if x.on == Recipient::Objects(want.clone())),
            "{v:?}"
        );
    }
}
