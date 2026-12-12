//! The M1P-6 lane (`gx_front::lower::lanes::m1p_copytok`): "create a token
//! that's a copy of target creature" lowers to `Effect::CreateTokenCopies`
//! (CR 707.2, 701.7a); a copy exception refuses by its kind (CR 707.9), and
//! an entry state or several recipes keep their named refusals. The samples
//! are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Colour, ObjRef, PlayerRef, Supertype};
use gx_front::ir::keyword::Keyword;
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
        tapped: false,
    }));
    assert_eq!(got, Ok(vec![want]));
}

fn copy_with(exceptions: &str, tapped: bool) -> Result<CopyTokens, String> {
    match effects_of(&op(1, exceptions, tapped, 1))?.as_slice() {
        [Effect::CreateTokenCopies(k)] => Ok((**k).clone()),
        other => Err(format!("{other:?}")),
    }
}

fn one(list: &str) -> Result<CopyExcept, String> {
    copy_with(list, false).map(|k| k.except)
}

/// Red on main: every exception refused `CopyException::<kind>`.
#[test]
fn a_size_a_colour_and_a_subtype_lower() {
    let list = r#"[{"args":{"power":{"args":3,"kind":"Constant"},"toughness":{"args":3,
        "kind":"Constant"}},"kind":"SetPowerToughness"},
        {"args":{"colors":{"args":["Black"],"kind":"Listed"},"mode":"Set"},"kind":"Colors"},
        {"args":{"Add":["Zombie"]},"kind":"Subtypes"}]"#;
    let want = CopyExcept {
        set_pt: Some((3, 3)),
        set_colours: Some(vec![Colour::B]),
        add_subtypes: vec!["Zombie".into()],
        ..CopyExcept::default()
    };
    assert_eq!(one(list), Ok(want));
}

#[test]
fn an_added_type_a_removed_supertype_and_a_keyword_lower() {
    let list = r#"[{"args":["Legendary"],"kind":"RemoveSupertypes"},
        {"args":["Artifact","Creature"],"kind":"AddCardTypes"},
        {"args":[{"args":{"kind":"Haste"},"kind":"Keyword"}],"kind":"AddAbilities"}]"#;
    let want = CopyExcept {
        remove_supertypes: vec![Supertype::Legendary],
        add_types: vec![CardType::Artifact, CardType::Creature],
        add_keywords: vec![Keyword::Haste],
        ..CopyExcept::default()
    };
    assert_eq!(one(list), Ok(want));
    assert_eq!(one(HASTE).map(|e| e.add_keywords), Ok(vec![Keyword::Haste]));
}

/// Red on main: `CopyException::SetName`. A name is carried as the string.
#[test]
fn a_name_lowers() {
    let list = r#"[{"args":"Stand In","kind":"SetName"},{"args":{"power":{"args":4,"kind":"Constant"},
        "toughness":{"args":4,"kind":"Constant"}},"kind":"SetPowerToughness"}]"#;
    let e = one(list).expect("lowers");
    assert_eq!((e.name.as_deref(), e.set_pt), (Some("Stand In"), Some((4, 4))));
    let twice = r#"[{"args":"A","kind":"SetName"},{"args":"B","kind":"SetName"}]"#;
    assert_eq!(one(twice), Err("CopyException::SetName".to_owned()));
}

/// A copy that enters tapped keeps its flag (the op's tapped bit).
#[test]
fn a_tapped_copy_lowers_with_its_flag() {
    assert_eq!(copy_with("[]", true).map(|k| k.tapped), Ok(true));
    assert_eq!(copy_with("[]", false).map(|k| k.tapped), Ok(false));
}

/// Types replaced, a name, a mana cost removed, a computed size, an ability
/// that is no plain keyword and a second exception of one kind refuse by kind.
#[test]
fn the_other_exceptions_refuse_by_their_kind() {
    let cases = [
        (r#"[{"args":["Creature"],"kind":"SetCardTypes"}]"#, "SetCardTypes"),
        (r#"[{"args":["Elf"],"kind":"SetTypes"}]"#, "SetTypes"),
        (r#"[{"args":7,"kind":"SetName"}]"#, "SetName"),
        (r#"[{"kind":"RemoveManaCost"}]"#, "RemoveManaCost"),
        (
            r#"[{"args":{"power":{"args":{"kind":"Count"},"kind":"Computed"},"toughness":
            {"args":1,"kind":"Constant"}},"kind":"SetPowerToughness"}]"#,
            "SetPowerToughness",
        ),
        (
            r#"[{"args":[{"args":{"kind":"Ward"},"kind":"Keyword"}],"kind":"AddAbilities"}]"#,
            "AddAbilities",
        ),
        (r#"[{"args":{"Add":["A","B","C","D","E"]},"kind":"Subtypes"}]"#, "Subtypes"),
        (
            r#"[{"args":["Artifact"],"kind":"AddCardTypes"},{"args":["Land"],"kind":"AddCardTypes"}]"#,
            "AddCardTypes",
        ),
    ];
    for (list, k) in cases {
        assert_eq!(one(list), Err(format!("CopyException::{k}")), "{list}");
    }
}

#[test]
fn other_shapes_keep_their_refusals() {
    assert_eq!(
        effects_of(&op(1, "[]", false, 2)),
        Err("engine:token several".to_owned())
    );
}
