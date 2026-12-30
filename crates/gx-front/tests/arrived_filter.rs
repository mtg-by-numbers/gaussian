//! Lowering of `ObjectFilter::ArrivedThisTurn` (CR 400.7, 404.1, 500.4): "put into a
//! graveyard from the battlefield / from a library / from anywhere this turn" lowers to
//! `Filter::ArrivedThisTurn` with every field read; a zone the engine's arrival code
//! cannot tell apart keeps the refusal by name.

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::filter::filter;
use gx_ir::filter::{Arrival, CardType, CombatHistory, Filter, Zone};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The three shapes of the release lower, alone and inside the nonland conjunction.
#[test]
fn the_release_shapes_lower_and_read_every_field() {
    let cases = [
        (r#"{"kind":"ArrivedThisTurn","args":{"from":"Battlefield"}}"#, Arrival::From(Zone::Battlefield)),
        (r#"{"kind":"ArrivedThisTurn","args":{"from":"Library"}}"#, Arrival::From(Zone::Library)),
        (r#"{"kind":"ArrivedThisTurn","args":{"from":null}}"#, Arrival::Anywhere),
    ];
    for (raw, from) in cases {
        let v = json(raw);
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("arrival lowers"), Filter::ArrivedThisTurn(from), "{raw}");
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields for {raw}: {unread:?}");
    }
    let v = json(
        r#"{"kind":"AllOf","args":[{"kind":"Not","args":{"kind":"CardType","args":"Land"}},
            {"kind":"ArrivedThisTurn","args":{"from":"Battlefield"}}]}"#,
    );
    let want = Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Type(CardType::Land))),
        Filter::ArrivedThisTurn(Arrival::From(Zone::Battlefield)),
    ]);
    assert_eq!(filter(&v).expect("the nonland count lowers"), want);
}

/// The same facts in the words of an event (CR 700.4, 404.1), and two narrower ones: "milled" is not
/// every card put there from a library (CR 701.17a), and "discarded" (701.9a) holds a cycled card
/// (702.29a). Another window is another question and refuses.
#[test]
fn the_event_form_lowers_and_its_neighbours_refuse() {
    let of = |event: &str, window: &str| {
        filter(&json(&format!(
            r#"{{"kind":"History","args":{{"event":"{event}","window":"{window}"}}}}"#
        )))
    };
    for (event, from) in [
        ("DiedOrPutFromBattlefield", Arrival::From(Zone::Battlefield)),
        ("PutIntoGraveyard", Arrival::Anywhere),
        ("Milled", Arrival::Milled),
        ("Discarded", Arrival::Discarded),
        ("CycledOrDiscarded", Arrival::Discarded),
    ] {
        assert_eq!(of(event, "ThisTurn"), Ok(Filter::ArrivedThisTurn(from)), "{event}");
        assert!(of(event, "ThisGame").is_err(), "{event}");
        if event == "PutIntoGraveyard" {
            assert_eq!(
                of(event, "ThisCombat"),
                Ok(Filter::CombatHistory(CombatHistory {
                    did: CombatHistory::PUT_IN_YARD,
                    this_combat: true,
                    with: None,
                })),
                "{event}",
            );
        } else {
            assert!(of(event, "ThisCombat").is_err(), "{event}");
        }
    }
}

/// A zone the arrival code folds into "any other zone", and a missing `from`,
/// stay refused by name.
#[test]
fn other_zones_keep_their_refusal() {
    for raw in [
        r#"{"kind":"ArrivedThisTurn","args":{"from":"Hand"}}"#,
        r#"{"kind":"ArrivedThisTurn","args":{"from":"Exile"}}"#,
        r#"{"kind":"ArrivedThisTurn","args":{}}"#,
    ] {
        let e = filter(&json(raw)).expect_err(raw);
        assert_eq!(e, "ObjectFilter::ArrivedThisTurn", "{raw}");
    }
}
