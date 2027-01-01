//! One search of a library, a graveyard and a hand (`gx_front::lower::library::zones`,
//! CR 701.23a, 701.23b, 701.24a). All samples are hand-written JSON literals in the parser's
//! shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, PlayerRef};
use gx_front::ir::flow::Cond;
use gx_front::ir::library::{Library, SearchZones};
use gx_front::json;
use gx_front::lower::ability;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
const ONE: &str = r#"{"UpTo":{"kind":"Constant","args":1}}"#;

fn choice(count: &str, subtype: &str) -> String {
    format!(
        r#"{{"constraints":[],"count":{count},"filter":{{"kind":"Subtype","args":"{subtype}"}}}}"#
    )
}

/// A `Search` of your library and the zones `also`.
fn search(also: &str, either: bool, choices: &[String]) -> String {
    let choices = choices.join(",");
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"Search","args":{{"also":{also},"choices":[{choices}],"either":{either},"library_owner":{YOU},"outside":false,"searcher":{YOU},"top":null}}}}}}}}"#
    )
}

/// `if you search your library this way, shuffle`, of the search `r`.
fn shuffle_if_searched(r: u32) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Searched","args":{r}}},"then":{{"instructions":[{{"kind":"Effect","args":{{"result":9,"operation":{{"kind":"Shuffle","args":{{"players":{{"kind":"One","args":{YOU}}}}}}}}}}}]}},"otherwise":{{"instructions":[]}}}}}}"#
    )
}

/// What a spell of these instructions lowers to.
fn lowered(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let body = instructions.join(",");
    let spell = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{body}]}}}}}}"#
    );
    match ability::ability(&json::parse(spell.as_bytes()).expect("parses"))? {
        Ability::Spell(b) => Ok(b.effects),
        _ => panic!("not a spell"),
    }
}

/// The one search the instruction lowers to.
fn zones(text: String) -> Result<SearchZones, String> {
    match lowered(&[text])?.as_slice() {
        [Effect::Library(l)] => match &**l {
            Library::SearchZones(z) => Ok((**z).clone()),
            other => panic!("not a search of zones: {other:?}"),
        },
        other => panic!("not one instruction: {other:?}"),
    }
}

/// "And/or" asks about the library; "and" does not. The zones are those named.
#[test]
fn the_zones_and_the_question_are_read() {
    let one = [choice(ONE, "Forest")];
    for (also, graveyard, hand) in [
        (r#"["Graveyard"]"#, true, false),
        (r#"["Hand"]"#, false, true),
        (r#"["Graveyard","Hand"]"#, true, true),
    ] {
        for either in [true, false] {
            let z = zones(search(also, either, &one)).expect("lowers");
            assert_eq!(
                (z.asked, z.graveyard, z.hand, z.max, z.every, z.into),
                (either, graveyard, hand, 1, false, 0)
            );
            assert_eq!((z.searcher, z.owner), (PlayerRef::You, PlayerRef::You));
            assert_eq!(z.filters, [Filter::Subtype("Forest".into())]);
        }
    }
}

/// Two kinds with "and/or" are up to one card of each.
#[test]
fn two_kinds_are_one_search() {
    let two = [choice(ONE, "Forest"), choice(ONE, "Plains")];
    let z = zones(search(r#"["Graveyard"]"#, true, &two)).expect("lowers");
    assert_eq!(z.filters.len(), 2);
}

/// "If you search your library this way" is of the search before it, and of no other result.
#[test]
fn the_shuffle_hangs_on_that_search() {
    let s = search(r#"["Graveyard"]"#, true, &[choice(ONE, "Forest")]);
    let e = lowered(&[s.clone(), shuffle_if_searched(0)]).expect("lowers");
    let [Effect::Library(_), Effect::If { cond, then, .. }] = e.as_slice() else {
        panic!("not a search and a test: {e:?}");
    };
    assert_eq!(*cond, Cond::LibrarySearched);
    assert_eq!(then.len(), 1);
    assert_eq!(
        lowered(&[s, shuffle_if_searched(3)]).unwrap_err(),
        "shape:searched"
    );
    assert_eq!(
        lowered(&[shuffle_if_searched(0)]).unwrap_err(),
        "shape:searched"
    );
}

/// Every form left out refuses by name.
#[test]
fn the_forms_it_leaves_refuse_by_name() {
    let yard = r#"["Graveyard"]"#;
    let one = [choice(ONE, "Forest")];
    let two = [choice(ONE, "Forest"), choice(ONE, "Plains")];
    let no = |s: String| zones(s).unwrap_err();
    assert_eq!(no(search(yard, false, &two)), "shape:search also");
    assert_eq!(
        no(search(r#"["Graveyard","Graveyard"]"#, true, &one)),
        "shape:search also"
    );
    assert_eq!(no(search(r#"["Exile"]"#, true, &one)), "shape:search also");
    let bound = one[0].replace(r#""constraints":[]"#, r#""constraints":[{"kind":"X"}]"#);
    assert_eq!(no(search(yard, true, &[bound])), "shape:search constraint");
    let exact = choice(r#"{"Exactly":{"kind":"Constant","args":1}}"#, "Forest");
    assert_eq!(no(search(yard, true, &[exact])), "shape:search count");
    let outside = search(yard, true, &one).replace(r#""outside":false"#, r#""outside":true"#);
    assert_eq!(no(outside), "shape:search outside");
    let all = [choice(r#""All""#, "Forest"), choice(ONE, "Plains")];
    assert_eq!(no(search(yard, true, &all)), "shape:search count");
}

/// "All cards" is not "any number of cards", and the zones may be another player's (CR 701.23b).
#[test]
fn every_card_of_another_players_zones() {
    let read = |count: &str| {
        let s = search(r#"["Graveyard","Hand"]"#, false, &[choice(count, "Forest")]).replace(
            &format!(r#""library_owner":{YOU}"#),
            &format!(r#""library_owner":{TARGET}"#),
        );
        zones(s).expect("lowers")
    };
    let (all, any) = (read(r#""All""#), read(r#""AnyNumber""#));
    assert_eq!((all.owner, all.max, all.every), (PlayerRef::Target(0), u8::MAX, true));
    assert_eq!((any.owner, any.max, any.every), (PlayerRef::Target(0), u8::MAX, false));
}
