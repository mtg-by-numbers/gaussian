//! Cascade (`gx_front::lower::mech::kw3::cascade`; CR 702.85a): the printed
//! keyword lowers to the spell's own cast trigger, whose effect exiles from
//! the top until a nonland card of lesser mana value than the spell's, may
//! cast it free with a cap of one less, and puts a card not cast on the
//! bottom with the rest. A cascade node with an amount, a cost or a filter
//! refuses by its mechanic name. Ripple (CR 702.60a) is a cast trigger of the same form.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::arith::Expr;
use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_front::ir::library::{Dest, Library, Rest};
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::mech;

fn node(amount: &str) -> Value {
    parse(
        format!(
            r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":{amount},"cost":null,"filter":null,
            "mechanic":"Cascade"}}}}}}}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

/// The spell's own mana value, read as the ability resolves.
fn spell() -> Num {
    Num::Expr(Box::new(Expr::Of(Prop::ManaValue, ObjRef::Source)))
}

/// CR 702.85a: one cast trigger of the spell itself.
#[test]
fn cascade_is_the_spells_own_cast_trigger() {
    let a = mech::ability(&node("null"))
        .expect("taken")
        .expect("lowers");
    let Ability::Triggered { event, body } = a else {
        panic!("a triggered ability");
    };
    assert_eq!(
        event,
        TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::SameObject(ObjRef::Source),
        }
    );
    assert!(body.targets.is_empty());
    let [Effect::Library(l)] = body.effects.as_slice() else {
        panic!("one library effect");
    };
    assert_eq!(
        **l,
        Library::RevealUntilRest {
            player: PlayerRef::You,
            filter: Filter::AllOf(vec![
                Filter::Not(Box::new(Filter::Type(CardType::Land))),
                Filter::Compare(Prop::ManaValue, Cmp::Lt, spell()),
            ]),
            to: Dest::Zone(Destination::LibraryBottom),
            rest: Rest::Bottom,
            cast_free: Some(Num::Expr(Box::new(Expr::Sub(spell(), Num::Fixed(1))))),
            into: 0,
        }
    );
}

/// A cascade node with an amount is not the printed keyword: it refuses by
/// name.
#[test]
fn cascade_with_an_amount_refuses() {
    let n = node(r#"{"kind":"Constant","args":2}"#);
    assert_eq!(
        mech::ability(&n).expect("taken"),
        Err("engine:mechanic Cascade".to_owned())
    );
}

/// The ripple node with `amount`.
fn ripple(amount: &str) -> Value {
    let text = format!(
        r#"{{"kind":"Mechanic","args":{{"amount":{amount},"cost":null,"filter":null,"mechanic":"Ripple"}}}}"#
    );
    parse(text.as_bytes()).expect("sample JSON parses")
}

/// CR 702.60a: the spell's own cast trigger, one "you may" over the reveal, the casts and the bottom.
#[test]
fn ripple_reveals_that_many_cards_and_casts_the_ones_of_its_name() {
    let a = mech::ability(&ripple(r#"{"kind":"Constant","args":4}"#));
    let Ability::Triggered { event, body } = a.expect("taken").expect("lowers") else {
        panic!("a triggered ability");
    };
    assert_eq!(
        event,
        TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::SameObject(ObjRef::Source),
        }
    );
    let [Effect::May(steps)] = body.effects.as_slice() else {
        panic!("one choice: {body:?}");
    };
    let [
        Effect::Library(l),
        Effect::PlayCards(p),
        Effect::Move(rest, to),
    ] = steps.as_slice()
    else {
        panic!("a reveal, the casts and the rest: {steps:?}");
    };
    assert!(matches!(
        **l,
        Library::RevealTops {
            players: PlayerSet::One(PlayerRef::You),
            n: Num::Fixed(4)
        }
    ));
    let shown = |f| ObjSet::MovedWhere(0, Box::new(f));
    assert_eq!(p.set, shown(Filter::SharesNameWith(ObjRef::Source)));
    assert!(p.free && p.count == u8::MAX);
    assert_eq!(*rest, shown(Filter::Zone(Zone::Library)));
    assert_eq!(*to, Destination::LibraryBottom);
}

/// Ripple without a number, or with one worked out, refuses by name.
#[test]
fn ripple_without_a_fixed_amount_refuses() {
    for amount in ["null", r#"{"kind":"CastX","args":{"kind":"Source"}}"#] {
        assert_eq!(
            mech::ability(&ripple(amount)).expect("taken"),
            Err("engine:mechanic Ripple".to_owned())
        );
    }
}
