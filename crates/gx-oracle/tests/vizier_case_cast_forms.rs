//! Parsing tests for `choosing { choice ... }` and cast cost choices.
gx_alloc::install!();

use gx_oracle::vizier::Code::{Invalid as Inv, Unsupported as Uns};
use gx_oracle::vizier::case::{Act, CastChoice as CC, Target, read};

fn parse(acts: &str) -> Result<gx_oracle::vizier::case::Case, gx_oracle::vizier::Refusal> {
    let h = "compliance = 5; id = \"gx.cf\"; case = \"cf\"; rules = \"r\"; oracle = \"o\";";
    let id = "00000000-0000-4000-8000-000000000001";
    let s = format!("card oracle \"{id}\" as $a {{ owner = A; zone = battlefield; }}");
    let src = format!("{h} defaults = isolated_action_v3; state {{ {s} }} actions {{ {acts} }}");
    read(&src)
}

#[test]
fn choosing_choice_and_cast_costs_read_and_refuse() {
    let c = parse(
        "A cast $a choosing { choice 0 = true; }; A cast $a choosing { choice 0 = false; }; \
         A cast $a choosing { choice 0 = 2; }; A cast $a choosing { choice 0 = B; }; \
         A cast $a choosing { choice 0 = true; sacrifice = $b; target_group 1 = [$c]; }; \
         A cast $a targeting $c choosing { target_group 1 = [$c]; choice 0 = B; }; \
         A cast $a choosing { discard = $b; }; \
         A activate $a ability printed 1 choosing { choice 1 = mana red; }; \
         A activate $a ability printed 2 choosing { sacrifice = $b; choice 1 = mana black; };",
    )
    .expect("reads");
    let exp = [
        (0, Some(CC::Bool(true)), 0),
        (0, Some(CC::Bool(false)), 0),
        (0, Some(CC::Count(2)), 0),
        (0, Some(CC::Player(1)), 0),
        (1, Some(CC::Bool(true)), 1),
        (1, Some(CC::Player(1)), 0),
        (0, None, 1),
    ];
    for (a, e) in c.actions[..7].iter().zip(exp) {
        let Act::Cast {
            targets: t,
            choices: ch,
            costs: co,
            ..
        } = a
        else {
            panic!()
        };
        assert_eq!((t.len(), ch.first().map(|x| x.1.clone()), co.len()), e);
    }
    let tc = [Target::Object("c".into())];
    assert!(matches!(&c.actions[5], Act::Cast { targets, .. } if targets == &tc));
    assert!(matches!(&c.actions[7], Act::Activate { producing: Some(p), .. } if p == "red"));
    assert!(matches!(
        &c.actions[8],
        Act::Activate { producing: Some(p), costs, .. } if p == "black" && costs.len() == 1
    ));
    let (ch, cp) = ("action:choosing-choice", "action:cast-producing");
    let (pa, pc) = ("A activate $a ability printed 1", "A cast $a");
    let dup = "producing red choosing { choice 1 = mana blue; };";
    for (pre, tail, code, kind) in [
        (pa, "choosing { choice 1 = color blue; };", Uns, ch),
        (pa, "choosing { choice 0 = true; };", Uns, ch),
        (pc, "choosing { choice 0 = color red; };", Uns, ch),
        (pc, "choosing { choice 0 = mana red; };", Uns, cp),
        (pa, dup, Inv, ""),
    ] {
        let e = parse(&format!("{pre} {tail}")).expect_err("refused");
        assert_eq!((e.code, e.kind), (code, kind));
    }
}
