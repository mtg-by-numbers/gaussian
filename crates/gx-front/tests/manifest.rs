//! `Operation::Manifest` and `KeywordAction::ManifestDread` lower to
//! `KeywordAct::Manifest` (CR 701.40a, 701.58a, 701.62a): the acting player
//! takes the top of their own library or of another player's, a number of times. The samples are
//! written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{Effect, KeywordAct, ManifestKind};
use gx_front::ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_front::ir::library::{Chosen, Dest, FaceDown, Library, Turned};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const THEIRS: &str = r#"{"kind":"ControllerOf","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;
const INERT: &str = r#"{"controller":null,"counters":[],"states":[],"tapped":false}"#;

fn one(p: &str) -> String {
    format!(r#"{{"kind":"One","args":{p}}}"#)
}

fn manifest(actor: &str, cloak: bool, entry: &str, source: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Manifest","args":{{"actor":{actor},"cloak":{cloak},"entry":{entry},
        "source":{source}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn top(count: &str, player: &str) -> String {
    format!(r#"{{"TopOfLibrary":{{"count":{count},"player":{player}}}}}"#)
}

fn act(who: PlayerRef, kind: ManifestKind, n: i32) -> Effect {
    Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who,
        library: None,
        kind,
        count: Num::Fixed(n),
    }))
}

const ONE: &str = r#"{"kind":"Constant","args":1}"#;

/// Red on origin/main: `Operation::Manifest` refuses.
#[test]
fn a_manifest_is_by_the_actor() {
    let v = manifest(&one(YOU), false, INERT, &top(ONE, YOU));
    let want = act(PlayerRef::You, ManifestKind::Manifest, 1);
    assert_eq!(effects_of(&v), Ok(vec![want]));
}

#[test]
fn the_controller_of_a_target_manifests() {
    let v = manifest(&one(THEIRS), false, INERT, &top(ONE, THEIRS));
    let who = PlayerRef::ControllerOf(ObjRef::Target(0));
    assert_eq!(
        effects_of(&v),
        Ok(vec![act(who, ManifestKind::Manifest, 1)])
    );
}

#[test]
fn a_cloak_and_a_count() {
    let two = r#"{"kind":"Constant","args":2}"#;
    let v = manifest(&one(YOU), true, INERT, &top(two, YOU));
    assert_eq!(
        effects_of(&v),
        Ok(vec![act(PlayerRef::You, ManifestKind::Cloak, 2)])
    );
}

#[test]
fn a_counted_number_is_read_by_last_known_information() {
    let n = r#"{"kind":"CountCounters","args":{"information":"CurrentOrLastKnown","kind":null,
        "recipients":{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}}}}"#;
    let v = manifest(&one(YOU), false, INERT, &top(n, YOU));
    assert!(matches!(
        effects_of(&v).as_deref(),
        Ok([Effect::KeywordAct(a)]) if matches!(&**a, KeywordAct::Manifest { count, .. } if *count != Num::Fixed(1))
    ));
}

#[test]
fn another_players_library_is_named() {
    let v = manifest(&one(YOU), false, INERT, &top(ONE, THEIRS));
    let want = Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who: PlayerRef::You,
        library: Some(PlayerRef::ControllerOf(ObjRef::Target(0))),
        kind: ManifestKind::Manifest,
        count: Num::Fixed(1),
    }));
    assert_eq!(effects_of(&v), Ok(vec![want]));
}

/// CR 701.40a, 701.58a: chosen cards are put face down under the actor's control; a counter is not read.
#[test]
fn chosen_cards_are_put_face_down() {
    let cards = format!(r#"{{"Cards":{}}}"#, one(r#"{"kind":"Source"}"#));
    let put = |to, tapped| {
        Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(ObjSet::One(ObjRef::Source)),
            to: Dest::BattlefieldTurned(Turned::FaceDown(to)),
            tapped,
            controller: PlayerRef::You,
        }))
    };
    let of = |cloak, entry: &str| effects_of(&manifest(&one(YOU), cloak, entry, &cards));
    assert_eq!(of(false, INERT), Ok(vec![put(FaceDown::Manifested, false)]));
    let tapped = INERT.replace("false", "true");
    assert_eq!(of(true, &tapped), Ok(vec![put(FaceDown::Cloaked, true)]));
    let marked = INERT.replace(
        r#""counters":[]"#,
        r#""counters":[[{"PowerToughness":[1,1]},{"kind":"Constant","args":1}]]"#,
    );
    assert!(of(false, &marked).is_err());
}

#[test]
fn cards_from_a_pile_refuse() {
    let v = manifest(&one(YOU), false, INERT, r#"{"Cards":{}}"#);
    assert!(effects_of(&v).is_err());
}

#[test]
fn a_changed_entry_refuses() {
    let tapped = r#"{"controller":null,"counters":[],"states":[],"tapped":true}"#;
    let v = manifest(&one(YOU), false, tapped, &top(ONE, YOU));
    assert!(effects_of(&v).is_err());
}

fn dread(times: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Keyword","args":{{"action":{{"ManifestDread":{{"times":{times}}}}},
        "actor":{}}}}}"#,
        one(YOU)
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn a_manifest_dread_is_one_card() {
    let want = act(PlayerRef::You, ManifestKind::Dread, 1);
    assert_eq!(effects_of(&dread("null")), Ok(vec![want]));
}

#[test]
fn a_manifest_dread_with_a_count_lowers() {
    let want = act(PlayerRef::You, ManifestKind::Dread, 1);
    assert_eq!(effects_of(&dread(ONE)), Ok(vec![want]));
}
