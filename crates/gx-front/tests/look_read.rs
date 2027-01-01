//! One reader of "look at (or reveal) the top N cards of your library, take
//! some, put the rest somewhere" (`gx_front::lower::library::look_read`,
//! CR 701.20a, 701.20e, 608.2d, 401.4): a row per accepted part, and one per
//! refusal by the part's name (`shape:look <part>`).
//!
//! The pinned card data is read by Oracle id only; the table rows are
//! hand-written chains in the parser's shape.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::json;
use gx_front::lower::{self, ability};
use gx_front::ogram;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const YARD: &str = r#"{"OwnersGraveyard":{"counters":[],"states":[]}}"#;
const FIELD: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
const EXILE: &str = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

/// A chain as the parser writes it: the look or reveal `@HEAD@` of the top `@NODE@` cards
/// of `@OWNER@`'s library, a take of `@COUNT@` of the cards `@PICK@` passes (a
/// `Matching` or the looked-at cards) that `@CHOOSER@` can move to `@CAN@`, an
/// optional `Reveal` (`@SHOWN@`), the move to `@DEST@` and the rest (`@REST@`).
const CHAIN: &str = r#"[
{"kind":"Effect","args":{"result":0,"operation":{"kind":"@HEAD@","args":{"objects":@TOP@@PLAYER@}}}},
{"kind":"Effect","args":{"result":1,"operation":{"kind":"ChooseObjects","args":{"constraints":[{"CanMoveTo":{"destination":@CAN@}}],"count":@COUNT@,"objects":@PICK@,"player":@CHOOSER@}}}},@SHOWN@
{"kind":"Effect","args":{"result":2,"operation":{"kind":"Move","args":{"destination":@DEST@,"objects":{"kind":"Selected","args":1},"qualifiers":[]}}}},
@REST@]"#;

const TOP: &str = r#"{"kind":"Take","args":{"count":@NODE@,"from":"Top","objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":@OWNER@},"zone":"Library"}}}}}}"#;
const SEEN: &str = r#"{"kind":"InZone","args":{"objects":{"kind":"Observed","args":0},"zone":"Library"}}"#;
const SHOWN: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Reveal","args":{"objects":{"kind":"Selected","args":1}}}}},"#;
const LEFT: &str = r#"{"kind":"InZone","args":{"objects":{"kind":"Difference","args":{"excluding":{"kind":"Union","args":[{"kind":"Transition","args":{"phase":"Before","result":2}}]},"objects":{"kind":"Observed","args":0}}},"zone":"Library"}}"#;

/// The rest to the graveyard, or the bottom of the library in `order`.
fn rest(order: Option<&str>) -> String {
    let (op, a) = match order {
        None => ("Move", format!(r#"{{"destination":{YARD},"objects":{LEFT},"qualifiers":[]}}"#)),
        Some(o) => ("ReorderLibrary", format!(r#"{{"chooser":{YOU},"end":"Bottom","library_owner":{YOU},"objects":{LEFT},"order":"{o}"}}"#)),
    };
    format!(r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"{op}","args":{a}}}}}}}"#)
}

/// A chain of a look at three, a mandatory take of one to the hand and the rest
/// to the graveyard, with `edit` changing placeholders of [`CHAIN`].
fn chain(edit: &[(&str, &str)]) -> String {
    let matching = format!(r#"{{"kind":"Matching","args":{{"filter":{CREATURE},"objects":{SEEN}}}}}"#);
    let (yard, player) = (rest(None), format!(r#","player":{YOU}"#));
    let one = r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#;
    let base = [
        ("@HEAD@", "LookAt"), ("@NODE@", r#"{"kind":"Constant","args":3}"#), ("@OWNER@", YOU), ("@CHOOSER@", YOU), ("@PICK@", SEEN),
        ("@COUNT@", one), ("@CAN@", HAND), ("@DEST@", HAND), ("@SHOWN@", ""), ("@REST@", &yard),
        ("@PLAYER@", &player),
    ];
    let mut s = CHAIN.replace("@TOP@", TOP);
    for (k, v) in edit.iter().chain(base.iter()) {
        s = s.replace(k, if *v == "MATCHING" { &matching } else { v });
    }
    s
}

/// What a chain lowers to (its effects as text), or why it refuses.
fn lowered(chain: &str) -> Result<String, String> {
    let body = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":{chain}}}}}}}"#
    );
    match ability::ability(&json::parse(body.as_bytes()).expect("sample JSON parses")) {
        Ok(Ability::Spell(b)) => Ok(format!("{:?}", b.effects)),
        other => Err(format!("{other:?}")),
    }
}

fn ok(edit: &[(&str, &str)], parts: &[&str]) {
    let s = lowered(&chain(edit)).unwrap_or_else(|e| panic!("must lower: {edit:?} -> {e}"));
    has(&s, parts);
}

fn refused(edit: &[(&str, &str)], part: &str) {
    let e = lowered(&chain(edit)).expect_err("must refuse");
    assert!(e.contains(&format!("shape:look {part}")), "{part}: {e}");
}

/// CR 701.20e, 608.2d, 401.4: a mandatory take of one or two to the hand (X
/// cards looked at), the rest to the graveyard or the bottom at random.
#[test]
fn a_mandatory_take_lowers() {
    let two = r#"{"AsManyAsCan":{"kind":"Constant","args":2}}"#;
    ok(&[], &["LookArrange", "n: Fixed(3)", "take: Exactly(1)", "reveal: false", "rest: Graveyard"]);
    ok(&[("@COUNT@", two), ("@REST@", &rest(Some("Random")))], &["take: Exactly(2)", "rest: Bottom"]);
    ok(&[("@NODE@", r#"{"kind":"AnnouncedX"}"#)], &["n: X"]);
}

/// CR 701.20a: an up-to take of a matching card the card shows, and a reveal
/// (shown to every player) of any number to the battlefield.
#[test]
fn up_to_and_any_number_lower() {
    let up_to = r#"{"UpTo":{"kind":"Constant","args":1}}"#;
    ok(&[("@COUNT@", up_to), ("@PICK@", "MATCHING"), ("@SHOWN@", SHOWN)], &["LookArrange", "take: UpTo(1)", "reveal: true"]);
    let field = [("@HEAD@", "Reveal"), ("@PLAYER@", ""), ("@COUNT@", r#""AnyNumber""#), ("@CAN@", FIELD), ("@DEST@", FIELD)];
    ok(&field, &["RevealArrange", "take: Any", "to: Battlefield", "rest: Graveyard"]);
}

/// CR 401.4: the rest back on the bottom, or on the top, in an order the looker
/// chooses; and the looked-at cards all put back with no take at all.
#[test]
fn a_chosen_order_lowers() {
    ok(&[("@REST@", &rest(Some("Chosen")))], &["LookArrange", "rest: BottomChosen"]);
    let top = rest(Some("Chosen")).replace("Bottom", "Top");
    ok(&[("@REST@", &top)], &["LookArrange", "rest: Top"]);
    let order = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ReorderLibrary","args":{{"chooser":{YOU},"end":"Top","library_owner":{YOU},"objects":{SEEN},"order":"Chosen"}}}}}}}}"#
    );
    let c = chain(&[]);
    let lines: Vec<&str> = c.lines().collect();
    has(&lowered(&format!("[\n{}\n{order}]", lines[1])).expect("lowers"), &["LookArrange", "take: UpTo(0)", "rest: Top"]);
}

/// CR 608.2c: every looked-at card that passes goes to the hand with no choice.
#[test]
fn every_card_that_passes_lowers() {
    let c = chain(&[("@REST@", &rest(Some("Random")))]);
    let lines: Vec<&str> = c.lines().collect();
    let mv = lines[3].replace(r#"{"kind":"Selected","args":1}"#, SEEN);
    let all = format!("[\n{}\n{mv}\n{}", lines[1], lines[4]);
    has(&lowered(&all).expect("lowers"), &["LookArrange", "take: Exactly(255)", "rest: Bottom"]);
}

/// CR 608.2d: "you may" is one pick list inside the `Optional`, not a yes or no.
#[test]
fn an_optional_take_is_one_pick_list() {
    let up_to = r#"{"UpTo":{"kind":"Constant","args":1}}"#;
    let c = chain(&[("@COUNT@", up_to)]);
    let lines: Vec<&str> = c.lines().collect();
    let body = format!("{}\n{}", lines[2], lines[3].trim_end_matches(','));
    let optional = format!(r#"{{"kind":"Optional","args":{{"decider":{YOU},"body":{{"instructions":[{body}]}}}}}}"#);
    let c = format!("{}\n{optional},\n{}", lines[..2].join("\n"), lines[4]);
    has(&lowered(&c).expect("lowers"), &["LookArrange", "take: UpTo(1)", "rest: Graveyard"]);
}

/// CR 400.3, 406.3, 701.20e: a take to the graveyard or to exile face up, the
/// others to exile or the hand, and a look at another player's library.
#[test]
fn more_places_and_another_library_lower() {
    ok(&[("@CAN@", YARD), ("@DEST@", YARD)], &["LookArrange", "to: Zone(Graveyard)"]);
    ok(&[("@CAN@", EXILE), ("@DEST@", EXILE)], &["LookArrange", "to: Zone(Exile)"]);
    ok(&[("@REST@", &rest(None).replace(YARD, EXILE))], &["to: Zone(Hand)", "rest: Exile"]);
    ok(&[("@REST@", &rest(None).replace(YARD, HAND))], &["rest: Hand"]);
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    ok(&[("@OWNER@", target), ("@CAN@", EXILE), ("@DEST@", EXILE)], &["LookOther", "library: Target(0)", "to: Exile", "rest: Graveyard"]);
}

/// Each part the reader does not know refuses by its name, and the chain that
/// `look::match_look_take` reads is still its own.
#[test]
fn unknown_parts_refuse_by_name() {
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let opponents = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    // CR 400.3: a card of another player's library goes to its owner's hand, whoever looks.
    ok(&[("@OWNER@", target)], &["whose: Target(0)", "by: You", "Move(Moved(129), Hand)"]);
    refused(&[("@CHOOSER@", opponents)], "who");
    refused(&[("@NODE@", r#"{"kind":"Variable"}"#)], "count");
    refused(&[("@COUNT@", r#"{"AtLeast":{"kind":"Constant","args":1}}"#)], "take");
    let down = EXILE.replace("FaceUp", "FaceDown");
    assert_ne!(down, EXILE);
    // CR 406.3: face down it is a place of its own; with a counter on the card it is not read.
    ok(&[("@CAN@", &down), ("@DEST@", &down)], &["to: Zone(ExileFaceDown)", "rest: Graveyard"]);
    let marked = down.replace(r#""counters":[]"#, r#""counters":[[{"Named":"HitCounter"},{"kind":"Constant","args":1}]]"#);
    assert_ne!(marked, down);
    refused(&[("@CAN@", &marked), ("@DEST@", &marked)], "to");
    // CR 110.4a: "that can enter the battlefield" leaves the permanent cards to pick from.
    ok(&[("@CAN@", FIELD)], &["Type(Planeswalker)", "n: Some(Fixed(1))", "Move(Moved(129), Hand)"]);
    refused(&[("@REST@", &rest(Some("Alphabetical")))], "rest");
    refused(&[("@REST@", "null")], "rest");
    let up_to = r#"{"UpTo":{"kind":"Constant","args":1}}"#;
    let own = [("@NODE@", r#"{"kind":"Constant","args":4}"#), ("@PICK@", "MATCHING"), ("@COUNT@", up_to), ("@REST@", &rest(Some("Random")))];
    ok(&own, &["LookTake"]);
}

/// CR 701.40a, 701.58a, 401.4: one of the cards looked at is manifested or cloaked, and what is left goes to
/// the bottom at random, or to the top or the bottom as its owner likes: a card that could not enter too.
#[test]
fn a_looked_at_card_is_manifested_or_cloaked() {
    let chain = |n: u8, cloak: bool, entry: &str, rest: &str| {
        let top = TOP.replace("@NODE@", &format!(r#"{{"kind":"Constant","args":{n}}}"#)).replace("@OWNER@", YOU);
        let you = format!(r#"{{"kind":"One","args":{YOU}}}"#);
        lowered(&format!(
            r#"[{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"LookAt","args":{{"objects":{top},"player":{YOU}}}}}}}}},
            {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"WithSelections","args":{{"action":{{"kind":"Manifest","args":{{
            "actor":{you},"cloak":{cloak},"entry":{entry},"source":{{"Cards":{{"kind":"Prepared","args":0}}}}}}}},
            "steps":[{{"binding":0,"chooser":{{"Players":{you}}},"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"objects":{SEEN}}}]}}}}}}}},
            {rest}]"#
        ))
    };
    let plain = r#"{"controller":null,"counters":[],"states":[],"tapped":false}"#;
    let marked = plain.replace(r#""counters":[]"#, r#""counters":[[{"PowerToughness":[1,1]},{"kind":"Constant","args":1}]]"#);
    let bottom = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"ReorderLibrary","args":{{"chooser":{YOU},"end":"Bottom","library_owner":{YOU},"objects":{SEEN},"order":"Random"}}}}}}}}"#
    );
    let either = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"Move","args":{{"destination":{{"Library":{{"arrival":{{"counters":[],"states":[]}},"order":"DestinationDefault",
        "position":{{"TopOrBottom":{{"chooser":{{"Players":{{"kind":"One","args":{YOU}}}}}}}}}}}}},"objects":{SEEN},"qualifiers":[]}}}}}}}}"#
    );
    has(&chain(4, false, plain, &bottom).expect("lowers"), &["FaceDown(Manifested)"]);
    has(&chain(4, true, plain, &bottom).expect("lowers"), &["FaceDown(Cloaked)"]);
    has(&chain(2, false, plain, &either).expect("lowers"), &["FaceDown(Manifested)", "LibraryTopOrBottomYours"]);
    assert!(chain(4, false, &marked, &bottom).is_err(), "a counter is not read");
}

/// A chain of the reveal of four, any number of legendary cards to the hand
/// and the rest to the graveyard, then a gain of life counting the cards
/// `result` moved from the library to `to` (CR 608.2c, 401.4, 400.7j).
fn counted(result: u32, to: &str) -> String {
    let count = format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"TransitionWhere","args":{{"from":"Library","phase":"Before","result":{result},"to":"{to}"}}}}}}"#
    );
    let gain = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"GainLife","args":{{"amount":{count},"players":{{"kind":"One","args":{YOU}}}}}}}}}}}"#
    );
    let (up, any) = (r#"{"kind":"Constant","args":4}"#, r#""AnyNumber""#);
    let c = chain(&[("@HEAD@", "Reveal"), ("@PLAYER@", ""), ("@NODE@", up), ("@COUNT@", any), ("@PICK@", "MATCHING")]);
    // The rest is the fourth instruction: its result is the one counted.
    let c = c.replace(r#""result":4294967295,"operation":{"kind":"Move""#, r#""result":3,"operation":{"kind":"Move""#);
    format!("{},{gain}]", c.trim_end().trim_end_matches(']'))
}

/// The count of the cards a look put into the graveyard names the look's
/// rest, one effect after the look: the cards taken are no part of it.
#[test]
fn the_rest_of_a_look_is_counted() {
    let s = lowered(&counted(3, "Graveyard")).unwrap_or_else(|e| panic!("must lower: {e}"));
    has(&s, &["RevealArrange", "Count(Moved(0))"]);
}

/// Any other count of a look refuses by name: the cards taken, or the rest
/// somewhere it did not go.
#[test]
fn another_count_of_a_look_refuses() {
    for (r, to) in [(2, "Hand"), (3, "Exile")] {
        let e = lowered(&counted(r, to)).expect_err("must refuse");
        assert!(e.contains("this way source") || e.contains("TransitionWhere"), "{r}: {e}");
    }
}

fn has(s: &str, parts: &[&str]) {
    for p in parts {
        assert!(s.contains(p), "{p} not in {s}");
    }
}

const MAESTROS: &str = "3b207754-9172-426a-8efc-a9c3912d94bb";
const ALCHEMY: &str = "66d65cda-e3d1-4a00-8ff3-c6d5ef0ab0c1";
const DREAMS: &str = "77acdc13-e1b5-4a6c-9be1-b987e8256f10";
const ARTIFICER: &str = "fc2768a5-621b-48de-9160-4dbaeddb3de1";
const SPROUT: &str = "55adf2f0-f023-4f41-ae9d-3c002e9e6e8d";
const BACKER: &str = "a74e41b4-6284-453c-a586-d575735dca65";
const KESKIT: &str = "e665acb1-a839-46c6-b5ae-ad189213bee4";

/// The chains of real cards: one to the hand and the rest to the graveyard, a
/// counted take of two, the rest to the bottom at random.
#[test]
fn real_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("look_read: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let want: [(&str, &[&str]); 7] = [
        // A number the game gives: the greatest mana value among artifacts, the
        // X the source was cast with, a bound power.
        (ARTIFICER, &["n: Expr(Most(ManaValue", "rest: BottomChosen"]),
        (SPROUT, &["RevealArrange { player: You, n: X", "Compare(ManaValue, Le, X)", "take: Any"]),
        (BACKER, &["n: Bound(0)", "Compare(ManaValue, Le, Bound(0))", "rest: Bottom"]),
        (MAESTROS, &["n: Fixed(5)", "take: Exactly(1)", "rest: Graveyard"]),
        (ALCHEMY, &["n: Fixed(4)", "take: Exactly(1)", "rest: Graveyard"]),
        (KESKIT, &["n: Fixed(3)", "take: Exactly(2)", "rest: Graveyard"]),
        (DREAMS, &["n: Fixed(7)", "take: Exactly(2)", "rest: Bottom"]),
    ];
    let mut seen = 0;
    rel.faces(|f, _| {
        for (id, parts) in want {
            if f.oracle_id == id {
                let l = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
                has(&format!("{:?}", l.card.abilities), parts);
                seen += 1;
            }
        }
    })
    .expect("faces decode");
    assert_eq!(seen, want.len());
}
