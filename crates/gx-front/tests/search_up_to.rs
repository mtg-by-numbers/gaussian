//! A library search for up to a counted number of cards
//! (`gx_front::lower::library`, CR 107.3, 701.23a). All samples are
//! hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::Filter;
use gx_front::ir::library::Library;
use gx_front::ir::value::Value;
use gx_front::json;
use gx_front::lower::ability;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const X: &str = r#"{"kind":"AnnouncedX"}"#;
const TAPPED: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Tapped"}]}}}}"#;

/// What a spell of a search with this `count` word lowers to.
fn lowered(count: &str, owner: &str) -> Result<Library, String> {
    constrained("", count, owner)
}

/// [`lowered`] with the constraints `ks` on the choice.
fn constrained(ks: &str, count: &str, owner: &str) -> Result<Library, String> {
    let choice = format!(
        r#"{{"constraints":[{ks}],"count":{count},"filter":{{"kind":"Subtype","args":"Forest"}}}}"#
    );
    let body = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"Search","args":{{"also":[],"choices":[{choice}],"either":false,"library_owner":{owner},"outside":false,"searcher":{YOU},"top":null}}}}}}}}"#
    );
    let spell = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{body}]}}}}}}"#
    );
    let Ability::Spell(b) = ability::ability(&json::parse(spell.as_bytes()).expect("parses"))?
    else {
        panic!("not a spell");
    };
    match b.effects.as_slice() {
        [Effect::Library(l)] => Ok((**l).clone()),
        other => panic!("not one library instruction: {other:?}"),
    }
}

/// "Up to X" is a search whose maximum is X, read before the search.
#[test]
fn up_to_x_is_a_counted_search() {
    let count = format!(r#"{{"UpTo":{X}}}"#);
    let Ok(Library::SearchUpTo {
        filter, max, into, ..
    }) = lowered(&count, YOU)
    else {
        panic!("not a counted search");
    };
    assert_eq!(max, Value::X);
    assert_eq!(filter, Filter::Subtype("Forest".into()));
    assert_eq!(into, 0);
}

/// "Up to as many as there are tapped creatures" counts objects.
#[test]
fn up_to_a_count_of_objects_is_a_counted_search() {
    let count = format!(r#"{{"UpTo":{TAPPED}}}"#);
    let Ok(Library::SearchUpTo { max, .. }) = lowered(&count, YOU) else {
        panic!("not a counted search");
    };
    assert!(matches!(max, Value::Count(_)), "{max:?}");
}

/// A constant keeps the plain search, and an exact counted number, which
/// "up to" does not name, keeps its refusal.
#[test]
fn a_constant_is_plain_and_an_exact_counted_number_refuses() {
    assert!(matches!(
        lowered(r#"{"UpTo":{"kind":"Constant","args":2}}"#, YOU),
        Ok(Library::Search { max: 2, .. })
    ));
    for word in ["Exactly", "AsManyAsCan"] {
        let count = format!(r#"{{"{word}":{X}}}"#);
        assert_eq!(lowered(&count, YOU).unwrap_err(), "shape:search count");
    }
}

/// Another player's library stays refused by name.
#[test]
fn another_library_stays_refused() {
    let count = format!(r#"{{"UpTo":{X}}}"#);
    let other = r#"{"kind":"One","args":{"kind":"Opponent"}}"#;
    assert!(lowered(&count, other).is_err());
}

/// "With different names" is a counted search whatever its number is; beside another constraint, or
/// with an exact number, it refuses (CR 201.2c, 701.23b).
#[test]
fn different_names_is_a_counted_search() {
    let names = r#""DifferentNames""#;
    let two = r#"{"kind":"Constant","args":2}"#;
    for (n, want) in [(two, Value::Fixed(2)), (X, Value::X)] {
        let Ok(Library::SearchUpTo { max, distinct, .. }) =
            constrained(names, &format!(r#"{{"UpTo":{n}}}"#), YOU)
        else {
            panic!("not a counted search");
        };
        assert_eq!((max, distinct), (want, true));
    }
    let exact = format!(r#"{{"Exactly":{two}}}"#);
    let up = format!(r#"{{"UpTo":{two}}}"#);
    assert_eq!(
        constrained(names, &exact, YOU).unwrap_err(),
        "shape:search count"
    );
    let both = format!(r#"{names},"AtRandom""#);
    assert!(constrained(&both, &up, YOU).is_err());
}
