//! Parser tests for `cast ... as $spell` and `activate ... creating $alias`
//! in `gx-oracle::vizier::case` (docs/compliance.md), using only invented IDs.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_oracle::vizier::case::{Act, read};

const ID1: &str = "00000000-0000-4000-8000-000000000001";
const ID2: &str = "00000000-0000-4000-8000-000000000002";

fn case(state: &str, actions: &str) -> String {
    format!(
        "compliance = 5;\nid = \"gx.a\";\ncase = \"a\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    )
}

#[test]
fn cast_as_and_activate_creating_parse_and_validate() {
    let st = format!(
        "card oracle \"{ID1}\" as $c {{ owner = A; zone = hand; }}\n\
         card oracle \"{ID2}\" as $m {{ owner = A; zone = battlefield; }}"
    );
    let c = read(&case(
        &st,
        "A cast $c as $sp targeting $m hold;\n\
         A cast $c as $ag choosing { variable x = 2; };\n\
         A activate $m ability printed 1 creating $tok;\n\
         A activate $m ability printed 1 hold creating $act targeting B;\n\
         A activate $m ability printed 2 creating $p choosing { sacrifice = $m; };",
    ))
    .expect("reads");
    let cast_a = |i: usize| match &c.actions[i] {
        Act::Cast { alias, .. } => alias.as_deref(),
        _ => None,
    };
    let act_c = |i: usize| match &c.actions[i] {
        Act::Activate { creating, .. } => creating.as_deref(),
        _ => None,
    };
    assert_eq!((cast_a(0), cast_a(1)), (Some("sp"), Some("ag")));
    assert_eq!(
        (act_c(2), act_c(3), act_c(4)),
        (Some("tok"), Some("act"), Some("p"))
    );
    for bad in [
        "A cast $c as $a as $b;",
        "A cast $c as;",
        "A activate $m ability printed 1 creating;",
        "A activate $m ability printed 1 creating $a creating $b;",
    ] {
        assert_eq!(
            read(&case(&st, bad)).unwrap_err().code,
            Code::Invalid,
            "{bad}"
        );
    }
    for (act, kind) in [
        (
            "A activate $m ability printed 1 as $x;",
            "action:activate-as",
        ),
        (
            "A activate $m ability printed 1 creating [$a];",
            "action:creating",
        ),
        ("A cast $c creating $tok;", "action:creating"),
    ] {
        let e = read(&case(&st, act)).unwrap_err();
        assert_eq!((e.code, e.kind), (Code::Unsupported, kind), "{act}");
    }
}
