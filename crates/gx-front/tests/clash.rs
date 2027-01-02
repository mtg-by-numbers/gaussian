//! Clash (CR 701.30a-d, #4760): "clash with an opponent; if you win, ..."
//! lowers to `KeywordAct::Clash` holding the won block's effects. Invented
//! shapes, then the release's cards whose one blocker was `Operation::Clash`:
//! each lowers, or refuses by a named reason. The outcome read after a clash
//! and the trigger on winning one keep their kind refusals.

gx_alloc::install!();

use gx_front::ir::effect::{Effect, KeywordAct};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, Release};

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const THEIRS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
const DRAW: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":2}}"#;

/// A body of one clash by `actor` with `opponents`, its `won` and `lost` blocks.
fn clash(actor: &str, opponents: &str, won: &str, lost: &str) -> Result<Vec<Effect>, String> {
    let s = format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Clash","args":{{"actor":{actor},"opponents":{opponents},"won":{won},"lost":{lost}}}}},"result":1}}}}]}}"#
    );
    let v: Value = parse(s.as_bytes()).expect("sample JSON parses");
    ability::body(Some(&v), Vec::new()).map(|b| b.effects)
}

/// "Clash; if you win, draw a card": one clash holding the draw.
#[test]
fn a_clash_with_a_won_step_lowers_to_one_node() {
    let won = format!(r#"[{{"instructions":[{DRAW}]}}]"#);
    let e = clash(YOU, THEIRS, &won, r#"[{"instructions":[]}]"#).expect("lowers");
    let [Effect::KeywordAct(k)] = e.as_slice() else { panic!("one effect, got {e:?}") };
    let KeywordAct::Clash { won: win, .. } = &**k else { panic!("a clash, got {k:?}") };
    assert!(matches!(win.as_slice(), [Effect::Draw(..)]), "{win:?}");
}

/// "Clash; otherwise, draw a card": the step of a clash not won is held apart.
#[test]
fn a_clash_keeps_what_is_done_otherwise() {
    let lost = format!(r#"[{{"instructions":[{DRAW}]}}]"#);
    let e = clash(YOU, THEIRS, "[]", &lost).expect("lowers");
    let [Effect::KeywordAct(k)] = e.as_slice() else { panic!("one effect, got {e:?}") };
    let KeywordAct::Clash { with, won, lost } = &**k else { panic!("a clash, got {k:?}") };
    assert_eq!(*with, None);
    assert!(won.is_empty() && matches!(lost.as_slice(), [Effect::Draw(..)]), "{lost:?}");
}

/// A clash with nothing on a win still lowers: the clash itself is done.
#[test]
fn a_clash_with_no_won_step_lowers_empty() {
    let e = clash(YOU, THEIRS, "[]", "[]").expect("lowers");
    assert!(matches!(e.as_slice(), [Effect::KeywordAct(k)]
        if **k == KeywordAct::Clash { with: None, won: Vec::new(), lost: Vec::new() }));
}

/// Another clasher, another set of opponents and two won blocks refuse by name.
#[test]
fn shapes_the_node_cannot_hold_refuse_by_name() {
    let won = format!(r#"[{{"instructions":[{DRAW}]}}]"#);
    let none = r#"[{"instructions":[]}]"#;
    let other = r#"{"kind":"One","args":{"kind":"ClashOpponent"}}"#;
    let shape = |s: &str| Err(format!("shape:{s}"));
    assert_eq!(clash(other, THEIRS, &won, none), shape("clash players"));
    assert_eq!(clash(YOU, r#"{"kind":"All"}"#, &won, none), shape("clash players"));
    let two = format!(r#"[{{"instructions":[{DRAW}]}},{{"instructions":[{DRAW}]}}]"#);
    assert_eq!(clash(YOU, THEIRS, &two, none), shape("clash won"));
    assert_eq!(clash(YOU, THEIRS, &won, &two), shape("clash lost"));
}

/// The release's cards whose one blocker was `Operation::Clash` (census of
/// release `s240-g0.22.4-r4`, main c2352e893d), each with the refusal it keeps
/// (`None`: it lowers with the clash).
const SINGLE: [(&str, Option<&str>); 24] = [
    // "Clash with defending player": held off until a player who has left does not make all others clash.
    (
        "317ab0b3-1163-4893-a881-4c397feb213d",
        Some("engine:a clash with a player who has left the game is with every player (CR 701.30b)"),
    ),
    ("02f35851-c1be-4162-a6f8-7897325555a7", None),
    ("09e84398-7782-48d0-8411-9055d253395c", None),
    ("0a0be326-643f-449f-a7ff-13b5ae569f20", None),
    ("1b2e0a60-844e-4db7-91fd-323497ab3cbf", None),
    ("2445fb97-a9c9-4078-8a8e-64b8c3951c4a", None),
    ("2f857ef6-c1e5-4b85-b3fb-8163be4895b5", None),
    // Its won step makes a delayed trigger that adds mana in the next main phase (CR 603.7).
    ("314a9604-34ec-4529-bd14-7b63be28669f", None),
    ("398d57bb-4653-4652-aa42-7cea4317be0a", None),
    ("3c5e269e-1baa-4b40-8e0f-1763ac85dc6b", None),
    ("4a3fba0c-50b1-4139-834e-c8fc8e1315bb", None),
    // "If you win, ...; otherwise, ...".
    ("7f527852-bf7d-43a3-be0b-784c73ed88aa", None),
    ("81641cf1-2dcf-4cd3-ab92-7f5e8e20cb84", None),
    ("819351c6-b0d6-42dc-9bd9-d1a3851aad7c", None),
    ("8e353b5f-0692-430e-9558-59818275b13b", None),
    ("97b0b719-d948-4671-97ba-1b2be8cc55e4", None),
    ("9b3b81cf-f020-4e1e-95c7-db44ca153dc1", None),
    ("9c966ba3-3408-4bdd-a4cf-97c9183e1115", None),
    ("af64ce09-b7d9-4db9-905e-c4356f242ced", None),
    ("b420e429-9dec-4993-a45f-3458795e5cbe", None),
    ("bdec1d22-2f89-424b-b48f-46c9158943af", None),
    ("c48ce36d-46c3-4432-8711-1b10f12efc90", None),
    ("c95e75fb-2bf2-431c-b7ca-d84236bffe5c", None),
    ("e5a06062-0513-48af-b92a-420ebbeb1695", None),
];

/// Cards beside a clash that keep a refusal by name: the outcome read after
/// the clash, and the triggers on one (#4760, PR 2); pool cards only.
const KEPT: [(&str, &str); 2] = [
    ("0e2a283b-c06a-4b54-a627-5b4959318b1a", "PlayerEvent::Clashes"),
    ("229b1e23-8e91-46e8-b0c3-1c5b2c9411da", "PlayerEvent::Clashes"),
];

#[test]
fn real_clash_cards_lower_or_refuse_by_name() {
    let Some(dir) = ogram::default_dir() else {
        println!("clash: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let (cards, verdicts) = lower::cached_with_verdicts_shared(&rel).expect("the faces decode");
    let refusals = |id: &str| verdicts.get(id).cloned().unwrap_or_default();
    for (id, why) in SINGLE {
        let lowered = cards.iter().find(|l| l.oracle_id == id);
        match why {
            None => {
                let l = lowered.unwrap_or_else(|| panic!("{id} lowers: {:?}", refusals(id)));
                let text = format!("{:?}", l.card);
                assert!(text.contains("Clash {"), "{id} holds a clash");
            }
            Some(why) => {
                assert!(lowered.is_none(), "{id} must not lower");
                assert_eq!(refusals(id), vec![why.to_owned()], "{id}");
            }
        }
    }
    for (id, why) in KEPT {
        assert!(cards.iter().all(|l| l.oracle_id != id), "{id} must not lower");
        let v = refusals(id);
        assert!(v.iter().any(|r| r == why), "{id}: {v:?}");
        assert!(v.iter().all(|r| r != "Operation::Clash"), "{id}: {v:?}");
    }
}
