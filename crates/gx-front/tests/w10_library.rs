//! The library family (`gx_front::lower::library`): a search of your own
//! library, a shuffle, and a put of the cards a search found lower to
//! `Effect::Library` (CR 701.23, 701.24, 400.6, 614.1d); so do a scry and a
//! surveil of a constant amount for you (CR 701.22, 701.25). Every other
//! shape refuses by name. The library family edits this
//! file alone.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{Filter, PlayerRef, PlayerSet, Supertype};
use gx_front::ir::library::{Chosen, Dest, Library};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, library};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;

/// A `Search` with one choice, as text.
fn search_text(count: &str) -> String {
    format!(
        r#"{{"kind":"Search","args":{{"also":[],"choices":[{{"constraints":[],"count":{count},
        "filter":{{"args":[{{"args":"Basic","kind":"Supertype"}},{{"args":"Land","kind":"CardType"}}],"kind":"AllOf"}}}}],
        "either":false,"library_owner":{YOU},"outside":false,"searcher":{YOU},"top":null}}}}"#
    )
}

fn search(count: &str) -> Value {
    json(&search_text(count))
}

fn up_to(n: u8) -> String {
    format!(r#"{{"UpTo":{{"args":{n},"kind":"Constant"}}}}"#)
}

fn put_text(destination: &str, selected: u8) -> String {
    format!(
        r#"{{"kind":"Move","args":{{"objects":{{"kind":"Selected","args":{selected}}},
        "destination":{destination},"qualifiers":[]}}}}"#
    )
}

const BATTLEFIELD_TAPPED: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],
    "states":[],"tapped":true},"controller":{"Player":{"kind":"AbilityController"}}}}"#;

/// A `Scry` or `Surveil` of `amount` for `who`, as the parser writes it.
fn look(k: &str, amount: &str, who: &str) -> Value {
    json(&format!(
        r#"{{"kind":"{k}","args":{{"amount":{amount},"players":{{"kind":"One","args":{who}}}}}}}"#
    ))
}

/// `op` as the instruction right after a search that kept its cards as
/// result 0 (CR 701.23): a move of selected cards names that search.
fn after_search(op: &str) -> Result<Effect, String> {
    let body = json(&format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"result":0,"operation":{}}}}},
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{}}}}}]}}"#,
        search_text(&up_to(1)),
        op
    ));
    let b = ability::body(Some(&body), Vec::new())?;
    b.effects.get(1).cloned().ok_or_else(|| "one effect".into())
}

fn lowered_put(op: &str) -> Library {
    match after_search(op) {
        Ok(Effect::Library(l)) => *l,
        other => panic!("not a library effect: {other:?}"),
    }
}

fn lowered(op: &Value) -> Library {
    match ability::effect(op) {
        Ok(Effect::Library(l)) => *l,
        other => panic!("not a library effect: {other:?}"),
    }
}

#[test]
fn library_registers_its_kinds() {
    for k in [
        "Operation::Search",
        "Operation::Shuffle",
        "Operation::Scry",
        "Operation::Surveil",
        "MovementDestination::Battlefield",
        "EntryController::Player",
        "EntryController::Owner",
        "ObjectSet::Selected",
        "Count::UpTo",
    ] {
        assert!(library::KINDS.contains(&k), "{k}");
    }
}

/// CR 701.23a: up to one basic land from your own library, kept in result 0.
#[test]
fn a_search_for_up_to_one_card_lowers() {
    let l = lowered(&search(&up_to(1)));
    let Library::Search {
        searcher,
        owner,
        filter,
        max,
        exact,
        into,
    } = l
    else {
        panic!("{l:?}");
    };
    assert_eq!((searcher, owner), (PlayerRef::You, PlayerRef::You));
    assert_eq!((max, exact, into), (1, false, 0));
    let Filter::AllOf(parts) = filter else {
        panic!("{filter:?}");
    };
    assert!(parts.contains(&Filter::Supertype(Supertype::Basic)));
}

/// CR 701.23b, 701.23d: "exactly N" is exact; "up to N" is not.
#[test]
fn exactly_n_is_an_exact_search() {
    let c = r#"{"Exactly":{"args":2,"kind":"Constant"}}"#;
    let Library::Search { max, exact, .. } = lowered(&search(c)) else {
        panic!()
    };
    assert_eq!((max, exact), (2, true));
}

/// CR 701.23c, 701.23d: "search your library for a card" (`AsManyAsCan 1`)
/// names a quantity, so it is exact too.
#[test]
fn a_card_is_an_exact_search() {
    let c = r#"{"AsManyAsCan":{"args":1,"kind":"Constant"}}"#;
    let Library::Search { max, exact, .. } = lowered(&search(c)) else {
        panic!("a search");
    };
    assert_eq!((max, exact), (1, true));
}

/// CR 701.23a, 701.23b: "any number of" is an unbounded, inexact search
/// (SEARCH's count 255), so the searcher may find none.
#[test]
fn a_search_for_any_number_lowers_unbounded_and_inexact() {
    let Library::Search { max, exact, .. } = lowered(&search(r#""AnyNumber""#)) else {
        panic!("a search");
    };
    assert_eq!((max, exact), (255, false));
}

/// "Any number of" is exempt from the kind gate only when every use in the
/// ability is a search's count: any other (a target's count, the target
/// half) keeps the count's refusal.
#[test]
fn any_number_outside_a_search_is_not_exempt() {
    let whole = |body: &str| {
        json(&format!(
            r#"{{"kind":"Spell","args":{{"body":{{"instructions":[{body}]}}}}}}"#
        ))
    };
    let target = r#"{"kind":"Targets","args":{"count":"AnyNumber"}}"#;
    let any = search_text(r#""AnyNumber""#);
    assert!(library::search_any_number(&whole(&any)));
    assert!(!library::search_any_number(&whole(&format!(
        "{any},{target}"
    ))));
    assert!(!library::search_any_number(&whole(target)));
    assert!(!library::search_any_number(&whole(&search_text(&up_to(1)))));
}

/// CR 701.24a: a shuffle of your library.
#[test]
fn a_shuffle_lowers() {
    let op = json(&format!(
        r#"{{"kind":"Shuffle","args":{{"excluding":null,"players":{{"args":{YOU},"kind":"One"}}}}}}"#
    ));
    assert_eq!(
        lowered(&op),
        Library::Shuffle(PlayerSet::One(PlayerRef::You))
    );
}

/// CR 400.6, 614.1d, 110.2a: the found card onto the battlefield tapped under
/// your control, or into your hand or graveyard.
#[test]
fn a_put_of_the_found_cards_lowers() {
    assert_eq!(
        lowered_put(&put_text(BATTLEFIELD_TAPPED, 0)),
        Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Battlefield,
            tapped: true,
            controller: PlayerRef::You,
        }
    );
    let untapped = BATTLEFIELD_TAPPED.replace("\"tapped\":true", "\"tapped\":false");
    let Library::Put { tapped, .. } = lowered_put(&put_text(&untapped, 0)) else {
        panic!()
    };
    assert!(!tapped);
    let owner =
        BATTLEFIELD_TAPPED.replace(r#"{"Player":{"kind":"AbilityController"}}"#, r#""Owner""#);
    let Library::Put { controller, .. } = lowered_put(&put_text(&owner, 0)) else {
        panic!()
    };
    assert_eq!(controller, PlayerRef::You);
    let hand = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
    let Library::Put { to, .. } = lowered_put(&put_text(hand, 0)) else {
        panic!()
    };
    assert_eq!(to, Dest::Zone(Destination::Hand));
    let gy = r#"{"OwnersGraveyard":{"counters":[],"states":[]}}"#;
    let Library::Put { to, .. } = lowered_put(&put_text(gy, 0)) else {
        panic!()
    };
    assert_eq!(to, Dest::Zone(Destination::Graveyard));
}

/// Every shape the family leaves refuses by name.
#[test]
fn the_shapes_it_leaves_refuse_by_name() {
    let r = |op: Value| refusal(ability::effect(&op));
    let var = |from: &str, to: &str| json(&search_text(&up_to(1)).replacen(from, to, 1));
    assert_eq!(
        r(var(r#""either":false"#, r#""either":true"#)),
        "shape:search either"
    );
    assert_eq!(
        r(var(r#""outside":false"#, r#""outside":true"#)),
        "shape:search outside"
    );
    assert_eq!(
        r(var(
            r#""top":null"#,
            r#""top":{"kind":"Constant","args":3}"#
        )),
        "shape:search top"
    );
    assert_eq!(
        r(var(r#""also":[]"#, r#""also":[{"kind":"Constant"}]"#)),
        "shape:search also"
    );
    assert_eq!(
        r(search(r#"{"Any":{"args":1,"kind":"Constant"}}"#)),
        "shape:search count"
    );
    let target = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
    let owner = format!(r#""library_owner":{target}"#);
    assert_eq!(
        r(var(&format!(r#""library_owner":{YOU}"#), &owner)),
        "engine:search another library"
    );
    let who = format!(r#""searcher":{target}"#);
    assert_eq!(
        r(var(&format!(r#""searcher":{YOU}"#), &who)),
        "shape:search searcher"
    );
    let two = search_text(&up_to(1)).replacen(
        r#""choices":["#,
        &format!(
            r#""choices":[{{"constraints":[],"count":{},"filter":{{"kind":"Any"}}}},"#,
            up_to(2)
        ),
        1,
    );
    // Two choices that are not each "up to one" are not a pair (`search_pair`).
    assert_eq!(r(json(&two)), "shape:search choices");
    let excl = json(&format!(
        r#"{{"kind":"Shuffle","args":{{"excluding":{{"kind":"Any"}},"players":{{"args":{YOU},"kind":"One"}}}}}}"#
    ));
    assert_eq!(r(excl), "shape:shuffle excluding");
    // An arrival with a counter, another result, a controller of its own.
    let counters = BATTLEFIELD_TAPPED.replace(r#""counters":[]"#, r#""counters":[1]"#);
    assert_eq!(refusal(after_search(&put_text(&counters, 0))), "shape:arrival");
    assert_eq!(refusal(after_search(&put_text(BATTLEFIELD_TAPPED, 1))), "shape:selected");
    let theirs = BATTLEFIELD_TAPPED.replace(
        r#""controller":null"#,
        r#""controller":{"Player":{"kind":"AbilityController"}}"#,
    );
    assert_eq!(refusal(after_search(&put_text(&theirs, 0))), "shape:arrival");
}

/// The ops it does not take keep today's refusals: a scry or surveil that
/// is not a constant 0 to 6 for you, and a move of selected objects to a zone the
/// family does not put into. A move of a non-selected object set onto the
/// battlefield lowers to `Library::Put { from: Chosen::Set(..), to: Dest::Battlefield, .. }`.
#[test]
fn what_it_does_not_take_keeps_todays_refusal() {
    for k in ["Scry", "Surveil"] {
        let e = json(&format!(r#"{{"kind":"{k}","args":{{}}}}"#));
        assert!(library::effect(k, &e).is_none(), "{k}");
        assert_eq!(refusal(ability::effect(&e)), format!("Operation::{k}"));
        // A variable amount, a seventh card, another player: not taken.
        for (n, who) in [
            (r#"{"kind":"AnnouncedX"}"#, YOU),
            (r#"{"kind":"Constant","args":7}"#, YOU),
            (r#"{"kind":"Constant","args":-1}"#, YOU),
            (r#"{"kind":"Constant","args":1}"#, r#"{"kind":"Acting"}"#),
        ] {
            let e = look(k, n, who);
            let a = e.get("args").unwrap();
            assert!(library::effect(k, a).is_none(), "{k} {n} {who}");
            assert_eq!(refusal(ability::effect(&e)), format!("Operation::{k}"));
        }
    }
    let exile = r#"{"Exile":{"visibility":"FaceDown"}}"#;
    assert_eq!(
        refusal(after_search(&put_text(exile, 0))),
        "ObjectSet::Selected"
    );
    let of_source = json(&format!(
        r#"{{"kind":"Move","args":{{"objects":{{"kind":"One","args":{{"kind":"Source"}}}},
        "destination":{BATTLEFIELD_TAPPED},"qualifiers":[]}}}}"#
    ));
    assert_eq!(
        lowered(&of_source),
        Library::Put {
            from: Chosen::Set(gx_front::ir::filter::ObjSet::One(
                gx_front::ir::filter::ObjRef::Source
            )),
            to: Dest::Battlefield,
            tapped: true,
            controller: PlayerRef::You,
        }
    );
}

/// CR 701.22a, 701.25a: a scry or surveil of a constant amount for you
/// lowers to `Library::Scry` or `Library::Surveil`, from 0 up to six.
#[test]
fn a_scry_and_a_surveil_of_a_constant_lower() {
    use gx_front::ir::value::Value as Amount;
    for n in 0..=6 {
        let c = format!(r#"{{"kind":"Constant","args":{n}}}"#);
        assert_eq!(
            lowered(&look("Scry", &c, YOU)),
            Library::Scry(PlayerRef::You, Amount::Fixed(n))
        );
        assert_eq!(
            lowered(&look("Surveil", &c, YOU)),
            Library::Surveil(PlayerRef::You, Amount::Fixed(n))
        );
    }
}
