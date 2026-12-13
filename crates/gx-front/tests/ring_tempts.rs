//! `KeywordAction::RingTempts` lowers to `KeywordAct::RingTempts`, for the
//! ability's controller alone (CR 701.54a). Hand-written samples; real cards by id.

gx_alloc::install!();

use gx_front::ir::effect::{Effect, KeywordAct};
use gx_front::ir::filter::PlayerRef;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;
use gx_front::lower::{self};
use gx_front::ogram::{self, Release};

fn keyword(action: &str, actor: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Keyword","args":{{"action":{action},"actor":{actor}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const THEM: &str = r#"{"kind":"One","args":{"kind":"TargetPlayer"}}"#;

/// Red on origin/main: `KeywordAction::RingTempts` refuses.
#[test]
fn the_ring_tempts_its_controller() {
    let v = keyword(r#""RingTempts""#, YOU);
    let want = Effect::KeywordAct(Box::new(KeywordAct::RingTempts(PlayerRef::You)));
    assert_eq!(effects_of(&v), Ok(vec![want]));
}

/// Any other actor refuses by its shape (CR 701.54a).
#[test]
fn another_actor_is_refused() {
    let v = keyword(r#""RingTempts""#, THEM);
    assert_eq!(effects_of(&v), Err("shape:ring tempts actor".to_owned()));
}

/// The three cards of the issue lower with the tempt, by Oracle id.
const CARDS: [&str; 3] = [
    "0e353a41-b523-4c22-9bda-d10460ba99c7",
    "111889d4-bcca-4b1f-ad48-3077e2f5136f",
    "69c674c7-48a5-49c8-b0be-3f2b5c6a548c",
];

#[test]
fn real_cards_lower_with_the_tempt() {
    let Some(dir) = ogram::default_dir() else {
        println!("ring_tempts: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("census");
    for id in CARDS {
        let c = all
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers"));
        let text = format!("{:?}", c.card.abilities);
        assert!(text.contains("RingTempts"), "{id} holds the tempt");
    }
}
