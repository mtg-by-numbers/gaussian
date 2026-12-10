//! Parsing tests for `assign combat_damage` in `gx-oracle::vizier::case`
//! (docs/compliance.md), on abstract fixtures of our own.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_oracle::vizier::case::{Act, Target, read};

const ID1: &str = "00000000-0000-4000-8000-000000000001";

fn case(actions: &str) -> String {
    format!(
        "compliance = 5;\nid = \"gx.assign\";\ncase = \"assign\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n\
         card oracle \"{ID1}\" as $atk {{ owner = A; zone = battlefield; }}\n\
         }}\nactions {{\n{actions}\n}}\n"
    )
}

fn assign(shares: Vec<(Target, u32)>, hold: bool) -> Act {
    Act::Assign {
        by: 0,
        source: "atk".into(),
        shares,
        hold,
    }
}

#[test]
fn assign_combat_damage_forms_read() {
    let c = read(&case(
        "A assign combat_damage from $atk = [$b1: 2, B: 4];\n\
         A assign combat_damage from $atk = [$b1: 0, $b2: 3, $b3: 1] hold;\n\
         A assign combat_damage from $atk = [B: 5];\n\
         A assign combat_damage from $atk = [$b1: 3];",
    ))
    .expect("reads");
    let o = |s: &str| Target::Object(s.into());
    assert_eq!(
        c.actions,
        [
            assign(vec![(o("b1"), 2), (Target::Player(1), 4)], false),
            assign(vec![(o("b1"), 0), (o("b2"), 3), (o("b3"), 1)], true),
            assign(vec![(Target::Player(1), 5)], false),
            assign(vec![(o("b1"), 3)], false),
        ]
    );
}

#[test]
fn unsupported_and_invalid_assign_forms_are_refused() {
    let ref_ = |s| {
        let e = read(&case(s)).expect_err("refused");
        (e.code, e.kind)
    };
    for bad in [
        "A assign other from $atk = [$b1: 2];",
        "A assign combat_damage $atk = [$b1: 2];",
        "A assign combat_damage from $atk = $b1;",
        "A assign combat_damage from $atk = [$b1];",
    ] {
        assert_eq!(
            ref_(bad),
            (Code::Unsupported, "action:assign-form"),
            "{bad}"
        );
    }
    assert_eq!(
        ref_("A assign combat_damage from $atk = [$b1: 2] extra;"),
        (Code::Unsupported, "action:modifier")
    );
    assert_eq!(
        ref_("A assign combat_damage from $atk = [$b1: -1];").0,
        Code::Invalid
    );
}
