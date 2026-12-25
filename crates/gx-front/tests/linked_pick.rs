//! A pick among the cards exiled with the source (`gx_front::lower::lanes::
//! linked_pick`; CR 607.2a, 608.2d): one `Effect::ChooseCards` pick list over
//! the linked set (`ExiledWith { link: 0 }`), narrowed by the other members of
//! an `AllOf`, then the move to a hand or onto the battlefield. All samples
//! are hand-written JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{ChooseCards, Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

/// A spell whose body is a pick of `objects` by `player`, then a move of the
/// pick to `dest`.
fn spell(player: &str, objects: &str, dest: &str) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"constraints":[],"count":{{"AsManyAsCan":{{"args":1,"kind":"Constant"}}}},"objects":{objects},"player":{player}}},"kind":"ChooseObjects"}},"result":0}},"kind":"Effect"}},{{"args":{{"operation":{{"args":{{"destination":{dest},"objects":{{"args":0,"kind":"Selected"}},"qualifiers":[]}},"kind":"Move"}},"result":4294967295}},"kind":"Effect"}}]}}}},"kind":"Spell"}}"#
    )
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const LINK: &str = r#"{"args":{"kind":"Source"},"kind":"ExiledWith"}"#;
const ONTO: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;

fn exile(filter: &str) -> String {
    format!(r#"{{"args":{{"filter":{filter},"kind":"Card","scope":{{"Shared":"Exile"}}}},"kind":"Zone"}}"#)
}

fn lowered(src: &str) -> Result<Vec<Effect>, String> {
    let v: Value = parse(src.as_bytes()).expect("sample JSON parses");
    match ability::ability(&v) {
        Ok(Ability::Spell(body)) => Ok(body.effects),
        Ok(other) => panic!("a spell, got {other:?}"),
        Err(e) => Err(e),
    }
}

fn pick(es: &[Effect]) -> &ChooseCards {
    match es {
        [Effect::ChooseCards(p)] => p,
        other => panic!("one pick list, got {other:?}"),
    }
}

/// CR 607.2a, 110.2a: "a creature card exiled with this onto the battlefield
/// under your control" is the linked set narrowed to creature cards, entering
/// under the controller.
#[test]
fn a_creature_card_exiled_with_this_enters() {
    let all = format!(r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{LINK}],"kind":"AllOf"}}"#);
    let es = lowered(&spell(YOU, &exile(&all), ONTO)).expect("the pick lowers");
    let p = pick(&es);
    assert_eq!(p.player, PlayerRef::You);
    assert_eq!((p.n, p.upto, p.to), (1, false, None));
    assert_eq!(
        p.set,
        ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::ExiledWith { link: 0 }]),
        }
    );
}

/// CR 607.2a, 400.6: "a card exiled with this to its owner's hand".
#[test]
fn a_card_exiled_with_this_returns_to_hand() {
    let es = lowered(&spell(YOU, &exile(LINK), HAND)).expect("the pick lowers");
    let p = pick(&es);
    assert_eq!(p.to, Some(Destination::Hand));
    assert_eq!(p.set, ObjSet::Zone { zone: Zone::Exile, players: None, filter: Filter::ExiledWith { link: 0 } });
}

/// The link written as membership of the linked set (`InSet`) is the same set.
#[test]
fn membership_of_the_linked_set_is_the_link() {
    let inset = format!(r#"{{"args":{},"kind":"InSet"}}"#, exile(LINK));
    let all = format!(r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{inset}],"kind":"AllOf"}}"#);
    let es = lowered(&spell(YOU, &exile(&all), ONTO)).expect("the pick lowers");
    let ObjSet::Zone { filter: Filter::AllOf(v), .. } = &pick(&es).set else {
        panic!("a narrowed linked set");
    };
    assert_eq!(v.last(), Some(&Filter::ExiledWith { link: 0 }));
}

/// Another chooser picks out of the linked set by `Effect::Pick` (`pick_set.rs`); so do
/// cards not linked to the source.
#[test]
fn other_shapes_are_a_plain_pick() {
    let target = r#"{"args":{"index":0,"slot":0},"kind":"Target"}"#;
    let other = lowered(&spell(target, &exile(LINK), HAND)).expect("another chooser");
    assert!(matches!(other.first(), Some(Effect::Pick(_))), "{other:?}");
    let any = r#"{"args":"Creature","kind":"CardType"}"#;
    let any = lowered(&spell(YOU, &exile(any), HAND)).expect("every exiled card");
    assert!(matches!(any.first(), Some(Effect::Pick(_))), "{any:?}");
}
