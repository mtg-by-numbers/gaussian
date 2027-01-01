//! `Change::CopyOf` (CR 707.2, 613.1a, 613.2a): a resolving "becomes a copy
//! of" effect lowers to one `CopyOf` change over the shared continuous-effect
//! recipient, and a pinned release card whose only refusal was the change now
//! lowers.
//!
//! Red line, on origin/main's pin (the release's own verdicts table):
//! `026b7221-0caf-4c8b-8c1b-e7de836797b7<TAB>Change::CopyOf` — Mirrorweave,
//! "Each other creature becomes a copy of target nonlegendary creature until
//! end of turn", refused by the change and nothing else.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::continuous::Continuous;
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effect;
use gx_front::{lower, ogram};

/// The pinned release's Oracle id for Mirrorweave.
const MIRRORWEAVE: &str = "026b7221-0caf-4c8b-8c1b-e7de836797b7";

/// The release's `CreateContinuousEffect` operation of "each other creature
/// becomes a copy of target nonlegendary creature until end of turn".
fn mirrorweave() -> Value {
    let args = r#"{"source":{"kind":"Source"},"duration":"EndOfTurn","evaluation":"Snapshot",
        "affected":{"Objects":{"kind":"Zone","args":{"kind":"Permanent",
        "scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Creature"},
        {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Target",
        "args":{"slot":0,"index":0}}}}]}}}},
        "changes":[{"kind":"CopyOf","args":{"object":{"kind":"Target",
        "args":{"slot":0,"index":0}},"exceptions":[]}}]}"#;
    parse(format!(r#"{{"kind":"CreateContinuousEffect","args":{args}}}"#).as_bytes())
        .expect("sample JSON parses")
}

/// The affected set: every creature but target 0.
fn others_than_target() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(gx_front::ir::filter::CardType::Creature),
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
            ]),
        ]),
    }
}

/// CR 707.2, 613.1a: the one `CopyOf` change lowers over the shared recipient.
#[test]
fn one_copy_change_over_a_set_lowers() {
    assert_eq!(
        effect(&mirrorweave()),
        Ok(Effect::Continuous(Continuous {
            duration: gx_ir::continuous::Duration::EndOfTurn,
            changes: vec![Change::CopyOf(ObjRef::Target(0), Box::default())],
            on: Recipient::Objects(others_than_target()),
        }))
    );
}

/// The exceptions are read where a token copy's are: removing the mana cost is one
/// (CR 707.9b, 202.3a).
#[test]
fn a_removed_mana_cost_lowers_over_the_shared_recipient() {
    let args = r#"{"source":{"kind":"Source"},"duration":"EndOfTurn","evaluation":"Snapshot",
        "affected":{"Objects":{"kind":"One","args":{"kind":"Target",
        "args":{"slot":0,"index":0}}}},
        "changes":[{"kind":"CopyOf","args":{"object":{"kind":"Target",
        "args":{"slot":0,"index":0}},
        "exceptions":[{"kind":"RemoveManaCost"}]}}]}"#;
    let v = parse(format!(r#"{{"kind":"CreateContinuousEffect","args":{args}}}"#).as_bytes())
        .expect("sample JSON parses");
    let Ok(Effect::Continuous(c)) = effect(&v) else {
        panic!("expected a continuous effect");
    };
    let [Change::CopyOf(_, ex)] = c.changes.as_slice() else {
        panic!("expected one copy change");
    };
    assert!(ex.no_mana_cost && !ex.embalmed);
}

/// Two changes are not one copy: the shared lowering still refuses the copy.
#[test]
fn a_copy_beside_another_change_keeps_the_shared_refusal() {
    let args = r#"{"source":{"kind":"Source"},"duration":"EndOfTurn","evaluation":"Snapshot",
        "affected":{"Objects":{"kind":"One","args":{"kind":"Target",
        "args":{"slot":0,"index":0}}}},
        "changes":[{"kind":"CopyOf","args":{"object":{"kind":"Target",
        "args":{"slot":0,"index":0}},"exceptions":[]}},
        {"kind":"SetController","args":{"kind":"AbilityController"}}]}"#;
    let v = parse(format!(r#"{{"kind":"CreateContinuousEffect","args":{args}}}"#).as_bytes())
        .expect("sample JSON parses");
    assert_eq!(effect(&v), Err("Change::CopyOf".to_owned()));
}

/// The pinned release's own verdict for Mirrorweave no longer refuses it.
/// Skips, saying so, when the release is absent.
#[test]
fn the_release_card_whose_only_refusal_was_copy_of_now_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("copy_of: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let v = lower::verdicts_shared(&rel).expect("the faces decode");
    let got = v.get(MIRRORWEAVE);
    assert!(
        got.is_some_and(|r| r.is_empty()),
        "Mirrorweave still refuses: {got:?}"
    );
}
