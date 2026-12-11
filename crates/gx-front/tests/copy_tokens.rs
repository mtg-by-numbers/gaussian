//! The M1P-6 lane (`gx_front::lower::lanes::m1p_copytok`): "create a token
//! that's a copy of target creature" lowers to `Effect::CreateTokenCopies`
//! (CR 707.2, 701.7a); a copy exception refuses by its kind (CR 707.9), and
//! an entry state or several recipes keep their named refusals. The samples
//! are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, PlayerRef};
use gx_front::ir::tokens::{CopyExcept, CopyTokens};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

const COPY: &str = r#"{"amount":{"args":__N,"kind":"Constant"},"recipe":{"Copy":{
    "exceptions":__X,"object":{"args":{"index":0,"slot":0},"kind":"Target"}}},
    "words":"CreatingEffect"}"#;

const HASTE: &str = r#"[{"args":[{"args":{"kind":"Haste"},"kind":"Keyword"}],
    "kind":"AddAbilities"}]"#;

fn op(n: i32, exceptions: &str, tapped: bool, recipes: usize) -> Value {
    let one = COPY
        .replace("__N", &n.to_string())
        .replace("__X", exceptions);
    let tokens = vec![one; recipes].join(",");
    let s = format!(
        r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],
        "states":[],"tapped":{tapped}}},"players":{{"args":{{"kind":"AbilityController"}},
        "kind":"One"}},"tokens":[{tokens}]}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// Red on origin/main: the shared token lowering refuses `TokenRecipe::Copy`.
#[test]
fn a_token_copy_of_a_target_lowers() {
    let got = effects_of(&op(5, "[]", false, 1));
    let want = Effect::CreateTokenCopies(Box::new(CopyTokens {
        count: Num::Fixed(5),
        who: PlayerRef::You,
        of: ObjRef::Target(0),
        except: CopyExcept::default(),
    }));
    assert_eq!(got, Ok(vec![want]));
}

/// CR 707.9a: an added ability is a copiable value the engine cannot hold
/// yet; the card refuses by the exception's kind, never as a plain copy.
#[test]
fn a_copy_exception_refuses_by_its_kind() {
    let got = effects_of(&op(1, HASTE, false, 1));
    assert_eq!(got, Err("CopyException::AddAbilities".to_owned()));
}

#[test]
fn other_shapes_keep_their_refusals() {
    assert_eq!(
        effects_of(&op(1, "[]", true, 1)),
        Err("engine:token entry".to_owned())
    );
    assert_eq!(
        effects_of(&op(1, "[]", false, 2)),
        Err("engine:token several".to_owned())
    );
}
