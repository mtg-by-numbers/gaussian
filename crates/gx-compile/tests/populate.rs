//! Populate lowers and compiles (CR 701.36a, 701.36b, 707.2): one choice of a
//! creature token the controller controls, then `CREATE_TOKEN_COPY` of it,
//! inside a loop over the choice's picks so no candidate makes nothing and
//! the next instruction still runs.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("valid json"),
    }
}

const POPULATE: &str = r#"{"args":{"operation":{"args":{"action":{"Populate":{"times":null}},
    "actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},
    "result":RESULT},"kind":"Effect"}"#;

const HASTE: &str = r#"{"args":{"operation":{"args":{"affected":{"Objects":{"args":0,"kind":"Created"}},
    "changes":[{"args":{"kind":"Haste"},"kind":"GrantKeyword"}],"duration":"Indefinite",
    "evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},
    "result":4294967295},"kind":"Effect"}"#;

const PROLIFERATE: &str = r#"{"args":{"operation":{"args":{"action":{"Proliferate":{"times":null}},
    "actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967294},"kind":"Effect"}"#;

/// An instant (the shape of a real populate spell) with the given instructions.
fn spell(instructions: &[String]) -> String {
    format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],
        "mana_cost":[{{"Generic":2}}],"power_toughness":null}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{}]}}}}}}]}}"#,
        instructions.join(",")
    )
}

fn compile(instructions: &[String]) -> Result<String, String> {
    let card = lower::lower(&face_rec(&spell(instructions)))?;
    let row = layout::compile(&card, &Subtypes::default())?;
    Ok(format!("{:?}", row.ops))
}

/// The `Op { .. }` entries of a compiled routine, up to its `RET`.
fn ops(instructions: &[String]) -> Vec<String> {
    let text = compile(instructions).expect("compiles");
    let mut v: Vec<String> = text.split("Op {").skip(1).map(str::to_owned).collect();
    let ret = v.iter().position(|o| o.contains("opcode: 0,")).expect("a RET");
    v.truncate(ret);
    v
}

fn want(text: &str) -> String {
    format!("{:?}", assemble_text(text).expect("expected ops"))
}

fn populate(result: &str) -> String {
    POPULATE.replace("RESULT", result)
}

/// A lone populate: the choice, the copy inside the loop of its picks, the end.
#[test]
fn populate_chooses_then_copies() {
    let got = compile(&[populate("4294967295")]).expect("populate compiles");
    let ops = "CHOOSE_OBJ r0, #0, ctx.controller\nFOR_EACH_IN r1, s0, #4\n\
               CREATE_TOKEN_COPY r0, r1, ctx.controller\nNEXT #1\nRET";
    assert_eq!(got, want(ops));
}

/// The next instruction names the token made: the creation collects into `s0`
/// and the choice goes to the next free set register, so the collected set is
/// the new token alone, never the picks (CR 111.1, 608.2c).
#[test]
fn the_new_token_is_named_by_the_next_instruction() {
    let got = compile(&[populate("0"), HASTE.into()]).expect("populate then haste compiles");
    let head = want(
        "COLLECT_NEXT s0\nCHOOSE_OBJ r1, #0, ctx.controller\nFOR_EACH_IN r1, s1, #5\n\
         CREATE_TOKEN_COPY r0, r1, ctx.controller\nNEXT #2\nRET",
    );
    // The same four lines lead both routines; the haste part follows.
    let lead: Vec<&str> = head.split("Op {").skip(1).take(4).collect();
    for (a, b) in got.split("Op {").skip(1).zip(&lead) {
        assert_eq!(a.trim_end_matches([',', ' ', '[', ']']), b.trim_end_matches([',', ' ', '[', ']']));
    }
}

/// No creature token to choose is no refusal and no guard on the rest: the
/// instruction after a populate runs whatever the choice found (CR 701.36b), so
/// its routine is the populate's, then the other instruction's, with no jump
/// over it.
#[test]
fn the_next_instruction_is_not_guarded_by_the_copy() {
    let alone = ops(&[populate("4294967295")]);
    let after = ops(&[PROLIFERATE.into()]);
    let both = ops(&[populate("4294967295"), PROLIFERATE.into()]);
    assert_eq!(both.len(), alone.len() + after.len(), "{both:?}");
    assert_eq!(&both[..alone.len()], alone.as_slice());
}
