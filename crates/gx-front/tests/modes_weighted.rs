//! Modes that may repeat (CR 700.2d) and modes with a weight under a budget
//! (CR 107.18, 700.2i) lower to one `Effect::ModalWeighted`: a repeatable mode
//! is written as copies next to each other, each with its own target slots,
//! the later copies marked as the same as the one before.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const TARGET: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":null,"slot":0}"#;
const DRAW: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}},
    "kind":"Draw"},"result":4294967294},"kind":"Effect"}"#;

/// One mode with a player target, of the given weight.
fn mode(weight: u8) -> String {
    format!(
        r#"{{"announcement":{{"modes":null,"targets":[{TARGET}]}},"body":{{"instructions":[{DRAW}]}},
        "requires":null,"weight":{weight}}}"#
    )
}

fn constant(n: u8) -> String {
    format!(r#"{{"args":{n},"kind":"Constant"}}"#)
}

/// A spell whose modes weigh `weights`, `min` to `max` chosen, under `budget`.
fn spell(weights: &[u8], (min, max): (u8, u8), budget: Option<u8>, repetition: &str) -> Value {
    let options: Vec<String> = weights.iter().map(|&w| mode(w)).collect();
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":{},
        "count":{{"maximum":{},"minimum":{}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{}],"rules":{{"acceptance":"Required","availability":"Any",
        "repetition":"{repetition}","surcharge":null,"targets":"MayShare"}}}},"targets":[]}},
        "body":{{"instructions":[]}}}}}}"#,
        budget.map_or("null".to_owned(), constant),
        constant(max),
        constant(min),
        options.join(",")
    ))
}

fn weighted(a: &Value) -> gx_front::ir::modal::ModalWeighted {
    let Ok(Ability::Spell(b)) = ability::ability(a) else {
        panic!("not a spell: {:?}", ability::ability(a));
    };
    match b.effects.into_iter().next() {
        Some(Effect::ModalWeighted(w)) => {
            assert_eq!(b.targets.len(), w.pick.modal.modes.len(), "one target per copy");
            *w
        }
        other => panic!("not weighted: {other:?}"),
    }
}

fn refusal(a: &Value) -> String {
    ability::ability(a).err().unwrap_or_default()
}

/// A budget of five over weights 1, 2 and 3 holds 5 + 2 + 1 copies, the
/// modes the current `MAX_MODES`; each copy past the first marks the one before.
#[test]
fn a_pawprint_budget_expands_each_mode_to_what_fits() {
    let w = weighted(&spell(&[1, 2, 3], (0, 5), Some(5), "MayRepeat"));
    assert_eq!(w.budget, 5);
    assert_eq!((w.pick.min, w.pick.max), (0, 5));
    assert_eq!(w.weights, [1, 1, 1, 1, 1, 2, 2, 3]);
    assert_eq!(
        w.same,
        [false, true, true, true, true, false, true, false]
    );
    let first: Vec<u8> = w.pick.modal.modes.iter().map(|m| m.0).collect();
    assert_eq!(first, [0, 1, 2, 3, 4, 5, 6, 7], "each copy has its own target");
}

/// "Choose two, a mode may repeat": each mode is written twice.
#[test]
fn a_repeatable_mode_without_a_budget_takes_max_copies() {
    let w = weighted(&spell(&[1, 1], (2, 2), None, "MayRepeat"));
    assert_eq!(w.budget, 0);
    assert!(w.weights.is_empty());
    assert_eq!(w.same, [false, true, false, true]);
}

/// A budget without a repeat gives each mode one copy and its weight.
#[test]
fn a_budget_without_repeat_keeps_one_copy_each() {
    let w = weighted(&spell(&[1, 2, 3], (0, 3), Some(5), "OnceEach"));
    assert_eq!(w.weights, [1, 2, 3]);
    assert_eq!(w.same, [false; 3]);
}

#[test]
fn what_does_not_fit_refuses_by_name() {
    // Three modes, three copies each: nine copies, nine targets.
    let nine = spell(&[1, 1, 1], (3, 3), None, "MayRepeat");
    assert_eq!(refusal(&nine), "engine:mode targets");
    // A mode heavier than the budget fits no copy.
    let heavy = spell(&[1, 6], (0, 5), Some(5), "MayRepeat");
    assert_eq!(refusal(&heavy), "shape:modes budget");
    // A weight other than 1 with no budget.
    let odd = spell(&[1, 2], (1, 2), None, "OnceEach");
    assert_eq!(refusal(&odd), "shape:mode requires");
    // A repeat of a pick of one.
    let one = spell(&[1, 1], (1, 1), None, "MayRepeat");
    assert_eq!(refusal(&one), "shape:modes rules");
    // No mode chosen without a budget.
    let none = spell(&[1, 1], (0, 2), None, "OnceEach");
    assert_eq!(refusal(&none), "shape:modes count");
}
