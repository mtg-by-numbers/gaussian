//! The M1P-19 lane (`gx_front::lower::lanes::m1p_choose`): "discard any number
//! of cards, then draw that many cards" lowers to `Discard::AnyNumber` and a
//! draw of the cards it moved (CR 701.9b, 608.2d, 608.2c); any other choice
//! keeps its refusal. The samples are written by hand in the parser's shape:
//! no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::discard::Discard;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::ability;

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

/// A chapter-II trigger whose body chooses `count` cards of the controller's
/// hand, discards them, then draws as many as were discarded.
fn chapter(count: &str, chooser: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
        "event":{{"SagaChapter":2}},"intervening_if":null,
        "limits":{{"per_turn":null,"total":null}},"body":{{"instructions":[
        {{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{
          "constraints":[],"count":{count},"player":{{"kind":"{chooser}"}},
          "objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card",
            "scope":{{"Players":{{"players":{YOU},"zone":"Hand"}}}}}}}}}}}}}}}},
        {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"DiscardObjects",
          "args":{{"objects":{{"args":0,"kind":"Selected"}}}}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Draw","args":{{
          "players":{YOU},"amount":{{"kind":"CountObjects","args":{{"kind":"Transition",
          "args":{{"phase":"Before","result":1}}}}}}}}}}}}}}]}}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn effects(a: &Ability) -> &[Effect] {
    match a {
        Ability::Triggered { body, .. } => &body.effects,
        other => panic!("not a trigger: {other:?}"),
    }
}

/// Red on origin/main: the pair refuses by its kinds.
#[test]
fn discard_any_number_then_draw_that_many_lowers() {
    let a = ability(&chapter(r#""AnyNumber""#, "AbilityController")).expect("the chapter lowers");
    assert_eq!(
        effects(&a),
        [
            Effect::Discard(Box::new(Discard::AnyNumber)),
            Effect::Draw(
                PlayerSet::One(PlayerRef::You),
                Num::Count(Box::new(ObjSet::Moved(0)))
            ),
        ]
    );
}

/// Another chooser is not the pair, and its refusal stays.
#[test]
fn other_choices_keep_their_refusal() {
    assert!(ability(&chapter(r#""AnyNumber""#, "EachOpponent")).is_err());
}

/// X cards are a pick of X cards that is kept, and the kept cards are discarded (`lanes::pick_set`;
/// CR 107.3a, 608.2d).
#[test]
fn x_cards_are_a_kept_pick_of_x() {
    let x = r#"{"AsManyAsCan":{"kind":"AnnouncedX"}}"#;
    let a = ability(&chapter(x, "AbilityController")).expect("the chapter lowers");
    let [Effect::Pick(p), Effect::Kept(_, put), Effect::Draw(..)] = effects(&a) else {
        panic!("a pick, a discard and a draw, got {:?}", effects(&a));
    };
    assert_eq!((&p.n, p.up_to, p.at_random), (&Some(Num::X), false, false));
    let kept = Discard::Objects(ObjSet::Moved(p.keep));
    assert_eq!(&**put, &Effect::Discard(Box::new(kept)));
}

/// A fixed count is a pick of that many cards, compulsory or up to it (`lanes::picked_discard`;
/// CR 608.2d, 609.3), and the draw still counts the cards it moved.
#[test]
fn a_fixed_count_lowers_to_a_pick() {
    for (word, upto) in [("AsManyAsCan", false), ("UpTo", true)] {
        let count = format!(r#"{{"{word}":{{"args":2,"kind":"Constant"}}}}"#);
        let a = ability(&chapter(&count, "AbilityController")).expect("the chapter lowers");
        assert_eq!(
            effects(&a),
            [
                Effect::Discard(Box::new(Discard::Picked {
                    player: PlayerRef::You,
                    filter: Filter::Any,
                    n: 2,
                    upto,
                })),
                Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Num::Count(Box::new(ObjSet::Moved(0)))
                ),
            ]
        );
    }
}
