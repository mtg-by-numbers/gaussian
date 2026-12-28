//! A reflexive trigger through the census (`lower::judge`, the path the probe
//! and the bench take; CR 603.12).
//!
//! The release names the instruction whose doing fires the trigger by its
//! `result` id (`performed`); the IR names it by its effect index in the list
//! that holds the trigger, `Effect::Reflexive { after, body }`. A trigger with a
//! condition is an `Effect::If` around it; one naming no earlier instruction, or one
//! inside another's body, refuses by name.
//!
//! The card below is the release's own JSON, without its name: "When this
//! enters, mill three. When this dies, you may exile it. When you do, return
//! target creature card from your graveyard to your hand."

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const DIES_AND_RETURNS: &str = r#"{"abilities":[{"args":{"ability":{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":3,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Mill"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},"label":null,"reminder":true},"kind":"WithPresentation"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"objects":{"args":{"objects":{"args":{"kind":"EventDestination"},"kind":"One"},"zone":"Graveyard"},"kind":"InZone"}},"kind":"Query"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]},"condition":null,"performed":0},"kind":"ReflexiveTrigger"},"result":4294967294},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]},"event":{"ZoneChange":{"from":"Battlefield","objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Graveyard"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"Black"}],"power_toughness":[1,2],"subtypes":["Zombie"],"supertypes":[]},"schema_version":235}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the card `json`, `None` with no release.
fn judge(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("reflexive_trigger: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

/// `card` with its one `from` text replaced by `to`.
fn edited(card: &str, from: &str, to: &str) -> String {
    assert_eq!(card.matches(from).count(), 1, "{from} is in the card once");
    card.replace(from, to)
}

/// The refusals of `card`, `None` with no release.
fn refused(card: &str) -> Option<Vec<String>> {
    judge(card).map(|r| r.expect_err("the card refuses"))
}

/// CR 603.12: "you may exile it. When you do, return target creature card ..."
/// is a `May` of the exile and a reflexive trigger after effect 0 of the
/// `May`'s steps, with its own target and its own move to the hand.
#[test]
fn a_reflexive_trigger_follows_the_exile_it_names() {
    let Some(r) = judge(DIES_AND_RETURNS) else {
        return;
    };
    let l = r.expect("the whole face lowers through the census");
    let s = format!("{:?}", l.card.abilities);
    assert!(
        s.contains("May([Move(One(SourceBecame), Exile), Reflexive { after: 0, body: Body {"),
        "{s}"
    );
    assert!(s.contains("Move(One(Target(0)), Hand)"), "{s}");
}

/// CR 603.12, 603.4: a condition that asks nothing about what was done "this way" is asked as
/// the trigger triggers and again as it resolves.
#[test]
fn a_reflexive_condition_is_asked_twice() {
    let with = |c: &str| {
        let c = format!(r#""condition":{c},"performed":0"#);
        edited(DIES_AND_RETURNS, r#""condition":null,"performed":0"#, &c)
    };
    let turn = with(r#"{"args":{"kind":"AbilityController"},"kind":"PlayerIsActive"}"#);
    let Some(r) = judge(&turn) else { return };
    let s = format!("{:?}", r.expect("the card lowers").card.abilities);
    assert_eq!(s.matches("If { cond: ActivePlayerIs(You)").count(), 2, "{s}");
    // CR 603.10a, 608.2h: the source left the battlefield, so a test of it is no test of now.
    let source = with(
        r#"{"args":{"filter":{"args":"Creature","kind":"CardType"},"object":{"kind":"Source"}},"kind":"ObjectMatches"}"#,
    );
    let why = refused(&source).expect("the release is there");
    assert_eq!(why, ["shape:source test on a look-back trigger"]);
}

/// CR 603.4, 603.12: an intervening "if" is an effect before the body's own; the trigger inside the
/// choice still names the exile by its place in the choice.
#[test]
fn a_reflexive_trigger_stands_behind_an_intervening_if() {
    let card = edited(
        DIES_AND_RETURNS,
        r#""to":"Graveyard"}},"intervening_if":null"#,
        r#""to":"Graveyard"}},"intervening_if":{"args":{"kind":"AbilityController"},"kind":"PlayerIsActive"}"#,
    );
    let Some(r) = judge(&card) else { return };
    let s = format!("{:?}", r.expect("the card lowers").card.abilities);
    assert!(s.contains("Intervening(ActivePlayerIs(You)), May("), "{s}");
    assert!(s.contains("May([Move(One(SourceBecame), Exile), Reflexive { after: 0"), "{s}");
}

/// A trigger naming an instruction no earlier one made refuses.
#[test]
fn a_reflexive_trigger_of_no_instruction_refuses() {
    let card = edited(
        DIES_AND_RETURNS,
        r#""condition":null,"performed":0"#,
        r#""condition":null,"performed":9"#,
    );
    let Some(why) = refused(&card) else { return };
    assert!(why.iter().any(|w| w == "shape:reflexive index"), "{why:?}");
}

/// A trigger without its members (no card of the release has one) is refused by name and
/// is not read again and again.
#[test]
fn a_reflexive_trigger_without_members_refuses() {
    let (head, rest) = DIES_AND_RETURNS
        .split_once(r#"{"operation":{"args":{"announcement""#)
        .expect("the trigger");
    let (_, tail) = rest
        .split_once(r#""kind":"ReflexiveTrigger"}"#)
        .expect("its kind");
    let bare = format!(r#"{head}{{"operation":{{"kind":"ReflexiveTrigger"}}{tail}"#);
    let Some(why) = refused(&bare) else { return };
    assert!(why.iter().any(|w| w == "shape:reflexive index"), "{why:?}");
}
