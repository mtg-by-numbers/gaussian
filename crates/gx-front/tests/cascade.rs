//! Cascade (`gx_front::lower::mech::kw3::cascade`; CR 702.85a): the printed
//! keyword lowers to the spell's own cast trigger, whose effect exiles from
//! the top until a nonland card of lesser mana value than the spell's, may
//! cast it free with a cap of one less, and puts a card not cast on the
//! bottom with the rest. A cascade node with an amount, a cost or a filter
//! refuses by its mechanic name.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::arith::Expr;
use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Prop};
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
