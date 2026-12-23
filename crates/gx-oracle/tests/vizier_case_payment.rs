//! Payment action parsing tests for `gx-oracle::vizier::case`.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_oracle::vizier::case::{Act, COLOURS, Payment, read};

const ID1: &str = "00000000-0000-4000-8000-000000000001";

fn case(actions: &str) -> String {
    format!(
        "compliance = 5;\nid = \"gx.pay\";\ncase = \"pay\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n\
         card oracle \"{ID1}\" as $src {{ owner = A; zone = battlefield; }}\n\
         card oracle \"{ID1}\" as $vic {{ owner = A; zone = battlefield; }}\n\
         }}\nactions {{\n{actions}\n}}\n"
    )
}

#[test]
fn supported_payment_forms_read() {
    let mut acts = String::from(
        "A payment auto;\nB payment cancel;\nA payment commit;\n\
         A payment activate $src;\nB payment activate $src sacrificing $vic;\n\
         A payment spend red from $src;\nA payment spend white for 1;\nB cancel decision;\n",
    );
    for c in COLOURS {
        acts.push_str(&format!("A payment spend {c};\n"));
    }
    let with_defs = case(&acts).replace("state {", "definitions {}\nstate {");
    let c = read(&with_defs).expect("reads");
    let pay = |by, kind| Act::Payment { by, kind };
    let mut want = vec![
        pay(0, Payment::Auto),
        pay(1, Payment::Cancel),
        pay(0, Payment::Commit),
        pay(0, Payment::Activate { source: "src".into(), sacrifice: None }),
        pay(1, Payment::Activate { source: "src".into(), sacrifice: Some("vic".into()) }),
        pay(0, Payment::SpendFrom("red".into(), "src".into())),
        pay(0, Payment::SpendFor("white".into(), 1)),
        Act::Cancel(1),
    ];
    want.extend(COLOURS.iter().map(|c| pay(0, Payment::Spend((*c).into()))));
    assert_eq!(c.actions, want);
}

#[test]
fn unsupported_payment_subforms_refuse_by_specific_kind() {
    for (act, kind) in [
        ("A payment activate $src extra;", "action:payment-activate"),
        ("A payment spend white for;", "action:payment-form"),
        ("A payment assist B;", "action:payment-assist"),
        ("A payment contribute 2;", "action:payment-assist"),
        ("A payment activate_special;", "action:payment-special"),
        ("A payment splice B;", "action:payment-splice"),
        ("A payment spend purple;", "action:payment-form"),
        ("A payment unknown;", "action:payment-form"),
        ("A cancel other;", "action:cancel"),
    ] {
        let e = read(&case(act)).expect_err(act);
        assert_eq!((e.code, e.kind), (Code::Unsupported, kind), "{act}");
    }
}
