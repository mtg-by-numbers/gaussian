//! Lowering of general battlefield `Move` arrivals with counters, tapped state,
//! and controller in `gx-front::lower::library` (CR 110.2a, 122.1, 122.1b,
//! 122.1d, 122.6, 400.6, 608.2c, 614.1c, 614.1d; #4075).

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::effect::{Counter, Effect, KEYWORD_COUNTERS};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::library::{Chosen, Dest, Library};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn bf_move_text(obj: &str, ctrl: &str, tapped: bool, ctrs: &str, st: &str, arr_c: &str) -> String {
    format!(
        r#"{{"kind":"Move","args":{{"objects":{obj},"destination":{{"Battlefield":{{"arrival":{{"controller":{arr_c},"counters":{ctrs},"states":{st},"tapped":{tapped}}},"controller":{ctrl}}}}},"qualifiers":[]}}}}"#
    )
}

fn bf_move(obj: &str, ctrl: &str, tapped: bool, ctrs: &str, st: &str, arr_c: &str) -> Value {
    json(&bf_move_text(obj, ctrl, tapped, ctrs, st, arr_c))
}

fn put_ctr(set: ObjSet, controller: PlayerRef, tapped: bool, counter: Counter, count: Num) -> Effect {
    Effect::PutOntoBattlefieldWithCounters { set, controller, tapped, counter, count }
}

const SRC: &str = r#"{"kind":"One","args":{"kind":"Source"}}"#;
const TARGET0: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
const BOUND0_GY: &str = r#"{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"Bound","args":0}},"zone":"Graveyard"}}}}"#;
const YOU: &str = r#"{"Player":{"kind":"AbilityController"}}"#;
const BOUND0: &str = r#"{"Player":{"kind":"Bound","args":0}}"#;
const TARGET_P0: &str = r#"{"Player":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
const PLUS1: &str = r#"{"PowerToughness":[1,1]}"#;
const MINUS1: &str = r#"{"PowerToughness":[-1,-1]}"#;
const STUN: &str = r#"{"Named":"StunCounter"}"#;
const CHARGE: &str = r#"{"Named":"ChargeCounter"}"#;
const LIFELINK: &str = r#"{"Named":"LifelinkCounter"}"#;

fn pair(kind: &str, amount: &str) -> String {
    format!("[[{kind},{amount}]]")
}

fn k_const(n: i32) -> String {
    format!(r#"{{"kind":"Constant","args":{n}}}"#)
}

/// CR 110.2a, 122.1, 122.1b, 122.1d, 122.6, 400.6, 614.1c, 614.1d: battlefield
/// `Move` arrivals carrying counters lower to `PutOntoBattlefieldWithCounters`
/// (and `Selected(0)` allows a player target controller) with full `fields::armed` coverage.
#[test]
fn battlefield_arrivals_with_counters_lower_and_read_all_fields() {
    let ll = Counter::Keyword(KEYWORD_COUNTERS.iter().position(|&k| k == "Lifelink").unwrap() as u8);
    let t0 = ObjSet::One(ObjRef::Target(0));
    let gy0 = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::Bound(0))),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
    };
    let cases = [
        (
            bf_move(SRC, YOU, true, &pair(PLUS1, &k_const(2)), "[]", "null"),
            put_ctr(ObjSet::One(ObjRef::Source), PlayerRef::You, true, Counter::PlusOne, Num::Fixed(2)),
        ),
        (
            bf_move(TARGET0, YOU, false, &pair(PLUS1, &k_const(2)), "[]", "null"),
            put_ctr(t0.clone(), PlayerRef::You, false, Counter::PlusOne, Num::Fixed(2)),
        ),
        (
            bf_move(TARGET0, r#""Owner""#, true, &pair(STUN, &k_const(2)), "[]", "null"),
            put_ctr(t0.clone(), PlayerRef::OwnerOf(ObjRef::Target(0)), true, Counter::Stun, Num::Fixed(2)),
        ),
        (
            bf_move(TARGET0, YOU, false, &pair(LIFELINK, &k_const(1)), "[]", "null"),
            put_ctr(t0.clone(), PlayerRef::You, false, ll, Num::Fixed(1)),
        ),
        (
            bf_move(TARGET0, YOU, true, &pair(CHARGE, r#"{"kind":"AnnouncedX"}"#), "[]", "null"),
            put_ctr(t0, PlayerRef::You, true, Counter::Charge, Num::X),
        ),
        (
            bf_move(BOUND0_GY, BOUND0, false, &pair(MINUS1, &k_const(1)), "[]", "null"),
            put_ctr(gy0, PlayerRef::Bound(0), false, Counter::MinusOne, Num::Fixed(1)),
        ),
    ];
    for (v, want) in cases {
        let (res, ledger) = fields::armed(&v, || ability::effect(&v));
        assert_eq!(res.expect("arrival lowers"), want);
        assert!(ledger.unread(&v).is_empty(), "unread fields: {:?}", ledger.unread(&v));
    }
}

/// The move of search result 0, after the search that made it (CR 701.23).
fn after_search(text: &str) -> Value {
    let search = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Search","args":{"also":[],"choices":[{"constraints":[],"count":{"UpTo":{"kind":"Constant","args":1}},"filter":{"kind":"Any"}}],"either":false,"library_owner":{"kind":"AbilityController"},"outside":false,"searcher":{"kind":"AbilityController"},"top":null}}}}"#;
    json(&format!(
        r#"{{"instructions":[{search},{{"kind":"Effect","args":{{"result":4294967295,"operation":{text}}}}}]}}"#
    ))
}

/// A put of the found cards under a target player's control reads all its
/// fields, and one with counters lowers to `PutOntoBattlefieldWithCounters`
/// over `ObjSet::Found(0)`.
#[test]
fn a_put_of_found_cards_reads_its_arrival() {
    let sel = r#"{"kind":"Selected","args":0}"#;
    let body = after_search(&bf_move_text(sel, TARGET_P0, true, "[]", "[]", "null"));
    let (res, ledger) = fields::armed(&body, || ability::body(Some(&body), Vec::new()));
    assert_eq!(
        res.expect("lowers").effects[1],
        Effect::Library(Box::new(Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Battlefield,
            tapped: true,
            controller: PlayerRef::Target(0),
        }))
    );
    assert!(ledger.unread(&body).is_empty(), "unread fields: {:?}", ledger.unread(&body));
    let counted = after_search(&bf_move_text(sel, YOU, false, &pair(CHARGE, &k_const(7)), "[]", "null"));
    let (res, ledger) = fields::armed(&counted, || ability::body(Some(&counted), Vec::new()));
    assert_eq!(
        res.expect("lowers").effects[1],
        Effect::PutOntoBattlefieldWithCounters {
            set: ObjSet::Found(0),
            controller: PlayerRef::You,
            tapped: false,
            counter: Counter::Charge,
            count: Num::Fixed(7),
        }
    );
    assert!(ledger.unread(&counted).is_empty(), "unread fields: {:?}", ledger.unread(&counted));
}

/// Out-of-scope arrivals (attacking states, multiple counter entries, arrival
/// controller override, negative counts, unsupported counter kinds, `Selected`
/// with counters, and non-battlefield counters) stay refused.
#[test]
fn unsupported_arrivals_refuse() {
    let two = format!(
        r#"[[{{"Named":"HexproofCounter"}},{}],[{{"Named":"IndestructibleCounter"}},{}]]"#,
        k_const(1),
        k_const(1)
    );
    let exile = json(
        r#"{"kind":"Move","args":{"objects":{"kind":"One","args":{"kind":"Source"}},"destination":{"Exile":{"arrival":{"counters":[[{"Named":"ScreamCounter"},{"kind":"Constant","args":2}]],"states":[]},"visibility":"FaceUp"}},"qualifiers":[]}}"#,
    );
    let cases = [
        (bf_move(TARGET0, YOU, true, "[]", r#"[{"Attacking":{"or_planeswalker":true,"player":null}}]"#, "null"), "shape:arrival"),
        (bf_move(TARGET0, YOU, false, &two, "[]", "null"), "shape:arrival"),
        (bf_move(TARGET0, YOU, false, &pair(PLUS1, &k_const(1)), "[]", YOU), "shape:arrival"),
        (bf_move(TARGET0, YOU, false, &pair(PLUS1, &k_const(-1)), "[]", "null"), "shape:arrival"),
        (bf_move(TARGET0, YOU, false, &pair(r#"{"PowerToughness":[3,3]}"#, &k_const(1)), "[]", "null"), "CounterKind::PowerToughness"),
        (bf_move(TARGET0, YOU, false, &pair(r#"{"Named":"TicketCounter"}"#, &k_const(1)), "[]", "null"), "shape:player counter on object"),
        (exile, "shape:arrival"),
    ];
    for (v, want) in cases {
        assert_eq!(ability::effect(&v).unwrap_err(), want);
    }
}

/// CR 110.2a, 122.1, 122.6, 400.6, 614.1d: representative sole-blocker release
/// faces lower through `Index::open`.
#[test]
fn release_battlefield_arrival_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("battlefield_arrival_counters: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for (id, needle) in [
        ("058dae67-807e-4542-ae51-f2b1216ffaed", "PutOntoBattlefieldWithCounters"),
        ("264f944b-386b-4378-9764-4a8bde246809", "PutOntoBattlefieldWithCounters"),
        ("2f921740-de98-4276-8196-47a38a1e4591", "PutOntoBattlefieldWithCounters"),
        ("367d4cf2-270f-4236-af10-7d5e8ea8c9fe", "PutOntoBattlefieldWithCounters"),
        ("36cfdbd6-f971-4ee5-aa1b-fa3ddad5b4b1", "PutOntoBattlefieldWithCounters"),
        ("58285b70-0d13-4723-b5a4-91fb6f9ccf03", "PutOntoBattlefieldWithCounters"),
        ("59bfeacc-f80b-49fc-8a35-f7e1ad905161", "PutOntoBattlefieldWithCounters"),
        ("6a47865c-8fa2-4cb2-aebf-8009c065395f", "PutOntoBattlefieldWithCounters"),
        ("6de27cba-5500-4448-abef-68e69fe519dc", "PutOntoBattlefieldWithCounters"),
        ("8b061702-1bc3-45aa-a758-446b25034801", "PutOntoBattlefieldWithCounters"),
        ("c7fe1f05-f412-4991-98bd-f6a4b8b62501", "PutOntoBattlefieldWithCounters"),
        ("e8daf155-1fc9-4a0e-a7b5-69a50bc23576", "PutOntoBattlefieldWithCounters"),
        ("f718e507-296b-4f22-842b-5fb91322069b", "PutOntoBattlefieldWithCounters"),
        ("f8601f5f-0f7c-4689-9d15-137f1e82c49c", "PutOntoBattlefieldWithCounters"),
        ("6d1a1ea3-6d83-4bee-a7fe-0ddd0f3019cf", "Target(0)"),
        // CR 122.6: several kinds of counter, the later ones on the permanent as it enters.
        ("be5138fd-3e92-42b9-93c5-311e66bd443f", "Entering(0)"),
        // CR 508.4: a look-take put tapped and attacking the event player.
        ("0c92432d-ac76-47d2-af7a-fdffd4b546a2", "BattlefieldAttacking"),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
    // CR 122.1, 608.2n: a spell that exiles itself with counters on it lowers too.
    let id = "ebed900f-6de3-4ae7-9795-fae34882298d";
    assert!(ix.lower_one(id).expect("lookup ok").is_some(), "{id} should lower");
}
