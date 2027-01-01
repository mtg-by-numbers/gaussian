//! The row of an action with a card in an opening hand (CR 103.6): `On::OpeningHand` with nobody to
//! hear it. What a reveal does (103.6b) is over at once, so its body holds delayed triggers alone.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::On;

#[test]
fn the_row_says_which_action_and_refuses_a_body_that_could_wait() {
    let st = Subtypes::default();
    let row = |reveal, body: &Body| {
        layout::trigger_row(&TriggerEvent::OpeningHand { reveal }, body, &st)
    };
    for (reveal, what) in [(false, 0), (true, 1)] {
        let r = row(reveal, &Body::default()).expect("the row compiles");
        assert_eq!(r.on, On::OpeningHand(what));
    }
    let you = PlayerSet::One(PlayerRef::You);
    let draws = Body {
        effects: vec![Effect::Draw(you, Value::Fixed(1))],
        ..Default::default()
    };
    let refused = row(true, &draws).expect_err("a draw is refused");
    assert_eq!(refused, "engine:opening hand body");
}
