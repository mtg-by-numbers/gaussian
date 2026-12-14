//! Tests for `choosing` cost choices on `cast` and `activate` (`sacrifice`,
//! `discard`, `exile`), using abstract fixtures only.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_oracle::vizier::case::{Act, Case, Target, read};

const ID1: &str = "00000000-0000-4000-8000-000000000001";
const ID2: &str = "00000000-0000-4000-8000-000000000002";

fn run(st: &str, acts: &str) -> Result<Case, (Code, &'static str)> {
    let s = format!(
        "compliance = 5;\nid = \"gx.cost\";\ncase = \"c\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{st}\n}}\nactions {{\n{acts}\n}}\n"
    );
    read(&s).map_err(|e| (e.code, e.kind))
}

#[test]
fn cast_and_activate_cost_choices_read_and_refuse_bad_forms() {
    let st = format!(
        "card oracle \"{ID1}\" as $s {{ owner = A; zone = hand; }}\n\
         card oracle \"{ID2}\" as $a {{ owner = A; zone = battlefield; }}\n\
         card oracle \"{ID2}\" as $b {{ owner = A; zone = hand; }}\n\
         card oracle \"{ID2}\" as $c {{ owner = A; zone = graveyard; }}"
    );
    let c = run(
        &st,
        "A cast $s hold choosing { mode_group 1 = [mode 2]; target_group 1 = [B]; variable x = 2; sacrifice = $a; discard = $b; exile = $c; };\n\
         A cast $s choosing { exile = [$a, $c]; sacrifice = [$a, $b]; discard = [$b]; };\n\
         A activate $a ability printed 2 targeting B choosing { exile = $b; exile = $c; };\n\
         A activate $a ability printed 1 hold choosing { exile = [$b, $c]; };",
    )
    .expect("reads cost choices");
    let Act::Cast {
        targets,
        modes,
        costs,
        x,
        hold,
        ..
    } = &c.actions[0]
    else {
        panic!()
    };
    assert_eq!(
        (targets.as_slice(), modes.as_slice(), *x, *hold),
        (&[Target::Player(1)][..], &[2][..], Some(2), true)
    );
    let got: Vec<(&str, &str)> = costs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    assert_eq!(got, [("sacrifice", "a"), ("discard", "b"), ("exile", "c")]);
    assert!(matches!(&c.actions[1], Act::Cast { costs, .. } if costs.len() == 5));
    assert!(
        matches!(&c.actions[2], Act::Activate { ability: 2, targets, costs, .. } if targets.len() == 1 && costs.len() == 2)
    );
    assert!(
        matches!(&c.actions[3], Act::Activate { ability: 1, costs, hold: true, .. } if costs.len() == 2)
    );

    let u = Code::Unsupported;
    for (act, kind) in [
        (
            "A cast $s choosing { exile = 1; };",
            "action:choosing-exile",
        ),
        (
            "A cast $s choosing { exile = [$a, 1]; };",
            "action:choosing-exile",
        ),
        ("A cast $s choosing { sacrifice = A; };", "action:choosing"),
        (
            "A cast $s choosing { divisions = []; };",
            "action:choosing-divisions",
        ),
    ] {
        assert_eq!(run(&st, act), Err((u, kind)));
    }
}

#[test]
fn an_activation_keeps_the_modes_it_names() {
    let st = format!("card oracle \"{ID2}\" as $a {{ owner = A; zone = battlefield; }}");
    let c = run(
        &st,
        "A activate $a ability printed 2 choosing { mode_group 1 = [mode 3]; };\n\
         A activate $a ability printed 1;",
    )
    .expect("reads the modes");
    assert!(matches!(&c.actions[0], Act::Activate { modes, .. } if modes == &[3]));
    assert!(matches!(&c.actions[1], Act::Activate { modes, .. } if modes.is_empty()));
}
