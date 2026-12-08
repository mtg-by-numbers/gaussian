//! Lowering of `Expr::ManaSpent` (CR 601.2h, 207.2c, 105.4): adamant counts,
//! distinct colours spent (converge, sunburst), maximum per colour, total mana
//! spent, snow mana spent, and refusals on unsupported shapes.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

fn spell_gain(amount: &str) -> Result<Vec<Effect>, String> {
    let raw = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"args":{{"operation":{{"args":{{"amount":{amount},
        "players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}},
        "result":4294967295}},"kind":"Effect"}}]}}}}}}"#
    );
    match ability::ability(&json(&raw))? {
        Ability::Spell(body) => Ok(body.effects),
        other => panic!("not a spell ability: {other:?}"),
    }
}

fn ms(obj: &str, colors: &str, snow: bool, agg: &str) -> String {
    format!(
        r#"{{"kind":"ManaSpent","args":{{"aggregation":"{agg}","filter":{{"colors":{colors},"snow":{snow}}},"object":{obj}}}}}"#
    )
}

#[test]
fn mana_spent_shapes_lower() {
    let src = r#"{"kind":"Source"}"#;
    let ev = r#"{"kind":"EventSubject"}"#;
    for (expr, want) in [
        (
            ms(src, "null", false, "Count"),
            Expr::ManaSpent(ObjRef::Source, 0x3F),
        ),
        (
            ms(src, r#"["Red"]"#, false, "Count"),
            Expr::ManaSpent(ObjRef::Source, 1 << 3),
        ),
        (
            ms(src, r#"["White","Blue"]"#, false, "Count"),
            Expr::ManaSpent(ObjRef::Source, (1 << 0) | (1 << 1)),
        ),
        (
            ms(src, r#"["Colorless"]"#, false, "Count"),
            Expr::ManaSpent(ObjRef::Source, 1 << 5),
        ),
        (
            ms(src, "null", true, "Count"),
            Expr::ManaSpent(ObjRef::Source, 0x7F),
        ),
        (
            ms(src, "null", false, "DistinctColors"),
            Expr::ManaSpentColours(ObjRef::Source),
        ),
        (
            ms(src, "null", false, "MaximumPerColor"),
            Expr::ManaSpentMaxColour(ObjRef::Source),
        ),
        (
            ms(ev, "null", false, "Count"),
            Expr::ManaSpent(ObjRef::EventSubject, 0x3F),
        ),
        (
            ms(ev, "null", false, "DistinctColors"),
            Expr::ManaSpentColours(ObjRef::EventSubject),
        ),
    ] {
        let effects = spell_gain(&expr).expect("lowers");
        let [Effect::GainLife(_, Num::Expr(e))] = effects.as_slice() else {
            panic!("{expr}: {effects:?}");
        };
        assert_eq!(**e, want, "{expr}");
    }
}

#[test]
fn mana_spent_invalid_shapes_refuse() {
    let src = r#"{"kind":"Source"}"#;
    assert_eq!(
        spell_gain(&ms(src, r#"["Red"]"#, true, "Count")).expect_err("snow + color"),
        "shape:mana spent snow color"
    );
    assert_eq!(
        spell_gain(&ms(src, r#"["Red"]"#, false, "DistinctColors")).expect_err("distinct + color"),
        "shape:mana spent filter"
    );
    assert_eq!(
        spell_gain(&ms(src, "null", true, "MaximumPerColor")).expect_err("max + snow"),
        "shape:mana spent filter"
    );
}

/// Repro for #3613: cards whose sole blocker is `Expr::ManaSpent` lower
/// through `Index::lower_one`.
#[test]
fn real_mana_spent_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("mana_spent: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for id in [
        // Converge spell (DistinctColors of Source)
        "1f514b02-7827-4087-a6b7-bd6a3f520a64",
        // Adamant spell (Count of Red on Source >= 3)
        "1e94e647-9150-4b22-aa9f-d195f64fb20a",
        // Sunburst entering replacement (DistinctColors of Source)
        "5ea3e672-ae14-49a4-badb-f713497dd126",
        // Trigger intervening-if on EventSubject total mana spent
        "088acd15-029b-4091-960a-d5060a364ca9",
        // Colourless adamant (MaximumPerColor of Source >= 3)
        "67dae813-907e-456d-9e91-2d7c85f1d574",
    ] {
        assert!(
            ix.lower_one(id).expect("index read").is_some(),
            "{id}: should lower"
        );
    }
}
