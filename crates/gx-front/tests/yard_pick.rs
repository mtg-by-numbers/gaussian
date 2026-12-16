//! A card chosen from a graveyard that is not the chooser's own
//! (`gx_front::lower::lanes::m1_t15`, `each_pick`; CR 608.2d, 400.3): one
//! `Effect::ChooseCards` pick list over the graveyards, put onto the battlefield
//! under the ability's controller. All samples are hand-written JSON in the
//! parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{ChooseCards, Destination, Effect};
use gx_front::ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

const ANY_YARD: &str = r#"{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"constraints":[],"count":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"kind":"All"},"zone":"Graveyard"}}},"kind":"Zone"},"player":{"kind":"AbilityController"}},"kind":"ChooseObjects"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":0,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":1},"kind":"Effect"}]}},"kind":"Spell"}"#;

const OPPONENTS_PUT: &str = r#"{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"binding":0,"body":{"instructions":[{"args":{"operation":{"args":{"constraints":[],"count":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"},"player":{"args":0,"kind":"Bound"}},"kind":"ChooseObjects"},"result":0},"kind":"Effect"}]},"in_chosen_direction":false,"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"starting_with":null},"kind":"ForEachPlayer"},{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":0,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}},"kind":"Spell"}"#;

const TARGET_PUTS: &str = r#"{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"constraints":[],"count":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Artifact","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"},"player":{"args":{"index":0,"slot":0},"kind":"Target"}},"kind":"ChooseObjects"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":0,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}},"kind":"Spell"}"#;

const EACH_YARD: &str = r#"{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":10,"kind":"Constant"},"players":{"kind":"All"}},"kind":"Mill"},"result":4294967295},"kind":"Effect"},{"args":{"binding":0,"body":{"instructions":[{"args":{"operation":{"args":{"constraints":[],"count":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":"Planeswalker","kind":"CardType"}],"kind":"AnyOf"},"kind":"Card","scope":{"Players":{"players":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"},"player":{"kind":"AbilityController"}},"kind":"ChooseObjects"},"result":0},"kind":"Effect"}]},"in_chosen_direction":false,"players":{"kind":"All"},"starting_with":null},"kind":"ForEachPlayer"},{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":0,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":4294967294},"kind":"Effect"},{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"Add":["Phyrexian"]},"kind":"Subtypes"}],"duration":"Indefinite","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967293},"kind":"Effect"}]}},"kind":"Spell"}"#;

fn effects(src: &str) -> Vec<Effect> {
    let v: Value = parse(src.as_bytes()).expect("sample JSON parses");
    match ability::ability(&v) {
        Ok(Ability::Spell(body)) => body.effects,
        other => panic!("the spell lowers, got {other:?}"),
    }
}

fn pick(e: &Effect) -> &ChooseCards {
    let Effect::ChooseCards(p) = e else {
        panic!("a pick list, got {e:?}");
    };
    p
}

/// CR 608.2d, 400.3: "a card from a graveyard" is one pick list over every
/// graveyard, entering under the chooser, who is the controller.
#[test]
fn a_card_of_any_graveyard_is_one_pick_list() {
    let es = effects(ANY_YARD);
    let p = pick(&es[0]);
    assert_eq!(p.player, PlayerRef::You);
    assert_eq!(p.n, 1);
    assert!(!p.upto);
    assert_eq!(p.to, None);
    let ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::All), .. } = &p.set else {
        panic!("every graveyard, got {:?}", p.set);
    };
}

/// CR 110.2a, 608.2d: another player picks from their own graveyard and the
/// card enters under the ability's controller.
#[test]
fn another_players_pick_enters_under_the_controller() {
    let es = effects(TARGET_PUTS);
    let p = pick(&es[0]);
    assert!(matches!(p.player, PlayerRef::Target(0)));
    assert_eq!(p.to, Some(Destination::BattlefieldYours));
}

/// CR 101.4, 608.2c: the move after the loop is each seat's destination.
#[test]
fn a_move_after_the_loop_is_the_loops_destination() {
    let es = effects(OPPONENTS_PUT);
    let Effect::ForEachPlayer(each) = &es[0] else {
        panic!("a loop, got {:?}", es[0]);
    };
    let [e] = each.body.as_slice() else {
        panic!("one pick per seat");
    };
    assert_eq!(pick(e).to, Some(Destination::BattlefieldYours));
    assert_eq!(es.len(), 1, "the move is the loop's own");
}

/// CR 608.2d: the controller picks a card of each player's graveyard.
#[test]
fn the_controller_picks_from_each_players_graveyard() {
    let es = effects(EACH_YARD);
    let Some(Effect::ForEachPlayer(each)) = es.iter().find(|e| matches!(e, Effect::ForEachPlayer(_))) else {
        panic!("a loop, got {es:?}");
    };
    let p = pick(&each.body[0]);
    assert_eq!(p.player, PlayerRef::You);
    assert_eq!(p.to, None);
}
