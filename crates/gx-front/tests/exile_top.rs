//! Lowering of standalone `Move` of `ObjectSet::Take { from: Top, objects: Library }`
//! to face-up `Exile` in `gx-front::lower::library` (CR 401.1, 406.1, 406.2,
//! 608.2c; #4071).

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::{self, ability as lower_ability};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, Top, Zone};
use gx_ir::library::Library;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const TARGET_P0: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
const EVENT_SUBJ: &str = r#"{"kind":"One","args":{"kind":"EventSubject"}}"#;
const BOUND0: &str = r#"{"kind":"One","args":{"kind":"Bound","args":0}}"#;
const ALL_PLAYERS: &str = r#"{"kind":"All"}"#;

const EXILE_FACE_UP: &str =
    r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const EXILE_FACE_DOWN: &str =
    r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceDown"}}"#;
const EXILE_WITH_STATE: &str =
    r#"{"Exile":{"arrival":{"counters":[],"states":[{"ExilePile":{"shuffled":false}}]},"visibility":"FaceUp"}}"#;

fn take_move(
    from: &str,
    count: &str,
    zone: &str,
    obj_kind: &str,
    flt: &str,
    players: &str,
    dest: &str,
) -> Value {
    json(&format!(
        r#"{{"kind":"Move","args":{{"destination":{dest},"objects":{{"kind":"Take","args":{{"count":{count},"from":"{from}","objects":{{"kind":"Zone","args":{{"filter":{flt},"kind":"{obj_kind}","scope":{{"Players":{{"players":{players},"zone":"{zone}"}}}}}}}}}}}},"qualifiers":[]}}}}"#
    ))
}

fn exile_top_op(count: &str, players: &str) -> Value {
    take_move(
        "Top",
        count,
        "Library",
        "Card",
        r#"{"kind":"Any"}"#,
        players,
        EXILE_FACE_UP,
    )
}

fn k_const(n: i32) -> String {
    format!(r#"{{"kind":"Constant","args":{n}}}"#)
}

/// CR 401.1, 406.1, 406.2, 608.2c: standalone `Move` of top-of-library `Take`
/// to face-up `Exile` lowers to `Library::ExileTop` for constant, zero, X, and
/// computed counts across player references, reading every field.
#[test]
fn exile_top_lowers_and_reads_all_fields() {
    let cases = [
        (k_const(3), YOU, PlayerRef::You, Num::Fixed(3)),
        (k_const(0), YOU, PlayerRef::You, Num::Fixed(0)),
        (
            k_const(1),
            TARGET_P0,
            PlayerRef::Target(0),
            Num::Fixed(1),
        ),
        (
            k_const(10),
            EVENT_SUBJ,
            PlayerRef::EventSubject,
            Num::Fixed(10),
        ),
        (
            r#"{"kind":"AnnouncedX"}"#.to_owned(),
            YOU,
            PlayerRef::You,
            Num::X,
        ),
        (
            r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Land"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#.to_owned(),
            YOU,
            PlayerRef::You,
            Num::Count(Box::new(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Land)]),
            })),
        ),
    ];
    for (count, players, want_player, want_n) in cases {
        let v = exile_top_op(&count, players);
        let (res, ledger) = fields::armed(&v, || ability::effect(&v));
        assert_eq!(
            res,
            Ok(Effect::Library(Box::new(Library::ExileTop {
                player: want_player,
                n: want_n,
            }))),
            "count={count} players={players}"
        );
        assert!(
            ledger.unread(&v).is_empty(),
            "unread fields for {count}: {:?}",
            ledger.unread(&v)
        );
    }
}

/// CR 101.4, 401.1, 406.1: inside `ForEachPlayer`, `Bound(0)` lowers to
/// `Library::ExileTop { player: PlayerRef::Bound(0), .. }`.
#[test]
fn exile_top_inside_for_each_player_and_this_way_count() {
    let three = k_const(3);
    let each = json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"ForEachPlayer","args":{{"binding":0,"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Move","args":{{"destination":{EXILE_FACE_UP},"objects":{{"kind":"Take","args":{{"count":{three},"from":"Top","objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{BOUND0},"zone":"Library"}}}}}}}}}}}},"qualifiers":[]}}}},"result":4294967295}}}}]}},"in_chosen_direction":false,"players":{{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}},"starting_with":null}}}}]}}}}}}"#
    ));
    let Ok(Ability::Spell(body)) = lower_ability(&each) else {
        panic!("expected ForEachPlayer exile top spell to lower");
    };
    assert_eq!(
        body.effects,
        vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::Opponents,
            body: vec![Effect::Library(Box::new(Library::ExileTop {
                player: PlayerRef::Bound(0),
                n: Num::Fixed(3),
            }))],
        }))]
    );

    // Follow-up `CountObjects(Matching(Blue, Transition(After, 0)))` reads
    // cards exiled by `ExileTop` at effect index 0 (CR 400.7j, 608.2c).
    let follow = json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Move","args":{{"destination":{EXILE_FACE_UP},"objects":{{"kind":"Take","args":{{"count":{{"kind":"AnnouncedX"}},"from":"Top","objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"Library"}}}}}}}}}}}},"qualifiers":[]}}}},"result":0}}}},{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"CountObjects","args":{{"kind":"Matching","args":{{"filter":{{"kind":"Color","args":"Blue"}},"objects":{{"kind":"Transition","args":{{"phase":"After","result":0}}}}}}}}}},"players":{YOU}}}}},"result":4294967294}}}}]}}}}}}"#
    ));
    let (res, ledger) = fields::armed(&follow, || lower_ability(&follow));
    let Ok(Ability::Spell(body)) = res else {
        panic!("expected exile-top + counted follow-up to lower, got {res:?}");
    };
    assert_eq!(
        body.effects,
        vec![
            Effect::Library(Box::new(Library::ExileTop {
                player: PlayerRef::You,
                n: Num::X,
            })),
            Effect::Draw(
                gx_ir::filter::PlayerSet::One(PlayerRef::You),
                Num::Count(Box::new(ObjSet::MovedWhere(
                    0,
                    Box::new(Filter::Colour(Colour::U)),
                ))),
            ),
        ]
    );
    assert!(
        ledger.unread(&follow).is_empty(),
        "unread fields: {:?}",
        ledger.unread(&follow)
    );
}

/// Face-down exile, non-plain exile arrivals, `Bottom` takes, non-library
/// zones, filtered takes, non-exile destinations, multi-player sets, and
/// negative fixed counts stay refused.
#[test]
fn unsupported_take_shapes_stay_refused() {
    let any = r#"{"kind":"Any"}"#;
    let land = r#"{"kind":"CardType","args":"Land"}"#;
    let one = k_const(1);
    let neg = k_const(-1);

    for (label, v, want) in [
        (
            "exile state",
            take_move("Top", &one, "Library", "Card", any, YOU, EXILE_WITH_STATE),
            "shape:arrival",
        ),
        (
            "from bottom",
            take_move("Bottom", &one, "Library", "Card", any, YOU, EXILE_FACE_UP),
            "ObjectSet::Take",
        ),
        (
            "from graveyard",
            take_move("Top", &one, "Graveyard", "Card", any, YOU, EXILE_FACE_UP),
            "ObjectSet::Take",
        ),
        (
            "filtered take",
            take_move("Top", &one, "Library", "Card", land, YOU, EXILE_FACE_UP),
            "ObjectSet::Take",
        ),
        (
            "negative count",
            take_move("Top", &neg, "Library", "Card", any, YOU, EXILE_FACE_UP),
            "shape:exile top count",
        ),
        (
            "multi-player set",
            take_move("Top", &one, "Library", "Card", any, ALL_PLAYERS, EXILE_FACE_UP),
            "shape:exile top player",
        ),
    ] {
        assert_eq!(
            ability::effect(&v).expect_err(label),
            want,
            "case {label}"
        );
    }
}

/// CR 401.1, 406.3: the same cards exiled face down, and the top cards as a set for any other
/// move.
#[test]
fn face_down_exile_and_other_moves_of_the_top_lower() {
    let one = k_const(1);
    let any = r#"{"kind":"Any"}"#;
    let down = take_move("Top", &one, "Library", "Card", any, YOU, EXILE_FACE_DOWN);
    let want = Library::ExileTopFaceDown {
        player: PlayerRef::You,
        n: Num::Fixed(1),
    };
    assert_eq!(ability::effect(&down), Ok(Effect::Library(Box::new(want))));
    let hand = r#"{"OwnersHand":{"arrival":{"counters":[],"states":[]}}}"#;
    let hand = take_move("Top", &one, "Library", "Card", any, YOU, hand);
    let top = Top {
        player: PlayerRef::You,
        n: Num::Fixed(1),
    };
    let want = Effect::Move(ObjSet::Top(Box::new(top)), Destination::Hand);
    assert_eq!(ability::effect(&hand), Ok(want));
}

/// CR 401.1, 406.1, 406.2, 608.2c: real pool cards spanning targeted,
/// event-subject, `ForEachPlayer`, self-exile + search, and X + `MovedWhere`
/// count follow-ups lower cleanly in the pinned release.
#[test]
fn real_pool_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("exile_top: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let index = Index::open(&rel).expect("lowered cache index");
    for id in [
        "13f9a845-d0e9-4790-99e0-b857204ad1da",
        "1dfaa773-7cd5-4489-9790-661cef4ed6f3",
        "6804e329-800b-4aa4-9a00-b9a1f4b9537b",
        "994bc16d-fdc6-475c-96df-beeb4d5aa03e",
        "9c3e4bd4-2e1e-4103-adc3-f9ccc259dcdf",
        "ae18580a-1753-4dc8-b437-8a779b1a6e4d",
        "d4e124af-d335-4c42-b60a-fe578f69f7ed",
        "ed6607f4-20ab-4d3f-a8af-bcc148423336",
        // CR 406.1, 608.2c: single-card top exile whose exiled card is read later.
        "1e080c7d-102c-4d28-bcb9-62b36d400d13",
        "458800d3-47b7-4f28-8371-25c8d1e60011",
        "5e7eca9c-a7b8-4b7b-a0a0-e8937530145a",
        "b93732e4-7aeb-4c37-a415-2b0ff46e2056",
        "c22589e1-1721-43a3-897e-990af6ebcffa",
        "c8e96a51-24c9-4955-8bf0-6ef448fa8011",
        "d4b5e09b-9ca2-4b51-a4f8-080741810df8",
    ] {
        let card = index
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}): {e:?}"))
            .unwrap_or_else(|| panic!("expected {id} to lower"));
        let dbg = format!("{:?}", card.card.abilities);
        assert!(
            dbg.contains("ExileTop"),
            "{id}: expected ExileTop in lowered abilities, got {dbg}"
        );
    }
}
