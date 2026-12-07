//! "For each opponent, up to one target creature that player controls"
//! (CR 115.1c, 601.2c): the M1S-11 lane spreads the word to one optional
//! target for each opponent of up to seven seats and keeps it in
//! `Body::per_player`; any other count, player set or position keeps
//! `shape:cost count`. Hand-written parser shapes: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{TargetForm, TargetKind};
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

const WORD: &str = r#"{"chooser":null,"constraints":[],"count":{"PerPlayer":{"each":{"UpTo":{"args":1,"kind":"Constant"}},"players":PLAYERS}},
    "distribute":null,"filter":{"args":"Creature","kind":"CardType"},
    "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":SLOT}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const PLAIN: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":null,"slot":0}"#;
/// Exile the word `Targets(SLOT)`.
const EXILE: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},
    "visibility":"FaceUp"}},"objects":{"args":SLOT,"kind":"Targets"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}"#;

/// A spell whose targets are `specs`, the word of `players` at `slot`.
fn spell(specs: &[&str], players: &str, slot: usize) -> Value {
    let s = slot.to_string();
    let t: Vec<_> = specs
        .iter()
        .map(|x| x.replace("PLAYERS", players).replace("SLOT", &s))
        .collect();
    let body = EXILE.replace("SLOT", &s);
    let text = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{body}]}}}}}}"#,
        t.join(",")
    );
    parse(text.as_bytes()).expect("sample JSON parses")
}

#[test]
fn the_word_is_one_optional_target_for_each_opponent() {
    let Ok(Ability::Spell(b)) = ability::ability(&spell(&[WORD], OPPONENTS, 0)) else {
        panic!("not lowered")
    };
    assert_eq!(b.targets.len(), 6);
    assert!(
        b.targets
            .iter()
            .all(|t| matches!(t.kind, TargetKind::UpTo(_, 0)))
    );
    let Some((
        0,
        TargetForm::PerPlayer {
            players, min, max, ..
        },
    )) = &b.per_player
    else {
        panic!("no per-player word: {:?}", b.per_player)
    };
    assert_eq!(*players, PlayerSet::Opponents(PlayerRef::You));
    assert_eq!((*min, *max), (0, 1));
    // The exile of the word moves each of its six targets.
    let text = format!("{:?}", b.effects);
    for j in 0..6 {
        assert!(text.contains(&format!("Move(One(Target({j}))")), "{text}");
    }
}

#[test]
fn other_words_keep_their_refusal() {
    let all = r#"{"kind":"All"}"#;
    let refused = |a: Value| ability::ability(&a).err().unwrap_or_default();
    assert_eq!(refused(spell(&[WORD], all, 0)), "shape:cost count");
    assert_eq!(
        refused(spell(&[WORD, PLAIN], OPPONENTS, 0)),
        "shape:cost count"
    );
    assert_eq!(
        refused(spell(&[PLAIN, WORD], OPPONENTS, 1)),
        "shape:cost count"
    );
}
