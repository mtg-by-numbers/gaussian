//! A choice between two words with no rules meaning (CR 614.12b, 607.2f) and
//! the abilities preceded by one of them (CR 607.2m, 614.12b): the entry
//! choice lowers to `Choose::Word(2)` (the words themselves have no rules
//! meaning, so the IR keeps only how many there are) and each `ChosenWord`
//! wrapper lowers to `Ability::Anchored` with the index of its word in the
//! face's own choice. The shapes are the release's own JSON, built here; the
//! reach test uses the pinned release and skips when it is absent.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::enter::{Choose, Entry};
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::lower::lanes::core_word;
use gx_front::ogram;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("json parses")
}

/// The release's entry choice of two words, with `options` as written.
fn word_entry(options: &str) -> Value {
    parse(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"SourceEntering",
        "event":{{"Enter":{{"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue",
        "args":{{"choosers":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"kind":"Word","terms":{{"count":{{"Exactly":{{"kind":"Constant","args":1}}}},
        "options":{options},"except":[],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}]}}}}}}"#
    ))
}

const TWO: &str = r#"[{"args":"Ashen","kind":"Text"},{"args":"Verdant","kind":"Text"}]"#;

/// The release's `Conditional` wrapper around one ability, for word `word`.
fn anchored(word: &str, otherwise: &str) -> Value {
    parse(&format!(
        r#"{{"kind":"Conditional","args":{{"condition":{{"args":"{word}","kind":"ChosenWord"}},"otherwise":{otherwise},
        "then":[{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One",
        "args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":2}}}}}}}}}}]}},
        "event":{{"Turn":{{"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"point":"EndStepBegins"}}}},
        "intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}]}}}}"#
    ))
}

/// CR 614.12b, 607.2f: "as this enters, choose A or B" is one choice between
/// two words, and the IR keeps its count, not the words.
#[test]
fn a_two_word_entry_choice_lowers() {
    let x = word_entry(TWO);
    let Ok(Ability::Enter(e)) = lower::ability::ability(&x) else {
        panic!("expected an entry");
    };
    assert_eq!(
        *e,
        Entry {
            choose: Some(Choose::Word(2)),
            ..Entry::default()
        }
    );
    assert_eq!(core_word::face_words(&[x]), ["Ashen", "Verdant"]);
}

/// A word choice of another count, or with options that are not words, refuses
/// `shape:word choice of n`.
#[test]
fn other_word_choices_stay_refused() {
    let three =
        r#"[{"args":"A","kind":"Text"},{"args":"B","kind":"Text"},{"args":"C","kind":"Text"}]"#;
    let one = r#"[{"args":"A","kind":"Text"}]"#;
    let term = r#"[{"args":"A","kind":"Text"},{"kind":"Term","args":{"family":"ChoosableColor","form":"AnyColor","operands":[]}}]"#;
    for (options, n) in [(three, 3), (one, 1), (term, 2)] {
        assert_eq!(
            lower::ability::ability(&word_entry(options)).unwrap_err(),
            format!("shape:word choice of {n}")
        );
    }
}

/// CR 607.2m, 614.12b: each `then` ability lowers to `Anchored` with the index
/// of its word in the face's own choice; a word the face does not offer and an
/// `otherwise` branch refuse by name.
#[test]
fn the_anchored_ability_reads_its_word_index() {
    let words = vec!["Ashen".to_owned(), "Verdant".to_owned()];
    let lower = |x: &Value| {
        core_word::with_words(words.clone(), || {
            lower::ability::ability(x).map(|a| format!("{a:?}"))
        })
    };
    let second = lower(&anchored("Verdant", "[]")).expect("lowers");
    assert!(second.contains("word: 1"), "{second}");
    let first = lower(&anchored("Ashen", "[]")).expect("lowers");
    assert!(first.contains("word: 0"), "{first}");
    assert_eq!(
        lower(&anchored("Grixis", "[]")).unwrap_err(),
        "shape:anchor word unknown"
    );
    let otherwise = lower(&anchored(
        "Ashen",
        r#"[{"kind":"Keyword","args":{"kind":"Flying"}}]"#,
    ))
    .unwrap_err();
    assert_eq!(otherwise, "shape:anchor otherwise");
}

/// The pool's two-word cards: the ones whose two abilities are both triggered
/// abilities lower, and the rest keep the refusal of the shape they still need
/// (measured at the release the pinned data names). A word-anchored static is
/// refused by the compiler (`shape:anchor word on Static`), not here.
#[test]
fn the_two_word_cards_of_the_pool_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("anchor_words: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 14] = [
        "228d3307-69a9-45ce-a610-77754ed50877",
        "240a33a8-23a0-4cb2-a9fd-1a2a21966bb8",
        "295a831c-490e-42ba-afc1-dab3524a4f0c",
        "31061e34-042e-40c3-99ab-752795ab4324",
        "40f66e21-5b60-4e42-927d-65397e7ad544",
        "4cfaa5cf-cc3d-49a7-9544-38a8bb7e9ec1",
        "4d819d35-5cd3-48f1-a77a-b7c3ff82c62e",
        "5958e9e3-9457-48e1-afc1-a5c89e3b0ed0",
        "64df560a-905f-45d1-bc70-14d99e3112d3",
        "674e2683-31c0-4fee-95fb-98b1201e41e7",
        "91596da5-5b1a-430c-a878-7757ae366b6b",
        "cc9088c4-6f6b-4a1a-90f1-794eb1e938c6",
        "e7af31ff-fa1b-4225-b3bc-fde80ac72d0a",
        "ebb24fc7-dc71-4712-8c2a-b5920f78e55d",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut lowered = Vec::new();
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        if lower::judge(&schema, f).is_ok() {
            lowered.push(f.oracle_id.clone());
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 14, "every id is one face");
    // The two whose two abilities are triggered abilities and whose bodies
    // need nothing else; the others keep a kind their own shape needs.
    // The third (cc9088c4) lowers since `CostPart::Move` did (CR 602.2b); the
    // fourth (ebb24fc7) since the impulse exile (M1P-1; CR 406.1, 601.2);
    // the fifth (40f66e21) since "that player controls" (CR 603.2); the sixth
    // (228d3307) since "a creature died under your control this turn"
    // (CR 700.4); the seventh (295a831c) since the land-filtered graveyard zone
    // (CR 305.1); the eighth (4cfaa5cf) since a word-anchored trigger of two
    // main phases is two anchored abilities (CR 607.2m, 505.1);
    // the ninth (91596da5) since the finality counter (CR 122.1h); the tenth
    // (674e2683) since a target player loses the game (CR 104.3e); the eleventh
    // (240a33a8) since spell-target filters lower (CR 115.9b); the twelfth
    // (31061e34) since a trigger hears counters of any kind (CR 122.6); the thirteenth
    // (64df560a) since an attack is the cause of an additional trigger (CR 603.2d).
    assert_eq!(lowered.len(), 13, "{lowered:?}");
}
