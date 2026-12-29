//! What an effect defines for a token works as what is printed on a card (CR 111.3): every keyword
//! that a card of the release prints, given to a token, compiles to the very row it compiles to on a
//! card. So the keyword a trigger stands for (CR 702.108a) is on both, or on neither.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{layout, tokens};
use gx_front::json::{Value, parse};
use gx_front::lower::{lower, tokens::face};
use gx_front::ogram::{self, FaceRec};
use gx_ir::card::Card;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
use std::collections::BTreeMap;

const CARD: &str = r#"{"characteristics":{"card_types":["Creature"],"supertypes":[],
    "subtypes":["Wall"],"mana_cost":null,"power_toughness":[2,2],"loyalty":null,
    "color_indicator":[]},"abilities":[]}"#;
const TOKEN: &str = r#"{"abilities":[],"abilities_of":null,"card_types":["Creature"],
    "chosen_color":false,"chosen_creature_type":false,"colors":[],"name":"FromSubtypes",
    "power_toughness":[{"args":2,"kind":"Constant"},{"args":2,"kind":"Constant"}],
    "subtypes":["Wall"],"supertypes":[]}"#;

/// `sample` with `a` as its one ability.
fn with(sample: &str, a: &Value) -> Value {
    let mut v = parse(sample.as_bytes()).expect("sample JSON parses");
    if let Value::Obj(m) = &mut v {
        for (_, x) in m.iter_mut().filter(|(k, _)| k == "abilities") {
            *x = Value::Arr(vec![a.clone()]);
        }
    }
    v
}

/// The card with the one ability `a`, lowered.
fn printed(a: &Value) -> Result<Card, String> {
    lower(&FaceRec {
        oracle_id: "test-token-keywords".into(),
        face_index: 0,
        name: "Standin".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Known".into(),
        meld: None,
        pool: true,
        card: with(CARD, a),
    })
}

/// The name of the keyword ability `a`, `None` for an ability that is none (CR 702.1).
fn keyword(a: &Value) -> Option<String> {
    let args = a.get("args")?;
    match a.get("kind").and_then(Value::str)? {
        "WithPresentation" => keyword(args.get("ability")?),
        "Mechanic" => args.get("mechanic").and_then(Value::str).map(str::to_owned),
        "Keyword" => Some(format!("{args:?}")),
        _ => None,
    }
}

#[test]
fn a_token_with_a_keyword_has_the_row_of_a_card_with_it() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut seen: BTreeMap<String, (String, Value)> = BTreeMap::new();
    rel.faces(|f, _| {
        let abs = f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]);
        for a in abs {
            if let Some(name) = keyword(a) {
                seen.entry(format!("{a:?}"))
                    .or_insert_with(|| (name, a.clone()));
            }
        }
    })
    .expect("the faces decode");
    let st = Subtypes::default();
    let (mut same, mut marked) = (0usize, 0u64);
    let mut other: BTreeMap<String, String> = BTreeMap::new();
    for (name, a) in seen.values() {
        // A keyword that no creature card compiles with says nothing about tokens.
        let Ok(card) = printed(a) else { continue };
        let Ok(on_card) = layout::compile(&card, &st) else {
            continue;
        };
        let on_token = face(&with(TOKEN, a)).and_then(|f| tokens::face(&f, &st));
        match on_token {
            Ok(t) if format!("{:?}", t.row) == format!("{on_card:?}") => {
                same += 1;
                marked |= on_card.keywords;
            }
            Ok(t) => {
                let bits = (t.row.keywords, on_card.keywords);
                other.insert(name.clone(), format!("another row, keywords {bits:x?}"));
            }
            Err(e) => {
                other.insert(name.clone(), e);
            }
        }
    }
    println!("token keywords: {same} of {} as on a card", seen.len());
    // The check sees a token that has the trigger alone.
    let alone = gx_front::toggle::with(Some("token-keyword-word-dropped"), || {
        seen.values().filter(|(_, a)| {
            let Ok(card) = printed(a) else { return false };
            let on_token = face(&with(TOKEN, a)).and_then(|f| tokens::face(&f, &st));
            let on_card = layout::compile(&card, &st);
            matches!((on_token, on_card), (Ok(t), Ok(c)) if t.row.keywords != c.keywords)
        })
        .count()
    });
    assert_ne!(alone, 0, "a token without its keyword passes for one with it");
    assert!(other.is_empty(), "{} differ: {other:#?}", other.len());
    let triggers = kw::PROWESS | kw::CUMULATIVE_UPKEEP | kw::CASCADE;
    assert_eq!(marked & triggers, triggers, "{marked:x}: a keyword was never compared");
}
