//! The conditions the M1 cards test (CR 603.4, 602.5b, 903.7, 202.3), through
//! `lower::judge` (the census path). Each JSON shape is the release's own
//! for the Oracle id named beside it: "if an opponent has more life than you"
//! and "if an opponent controls more creatures than you" (64f5689d), "if you
//! control the artifact with the highest mana value or tied" (0c7ba712), a
//! count of the opponents with more cards in hand (ab41243d) and "activate
//! only if your life total is at least 7 greater than your starting life
//! total" (e4bacf1b), "if you're the monarch" inside a routine branch
//! (f63c2438) and "investigate once for each opponent who has more cards in
//! hand than you" (ab41243d).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::{Ability, ActCond, PlayerDeed};
use gx_ir::arith::Expr;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{Filter, PlayerRef, Prop, SeatDesignation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::{Cmp, Value as Num};

const ENTERS: &str = r#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}}"#;
const UPKEEP: &str = r#"{"Turn":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"point":"UpkeepBegins"}}"#;

/// "You gain 5 life": the effect every trigger below runs.
fn gain(amount: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{amount},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

const FIVE: &str = r#"{"args":5,"kind":"Constant"}"#;

/// 64f5689d: an opponent has more life than you.
const MORE_LIFE: &str = r#"{"args":{"binding":0,"condition":{"args":{"left":{"args":{"number":"Life","player":{"args":0,"kind":"Bound"}},"kind":"PlayerNumber"},"test":{"args":{"comparison":"Greater","value":{"args":{"number":"Life","player":{"kind":"AbilityController"}},"kind":"PlayerNumber"}},"kind":"Compare"}},"kind":"Compare"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"ExistsPlayer"}"#;

/// 64f5689d: an opponent controls more creatures than you.
const MORE_CREATURES: &str = r#"{"args":{"binding":0,"condition":{"args":{"left":{"args":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"kind":"CountObjects"},"test":{"args":{"comparison":"Greater","value":{"args":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"kind":"CountObjects"}},"kind":"Compare"}},"kind":"Compare"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"ExistsPlayer"}"#;

/// 0c7ba712: you control the artifact with the highest mana value, or tied.
const HIGHEST: &str = r#"{"args":{"left":{"args":{"args":{"filter":{"args":{"among":{"args":{"filter":{"args":"Artifact","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"highest":true,"property":"ManaValue"},"kind":"Extreme"},"kind":"Permanent","scope":{"Players":{"zone":"Battlefield","players":{"args":{"kind":"AbilityController"},"kind":"One"}}}},"kind":"Zone"},"kind":"CountObjects"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"}"#;

/// ab41243d: the number of opponents with more cards in hand than you.
const HAND_COUNT: &str = r#"{"args":{"args":[{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},{"args":{"binding":0,"condition":{"args":{"left":{"args":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"},"kind":"CountObjects"},"test":{"args":{"comparison":"Greater","value":{"args":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"},"kind":"CountObjects"}},"kind":"Compare"}},"kind":"Compare"}},"kind":"Matching"}],"kind":"Intersection"},"kind":"CountPlayers"}"#;

/// e4bacf1b: the activation condition, "life at least 7 over the start".
fn start_cond(cmp: &str) -> String {
    format!(
        r#"{{"args":{{"left":{{"args":{{"number":"Life","player":{{"kind":"AbilityController"}}}},"kind":"PlayerNumber"}},"test":{{"args":{{"comparison":"{cmp}","value":{{"args":[{{"args":{{"kind":"AbilityController"}},"kind":"StartingLife"}},{{"args":7,"kind":"Constant"}}],"kind":"Add"}}}},"kind":"Compare"}}}},"kind":"Compare"}}"#
    )
}

fn trigger(event: &str, intervening: &str, effect: &str) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{effect}]}},"event":{event},"intervening_if":{intervening},"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}"#
    )
}

fn activated(condition: &str) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}},"cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":true}},"origin":"Ordinary"}},"kind":"Activated"}}"#,
        gain(FIVE)
    )
}

fn creature(ability: &str) -> String {
    format!(
        r#"{{"abilities":[{ability}],"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":5}}],"power_toughness":[4,4],"subtypes":["Angel"],"supertypes":[]}}}}"#
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Condition Angel".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("conditions: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The leading effect of the one triggered ability a creature lowers to.
fn leading(card: &str) -> Option<Effect> {
    let l = judge(card)?.expect("the face lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    Some(body.effects[0].clone())
}

/// CR 603.4, 119.1: "if an opponent has more life than you".
#[test]
fn an_opponent_with_more_life_lowers_to_a_measure_of_life() {
    let card = creature(&trigger(ENTERS, MORE_LIFE, &gain(FIVE)));
    let Some(e) = leading(&card) else { return };
    assert_eq!(e, Effect::Intervening(Cond::OpponentHasMore(Measure::Life)));
}

/// CR 603.4: "if an opponent controls more creatures than you": the counted
/// set's zone, what it holds and "you control", read for each seat.
#[test]
fn an_opponent_with_more_creatures_lowers_to_a_measure_of_a_count() {
    let card = creature(&trigger(ENTERS, MORE_CREATURES, &gain(FIVE)));
    let Some(Effect::Intervening(Cond::OpponentHasMore(Measure::Count(Filter::AllOf(v))))) =
        leading(&card)
    else {
        panic!("not a count measure");
    };
    assert_eq!(v[0], Filter::Zone(Zone::Battlefield));
    assert!(format!("{v:?}").contains("Controller(You)"), "{v:?}");
}

/// CR 603.4: a bound side that is another measure and a comparison other than
/// `Greater` ask each opponent alone; a condition on the controller alone
/// refuses by shape.
#[test]
fn an_opponent_condition_of_another_shape_asks_each_opponent() {
    let less = MORE_LIFE.replace(r#""comparison":"Greater""#, r#""comparison":"Less""#);
    let mixed = MORE_CREATURES.replace(
        r#""args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent""#,
        r#""args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":"Artifact","kind":"CardType"}],"kind":"AllOf"},"kind":"Permanent""#,
    );
    let unbound = MORE_LIFE.replace(
        r#"{"args":0,"kind":"Bound"}"#,
        r#"{"kind":"AbilityController"}"#,
    );
    for (what, c) in [("less", less), ("mixed", mixed)] {
        let Some(e) = leading(&creature(&trigger(ENTERS, &c, &gain(FIVE)))) else {
            return;
        };
        let each = matches!(e, Effect::Intervening(Cond::SomePlayer(_)));
        assert!(each, "{what}: {e:?}");
    }
    if let Some(r) = judge(&creature(&trigger(ENTERS, &unbound, &gain(FIVE)))) {
        assert!(r.is_err(), "unbound lowered");
    }
}

/// CR 603.4, 202.3: "if you control the artifact with the highest mana value
/// or tied".
#[test]
fn the_highest_of_a_set_lowers_with_its_property_and_set() {
    let card = creature(&trigger(UPKEEP, HIGHEST, &gain(FIVE)));
    let Some(Effect::Intervening(Cond::HighestAmong(p, Filter::AllOf(v)))) = leading(&card) else {
        panic!("not a highest-among condition");
    };
    assert_eq!(p, Prop::ManaValue);
    assert_eq!(v[0], Filter::Zone(Zone::Battlefield));
}

/// CR 202.3: the lowest, and a count other than one, stay refused.
#[test]
fn the_lowest_and_other_counts_refuse() {
    let lowest = HIGHEST.replace(r#""highest":true"#, r#""highest":false"#);
    let two = HIGHEST.replace(
        r#"{"args":1,"kind":"Constant"}"#,
        r#"{"args":2,"kind":"Constant"}"#,
    );
    for c in [lowest, two] {
        let Some(r) = judge(&creature(&trigger(UPKEEP, &c, &gain(FIVE)))) else {
            return;
        };
        assert!(r.is_err());
    }
}

/// CR 603.4: the number of opponents with more cards in hand than you, read
/// as an amount (the hand is "owned by").
#[test]
fn a_count_of_opponents_with_more_lowers_to_an_expression() {
    let card = creature(&trigger(UPKEEP, "null", &gain(HAND_COUNT)));
    let Some(Effect::GainLife(_, Num::Expr(e))) = leading(&card) else {
        panic!("not an expression amount");
    };
    let Expr::OpponentsWithMore(Measure::Count(Filter::AllOf(v))) = *e else {
        panic!("not a count of opponents");
    };
    assert_eq!(v[0], Filter::Zone(Zone::Hand));
    assert!(format!("{v:?}").contains("Owner(You)"), "{v:?}");
}

/// CR 602.5b, 903.7: "activate only if your life total is at least 7 greater
/// than your starting life total".
#[test]
fn the_activation_condition_over_the_starting_life_lowers() {
    let Some(r) = judge(&creature(&activated(&start_cond("GreaterOrEqual")))) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let Ability::Activated { limits, .. } = &l.card.abilities[0] else {
        panic!("not an activated ability");
    };
    assert_eq!(limits.cond, Some(ActCond::LifeAtLeastAboveStart(7)));
    assert!(limits.sorcery);
}

/// CR 602.5b, 119.1: life is a whole number, so more than 7 over the start is at least 8 over it;
/// "at most" stays refused.
#[test]
fn a_strict_comparison_against_the_starting_life_asks_one_more() {
    let Some(r) = judge(&creature(&activated(&start_cond("Greater")))) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let Ability::Activated { limits, .. } = &l.card.abilities[0] else {
        panic!("not an activated ability");
    };
    assert_eq!(limits.cond, Some(ActCond::LifeAtLeastAboveStart(8)));
    let less = judge(&creature(&activated(&start_cond("LessOrEqual"))));
    assert!(less.expect("the release is there").is_err());
}

const MONARCH_YOU: &str =
    r#"{"args":{"player":{"kind":"AbilityController"},"state":"Monarch"},"kind":"PlayerState"}"#;

/// f63c2438: "create a Spirit; if you're the monarch, an Angel instead".
fn monarch_if(cond: &str) -> String {
    let token = |n: u8| {
        format!(
            r#"{{"args":{{"operation":{{"args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"tokens":[{{"amount":{{"args":1,"kind":"Constant"}},"recipe":{{"Defined":{{"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["White"],"name":"FromSubtypes","power_toughness":[{{"args":{n},"kind":"Constant"}},{{"args":{n},"kind":"Constant"}}],"subtypes":["Spirit"],"supertypes":[]}}}},"words":"CreatingEffect"}}]}},"kind":"CreateTokens"}},"result":4294967295}},"kind":"Effect"}}"#
        )
    };
    format!(
        r#"{{"args":{{"condition":{cond},"otherwise":{{"instructions":[{}]}},"then":{{"instructions":[{}]}}}},"kind":"If"}}"#,
        token(1),
        token(4)
    )
}

/// CR 726.2, 608.2c: "if you're the monarch" lowers to a read of the
/// controller's designation, the branch keeping both its arms.
#[test]
fn the_monarch_test_of_the_controller_lowers() {
    let card = creature(&trigger(UPKEEP, "null", &monarch_if(MONARCH_YOU)));
    let Some(Effect::If {
        cond,
        then,
        otherwise,
    }) = leading(&card)
    else {
        panic!("not a branch");
    };
    assert_eq!(cond, Cond::Holds(SeatDesignation::Monarch, PlayerRef::You));
    assert_eq!((then.len(), otherwise.len()), (1, 1));
}

/// CR 726.2: "if you're not the monarch" is the negation of the same read.
#[test]
fn the_negated_monarch_test_lowers() {
    let not = format!(r#"{{"args":{MONARCH_YOU},"kind":"Not"}}"#);
    let card = creature(&trigger(UPKEEP, "null", &monarch_if(&not)));
    let Some(Effect::If { cond, .. }) = leading(&card) else {
        panic!("not a branch");
    };
    assert_eq!(
        cond,
        Cond::Not(Box::new(Cond::Holds(
            SeatDesignation::Monarch,
            PlayerRef::You
        )))
    );
}

/// CR 726.2: the test asks the player it names, here the player of a loop; outside of one the
/// compiler finds nobody bound and refuses.
#[test]
fn the_monarch_test_names_the_player_it_asks() {
    let other = MONARCH_YOU.replace(
        r#"{"kind":"AbilityController"}"#,
        r#"{"args":0,"kind":"Bound"}"#,
    );
    let card = creature(&trigger(UPKEEP, "null", &monarch_if(&other)));
    let Some(Effect::If { cond, .. }) = leading(&card) else {
        panic!("not a branch");
    };
    assert_eq!(
        cond,
        Cond::Holds(SeatDesignation::Monarch, PlayerRef::Bound(0))
    );
}

/// ab41243d: "investigate once for each opponent who has more cards in hand
/// than you".
const INVESTIGATE_EACH: &str = r#"{"args":{"operation":{"args":{"action":{"Investigate":{"times":HAND_COUNT}},"actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}"#;

/// CR 701.16a, 608.2h: the count is bound once, then each Clue is its own
/// creation, made when the count reaches it; none when it is 0. Each time is an act of its own (701.16a).
#[test]
fn investigating_once_for_each_lowers_to_a_repeat_of_one_creation() {
    let ins = INVESTIGATE_EACH.replace("HAND_COUNT", HAND_COUNT);
    let card = creature(&format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{ins}]}},"event":{UPKEEP},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}"#
    ));
    let Some(r) = judge(&card) else { return };
    let l = r.expect("the face lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability");
    };
    // The count is read once, then each creation is one time of the `Repeat` (CR 608.2h, 701.16a).
    let [Effect::Repeat(Num::Expr(e), once)] = &body.effects[..] else {
        panic!("not one repeat: {:?}", body.effects);
    };
    assert!(matches!(**e, Expr::OpponentsWithMore(_)));
    assert!(
        matches!(&once[..], [Effect::CreateTokens(k), Effect::KeywordAct(act)]
            if k.count == Num::Fixed(1)
                && **act == KeywordAct::Did(PlayerRef::You, PlayerDeed::Investigates)),
        "{once:?}"
    );
}

/// The `Matching` inside `HAND_COUNT`, its comparison `cmp`.
fn matching_of_hand_count(cmp: &str) -> String {
    let prefix = r#"{"args":{"args":[{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"#;
    let suffix = r#"],"kind":"Intersection"},"kind":"CountPlayers"}"#;
    HAND_COUNT
        .replace("Greater", cmp)
        .strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(suffix))
        .expect("the sample's shape")
        .to_owned()
}

/// CR 603.4: "for each player who controls fewer ... than you" is a `Matching`
/// of all players with `Less`; every such player is an opponent, so it reads
/// as the number of opponents with fewer.
#[test]
fn a_count_of_players_with_fewer_lowers_to_an_expression() {
    let fewer = format!(
        r#"{{"args":{},"kind":"CountPlayers"}}"#,
        matching_of_hand_count("Less")
    );
    let card = creature(&trigger(UPKEEP, "null", &gain(&fewer)));
    let Some(Effect::GainLife(_, Num::Expr(e))) = leading(&card) else {
        panic!("not an expression amount");
    };
    assert!(
        matches!(*e, Expr::OpponentsWithFewer(Measure::Count(_))),
        "{e:?}"
    );
    // "More" over all players now lowers via ForEachPlayer counter (CR 608.2c).
    let more = format!(
        r#"{{"args":{},"kind":"CountPlayers"}}"#,
        matching_of_hand_count("Greater")
    );
    if let Some(r) = judge(&creature(&trigger(UPKEEP, "null", &gain(&more)))) {
        assert!(r.is_ok(), "{r:?}");
    }
}

/// CR 700.11: "if you descended this turn" lowers to the controller's
/// descended tally compared with 1.
#[test]
fn the_descended_test_of_the_controller_lowers() {
    let descended = r#"{"args":{"player":{"kind":"AbilityController"},"state":"Descended"},"kind":"PlayerState"}"#;
    let card = creature(&trigger(UPKEEP, "null", &monarch_if(descended)));
    let Some(Effect::If { cond, .. }) = leading(&card) else {
        panic!("not a branch");
    };
    let read = gx_ir::arith::Expr::TurnHistory(
        gx_ir::filter::PlayerSet::One(PlayerRef::You),
        gx_ir::arith::History::Descended,
    );
    assert_eq!(
        cond,
        Cond::Compare(
            gx_ir::value::Value::Expr(Box::new(read)),
            gx_ir::value::Cmp::Ge,
            gx_ir::value::Value::Fixed(1)
        )
    );
}

const COMPLETED_YOU: &str = r#"{"args":{"player":{"kind":"AbilityController"},"state":"CompletedDungeon"},"kind":"PlayerState"}"#;

/// CR 309.7: the test that the controller has completed a dungeon reads its completed
/// count: at least one.
#[test]
fn the_completed_dungeon_test_of_the_controller_lowers() {
    let card = creature(&trigger(UPKEEP, "null", &monarch_if(COMPLETED_YOU)));
    let Some(Effect::If { cond, .. }) = leading(&card) else {
        panic!("not a branch");
    };
    assert_eq!(
        cond,
        Cond::Compare(
            Num::Expr(Box::new(Expr::DungeonsCompleted(PlayerRef::You))),
            Cmp::Ge,
            Num::Fixed(1)
        )
    );
}

/// CR 122.1f, 505.1: `PlayerState::Poisoned` lowers to poison counters >= 1
/// (and `OpponentCounters` under `ExistsPlayer`), and `InTheirMainPhase`
/// lowers to a main phase of either kind of the player's own turn.
#[test]
fn poisoned_and_in_their_main_phase_player_states_lower() {
    let poisoned = r#"{"args":{"player":{"kind":"AbilityController"},"state":"Poisoned"},"kind":"PlayerState"}"#;
    let card = creature(&trigger(UPKEEP, "null", &monarch_if(poisoned)));
    let Some(Effect::If { cond, .. }) = leading(&card) else {
        panic!("not a branch");
    };
    assert_eq!(
        cond,
        Cond::Compare(
            Num::Expr(Box::new(Expr::PlayerCounters(
                gx_ir::effect::Counter::Poison,
                gx_ir::filter::PlayerSet::One(PlayerRef::You),
            ))),
            Cmp::Ge,
            Num::Fixed(1),
        )
    );
    let main_phase = r#"{"args":{"player":{"kind":"AbilityController"},"state":"InTheirMainPhase"},"kind":"PlayerState"}"#;
    let card = creature(&trigger(UPKEEP, "null", &monarch_if(main_phase)));
    let Some(Effect::If { cond, .. }) = leading(&card) else {
        panic!("not a branch");
    };
    assert_eq!(
        cond,
        Cond::During(gx_ir::casting::Period::Main, gx_ir::casting::Turns::Yours)
    );
}

/// The condition of a branch over `c`.
fn branch(c: &str) -> Option<Cond> {
    match leading(&creature(&trigger(UPKEEP, "null", &monarch_if(c))))? {
        Effect::If { cond, .. } => Some(cond),
        other => panic!("not a branch: {other:?}"),
    }
}

/// CR 107.1: "a prime number of lands" asks of the number itself.
#[test]
fn a_prime_number_of_lands_is_asked_of_the_count() {
    let lands = r#"{"kind":"IsPrime","args":{"kind":"CountObjects","args":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Land"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}}"#;
    let got = branch(lands).expect("lowers");
    assert!(matches!(got, Cond::Prime(Num::Count(_))), "{got:?}");
}

/// CR 508.6: a player attacks another when a creature the first controls attacks the second.
#[test]
fn a_player_attacks_you_by_a_creature_that_does() {
    let c = r#"{"kind":"PlayerAttacks","args":{"attacker":{"kind":"Active"},"defender":{"kind":"AbilityController"}}}"#;
    let text = format!("{:?}", branch(c).expect("lowers"));
    assert!(text.contains("AttackingPlayer(You)"), "{text}");
}
