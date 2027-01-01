//! A look-take whose taken card enters tapped and attacking the player the event
//! names (`gx_front::lower::library::look`, CR 701.20e, 508.4, 508.3a, 401.4):
//! `Library::LookTake { to: Dest::BattlefieldAttacking }`. Every other attacking
//! arrival of a look-take keeps its refusal. Samples are hand-written JSON in the
//! parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, PlayerRef};
use gx_front::ir::library::{Dest, Library};
use gx_front::ir::value::Value as Num;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
/// "This creature attacks a player who controls eight or more lands".
const EVENT: &str =
    r#"{"Attack":{"attackers":{"args":{"kind":"Source"},"kind":"SameObject"},"by":null,"defenders":{"Players":{"args":{"binding":0,"condition":{"args":{"left":{"args":{"args":{"filter":{"args":[{"args":"Land","kind":"CardType"},{"args":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"kind":"CountObjects"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":8,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"}},"kind":"Matching"}}}}"#;

/// A `Battlefield` arrival in the one state `Attacking`.
fn arrival(tapped: bool, or_planeswalker: bool, player: &str) -> String {
    format!(
        r#"{{"Battlefield":{{"arrival":{{"controller":null,"counters":[],"states":[{{"Attacking":{{"or_planeswalker":{or_planeswalker},"player":{player}}}}}],"tapped":{tapped}}},"controller":{{"Player":{YOU}}}}}}}"#
    )
}

const EVENT_SUBJECT: &str = r#"{"kind":"EventSubject"}"#;

/// The creature whose one trigger looks at the top eight cards and puts a
/// creature card of them onto the battlefield as `dest` says.
fn card(dest: &str) -> FaceRec {
    let look = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"LookAt","args":{{"player":{YOU},"objects":{{"kind":"Take","args":{{"count":{{"kind":"Constant","args":8}},"from":"Top","objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{{"kind":"One","args":{YOU}}},"zone":"Library"}}}}}}}}}}}}}}}}}}}}"#
    );
    let choose = format!(
        r#"{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ChooseObjects","args":{{"player":{YOU},"count":{{"UpTo":{{"kind":"Constant","args":1}}}},"constraints":[{{"CanMoveTo":{{"destination":{dest}}}}}],"objects":{{"kind":"Matching","args":{{"filter":{{"kind":"CardType","args":"Creature"}},"objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}}}}}}}}}}}}}"#
    );
    let mv = format!(
        r#"{{"kind":"Effect","args":{{"result":2,"operation":{{"kind":"Move","args":{{"destination":{dest},"objects":{{"kind":"Selected","args":1}},"qualifiers":[]}}}}}}}}"#
    );
    let rest = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ReorderLibrary","args":{{"chooser":{YOU},"end":"Bottom","library_owner":{YOU},"order":"Random","objects":{{"kind":"InZone","args":{{"zone":"Library","objects":{{"kind":"Difference","args":{{"objects":{{"kind":"Observed","args":0}},"excluding":{{"kind":"Union","args":[{{"kind":"Transition","args":{{"phase":"Before","result":2}}}}]}}}}}}}}}}}}}}}}}}"#
    );
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":3}}],"color_indicator":[],"power_toughness":[3,3]}},"abilities":[{{"kind":"Triggered","args":{{"event":{EVENT},"intervening_if":null,"limits":{{"per_turn":null,"total":null}},"body":{{"instructions":[{look},{choose},{mv},{rest}]}}}}}}]}}"#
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

/// CR 508.4, 701.20e: "put a creature card from among them onto the battlefield
/// tapped and attacking that player" is a `LookTake` to `BattlefieldAttacking`.
#[test]
fn a_look_take_put_tapped_and_attacking_the_event_player_lowers() {
    let c = lower::lower(&card(&arrival(true, false, EVENT_SUBJECT))).expect("lowers");
    let [Ability::Triggered { body, .. }] = &c.abilities[..] else {
        panic!("one trigger, got {:?}", c.abilities);
    };
    let [Effect::Intervening(_), Effect::Library(l)] = &body.effects[..] else {
        panic!("the count condition then one library effect, got {:?}", body.effects);
    };
    let Library::LookTake { player, n, pick, upto, reveal, to, tapped } = &**l else {
        panic!("a look-take, got {l:?}");
    };
    assert_eq!(*player, PlayerRef::You);
    assert_eq!(*n, Num::Fixed(8));
    assert_eq!(*pick, Filter::Type(CardType::Creature));
    assert_eq!((*upto, *reveal, *to, *tapped), (1, false, Dest::BattlefieldAttacking, true));
}

/// CR 508.4: an arrival that is not tapped enters untapped, and with no player named its
/// controller chooses whom it attacks; the look and the pick are effects of their own.
#[test]
fn an_attacking_arrival_keeps_its_tapped_word_and_its_player() {
    for (label, dest, put) in [
        ("untapped", arrival(false, false, EVENT_SUBJECT), "tapped: false, counters: None, at: Some(EventSubject), walker: false"),
        ("no player named", arrival(true, false, "null"), "tapped: true, counters: None, at: None, walker: false"),
        ("or a planeswalker", arrival(true, true, EVENT_SUBJECT), "tapped: true, counters: None, at: Some(EventSubject), walker: true"),
    ] {
        let c = lower::lower(&card(&dest)).unwrap_or_else(|e| panic!("{label}: {e}"));
        let s = format!("{:?}", c.abilities);
        let want = format!("PutAttacking {{ from: Set(Moved(129)), controller: You, {put} }}");
        assert!(s.contains(&want), "{label}: {s}");
    }
}

/// CR 508.4: a named player other than the event's keeps the refusal.
#[test]
fn every_other_attacking_arrival_of_a_look_take_refuses() {
    assert!(lower::lower(&card(&arrival(true, false, YOU))).is_err(), "you refuses");
}
