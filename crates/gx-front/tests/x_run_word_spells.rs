//! A run word beside other effects (#4344, design B slice 7): a lone variable object word whose
//! body puts its targets onto the battlefield (CR 110.2a), phases them out (CR 702.26a),
//! shuffles the controller's own cards into the library (CR 701.24a) or acts on them in a branch
//! (CR 608.2c), beside effects that name neither the word nor its place (a life loss, CR 119.3),
//! is one place and a run word, so its picks pass the eight places (CR 601.2c, 107.3a, 115.1d).
//! A branch that holds another effect beside the word's act keeps the spread.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Destination, Effect, KeywordAct, TargetKind};
use gx_front::ir::filter::ObjSet;
use gx_front::ir::library::{Chosen, Dest, Library};
use gx_front::json::parse;
use gx_front::lower::ability;

/// "X target permanents".
const X_WORD: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"AnnouncedX"}},
    "distribute":null,"filter":{"args":"Creature","kind":"CardType"},
    "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;
/// "Any number of target creature cards from your graveyard".
const OWN_CARDS: &str = r#"{"chooser":null,"constraints":[],"count":"AnyNumber","distribute":null,
    "filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":
    {"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},
    "kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}"#;

const TAP_WORD: &str = r#"{"args":{"operation":{"args":{"objects":{"args":0,"kind":"Targets"},
    "tapped":true},"kind":"SetTapped"},"result":4294967295},"kind":"Effect"}"#;
const LOSE_X: &str = r#"{"args":{"operation":{"args":{"amount":{"kind":"AnnouncedX"},"players":
    {"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"LoseLife"},"result":4294967294},
    "kind":"Effect"}"#;
const PUT_WORD: &str = r#"{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":
    {"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":
    {"kind":"AbilityController"}}}},"objects":{"args":0,"kind":"Targets"},"qualifiers":[]},
    "kind":"Move"},"result":4294967295},"kind":"Effect"}"#;
const SHUFFLE_WORD: &str = r#"{"args":{"operation":{"args":{"destination":{"Library":{"arrival":
    {"counters":[],"states":[]},"order":"DestinationDefault","position":"Shuffled"}},
    "objects":{"args":0,"kind":"Targets"},"qualifiers":[]},"kind":"Move"},"result":4294967295},
    "kind":"Effect"}"#;
const PHASE_WORD: &str = r#"{"args":{"operation":{"args":{"action":{"PhaseOut":{"until":null}},
    "actor":{"args":{"kind":"AbilityController"},"kind":"One"},"objects":{"args":0,"kind":"Targets"}},
    "kind":"KeywordEach"},"result":4294967295},"kind":"Effect"}"#;
/// "Those creatures don't untap during their controllers' next untap steps."
const HOLD_WORD: &str = r#"{"args":{"operation":{"args":{"affected":{"Objects":{"args":0,
    "kind":"Targets"}},"changes":[{"args":{"UntapStep":{"behavior":"Skip","players":{"args":
    {"args":{"kind":"Affected"},"kind":"ControllerOf"},"kind":"One"}}},"kind":"Rule"}],
    "duration":"DuringControllersNextUntapStep","evaluation":"LiveObjects","source":
    {"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967294},"kind":"Effect"}"#;

/// "If you control a creature with power 4 or greater, <then>."
fn branch(then: &[&str]) -> String {
    format!(
        r#"{{"args":{{"condition":{{"args":{{"left":{{"args":{{"args":{{"filter":{{"args":[
        {{"args":"Creature","kind":"CardType"}},{{"args":{{"property":"Power","test":{{"args":
        {{"comparison":"GreaterOrEqual","value":{{"args":4,"kind":"Constant"}}}},"kind":"Compare"}}}},
        "kind":"Property"}}],"kind":"AllOf"}},"kind":"Permanent","scope":{{"Players":{{"players":
        {{"args":{{"kind":"AbilityController"}},"kind":"One"}},"zone":"Battlefield"}}}}}},
        "kind":"Zone"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"GreaterOrEqual",
        "value":{{"args":1,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},
        "otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}},"kind":"If"}}"#,
        then.join(",")
    )
}

/// An invented spell with `word` and `instructions`.
fn spell(word: &str, instructions: &[&str]) -> Body {
    let a = parse(
        format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{word}]}},
            "body":{{"instructions":[{}]}}}}}}"#,
            instructions.join(",")
        )
        .as_bytes(),
    )
    .expect("sample JSON parses");
    match ability::ability(&a) {
        Ok(Ability::Spell(b)) => b,
        other => panic!("not a spell ability: {other:?}"),
    }
}

/// The body has one `UpTo` place and the count flags `flags`.
fn one_place(b: &Body, flags: (bool, bool)) {
    assert_eq!(b.targets.len(), 1, "{:?}", b.targets);
    assert!(matches!(b.targets[0].kind, TargetKind::UpTo(_, 0)));
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (0, 1, flags.0, flags.1));
}

/// The body keeps the eight-place spread.
fn spread(b: &Body) {
    assert_eq!(b.targets.len(), 8, "{:?}", b.targets);
    assert!(!format!("{:?}", b.effects).contains("RunWord"), "{:?}", b.effects);
}

/// CR 110.2a, 601.2c: "return X target creature cards to the battlefield" is one place and a
/// put of the run word.
#[test]
fn a_put_of_the_word_onto_the_battlefield_is_a_run_word() {
    let word = X_WORD.replace(
        r#""kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}}"#,
        r#""kind":{"Object":{"kind":"Card","zones":["Graveyard"]}}"#,
    );
    let b = spell(&word, &[PUT_WORD]);
    one_place(&b, (true, true));
    let [Effect::Library(l)] = b.effects.as_slice() else {
        panic!("{:?}", b.effects);
    };
    assert!(
        matches!(&**l, Library::Put { from: Chosen::Set(ObjSet::RunWord), to: Dest::Battlefield, .. }),
        "{l:?}"
    );
}

/// CR 119.3, 601.2c: "tap X target creatures; you lose X life": the life loss names neither
/// the word nor its place, so it stands beside the run word.
#[test]
fn a_life_loss_beside_the_word_keeps_its_run_word() {
    let b = spell(X_WORD, &[TAP_WORD, LOSE_X]);
    one_place(&b, (true, true));
    assert_eq!(format!("{:?}", b.effects), "[Tap(RunWord), LoseLife(One(You), X)]");
}

/// CR 702.26a: "any number of target creatures phase out" is one place and a phase-out of the
/// run word.
#[test]
fn a_phase_out_of_the_word_is_a_run_word() {
    let any = X_WORD.replace(r#"{"Exactly":{"kind":"AnnouncedX"}}"#, r#""AnyNumber""#);
    let b = spell(&any, &[PHASE_WORD]);
    one_place(&b, (false, false));
    assert!(
        matches!(b.effects.as_slice(), [Effect::KeywordAct(a)] if **a == KeywordAct::PhaseOut(ObjSet::RunWord)),
        "{:?}",
        b.effects
    );
}

/// CR 701.24a: a shuffle of the controller's own cards into the library is a run word (the
/// compile step shuffles that one library once); a word of anyone's cards keeps the spread.
#[test]
fn a_shuffle_of_your_own_cards_is_a_run_word() {
    let b = spell(OWN_CARDS, &[SHUFFLE_WORD]);
    one_place(&b, (false, false));
    assert_eq!(b.effects, vec![Effect::Move(ObjSet::RunWord, Destination::LibraryShuffled)]);
    spread(&spell(X_WORD, &[SHUFFLE_WORD]));
}

/// CR 608.2c, 502.3: "tap X target creatures; if <condition>, they don't untap" is one place;
/// the branch holds only an act on the run word.
#[test]
fn a_branch_of_acts_on_the_word_is_a_run_word() {
    let b = spell(X_WORD, &[TAP_WORD, &branch(&[HOLD_WORD])]);
    one_place(&b, (true, true));
    let [Effect::Tap(ObjSet::RunWord), Effect::If { then, otherwise, .. }] = b.effects.as_slice()
    else {
        panic!("{:?}", b.effects);
    };
    assert_eq!(then, &vec![Effect::SkipNextUntap(ObjSet::RunWord)]);
    assert!(otherwise.is_empty());
}

/// A branch that holds an effect beside the word's act keeps the spread: the compile step
/// gathers a branch's acts on the word, not the other effects of its arms.
#[test]
fn a_branch_with_an_effect_beside_the_word_keeps_the_spread() {
    spread(&spell(X_WORD, &[&branch(&[TAP_WORD, LOSE_X])]));
}
