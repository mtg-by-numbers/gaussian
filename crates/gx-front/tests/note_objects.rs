//! A set noted once and acted on by the instructions after it
//! (`gx_front::lower::lanes::note_objects`, CR 608.2c, 611.2c, 122.6, 701.26b): counters on
//! the set, a keyword or a pump on it until end of turn, an untap. Each use reads the noted
//! set again, which is the same set only while the noted filter holds tests the uses cannot
//! change; any other filter keeps `Operation::NoteObjects`.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const SEL: &str = r#"{"kind":"Selected","args":0}"#;
const NOT_SOURCE: &str = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}"#;

fn note(filters: &[&str]) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"NoteObjects","args":{{"objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"AllOf","args":[{}]}}}}}}}}}}}}}}"#,
        filters.join(",")
    )
}

fn counters(amount: &str, to: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"PutCounters","args":{{"placements":[{{"amount":{amount},"kind":{{"PowerToughness":[1,1]}},"recipients":{{"kind":"Objects","args":{to}}},"selection":null}}]}}}}}}}}"#
    )
}

fn constant(n: u32) -> String {
    format!(r#"{{"kind":"Constant","args":{n}}}"#)
}

fn keyword(name: &str, to: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{to}}},"changes":[{{"kind":"GrantKeyword","args":{{"kind":"{name}"}}}}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}"#
    )
}

fn untap(to: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"SetTapped","args":{{"objects":{to},"tapped":false}}}}}}}}"#
    )
}

fn body(ins: &[String]) -> Result<Vec<Effect>, String> {
    let b = json(&format!(r#"{{"instructions":[{}]}}"#, ins.join(",")));
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

fn lowers(ins: &[String]) -> Vec<Effect> {
    match body(ins) {
        Ok(e) => e,
        Err(e) => panic!("lowers: {e}"),
    }
}

fn refused(ins: &[String]) -> String {
    match body(ins) {
        Ok(e) => panic!("refused, got {e:?}"),
        Err(e) => e,
    }
}

/// CR 122.6, 611.2c: counters on each creature, then a keyword until end of turn on the same.
#[test]
fn counters_then_keyword() {
    let e = lowers(&[
        note(&[CREATURE, YOU]),
        counters(&constant(1), SEL),
        keyword("Vigilance", SEL),
    ]);
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(matches!(e[1], Effect::Continuous(_)), "{e:?}");
}

/// CR 701.26b: counters, then an untap of the set.
#[test]
fn counters_then_untap() {
    let e = lowers(&[note(&[CREATURE, YOU]), counters(&constant(1), SEL), untap(SEL)]);
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(matches!(e[1], Effect::Untap(_)), "{e:?}");
}

/// The source is not in the set; a token filter and a counted number are plain.
#[test]
fn other_creatures_and_tokens() {
    let e = lowers(&[
        note(&[CREATURE, YOU, NOT_SOURCE]),
        counters(&constant(3), SEL),
        keyword("Trample", SEL),
    ]);
    assert_eq!(e.len(), 2, "{e:?}");
    let e = lowers(&[
        note(&[CREATURE, YOU, r#"{"kind":"Token"}"#]),
        counters(&constant(1), SEL),
        keyword("Trample", SEL),
    ]);
    assert_eq!(e.len(), 2, "{e:?}");
}

/// Both uses name the one set, read again: the battlefield set is in both effects.
#[test]
fn both_uses_name_one_set() {
    let e = lowers(&[
        note(&[CREATURE, YOU]),
        counters(&constant(1), SEL),
        keyword("Vigilance", SEL),
    ]);
    let text = format!("{e:?}");
    assert_eq!(text.matches("Battlefield").count(), 2, "{text}");
}

fn power_at_least_3() -> &'static str {
    r#"{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":3}}}}}"#
}

/// A filter that reads power, toughness, tapped, a keyword or a counter could change
/// across the first use: the note stays refused.
#[test]
fn state_filters_stay_refused() {
    let keyword_filter = r#"{"kind":"HasKeyword","args":{"kind":"Flying"}}"#;
    for f in [power_at_least_3(), r#"{"kind":"Tapped"}"#, keyword_filter, r#"{"kind":"Modified"}"#] {
        let r = refused(&[
            note(&[CREATURE, YOU, f]),
            counters(&constant(1), SEL),
            keyword("Vigilance", SEL),
        ]);
        assert!(r.contains("NoteObjects"), "{f}: {r}");
    }
}

/// A later instruction that still names the noted set and is not a use the lane takes.
#[test]
fn an_untaken_use_keeps_the_refusal() {
    let destroy = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967293,"operation":{{"kind":"Destroy","args":{{"objects":{SEL},"regeneration":true}}}}}}}}"#
    );
    let r = refused(&[
        note(&[CREATURE, YOU]),
        counters(&constant(1), SEL),
        keyword("Vigilance", SEL),
        destroy,
    ]);
    assert!(r.contains("NoteObjects"), "{r}");
}

/// A number that reads the noted set itself.
#[test]
fn a_number_reading_the_set_is_refused() {
    let count = format!(r#"{{"kind":"Count","args":{SEL}}}"#);
    let r = refused(&[note(&[CREATURE, YOU]), counters(&count, SEL), keyword("Vigilance", SEL)]);
    assert!(r.contains("NoteObjects"), "{r}");
}

/// A note with no use after it is no lowering of its own.
#[test]
fn a_lone_note_is_refused() {
    let r = refused(&[note(&[CREATURE, YOU])]);
    assert!(r.contains("NoteObjects"), "{r}");
}
