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
    // CR 608.2d: the colour the ability asks for later is kept for its answer.
    let named = parse(&format!("{pa} choosing {{ choice 1 = color blue; }};")).expect("reads");
    assert!(matches!(&named.actions[0], Act::Activate { colour: Some(c), .. } if c == "blue"));
    let dup = "producing red choosing { choice 1 = mana blue; };";
    for (pre, tail, code, kind) in [
        (pa, "choosing { choice 0 = true; };", Uns, ch),
        (pc, "choosing { choice 0 = color red; };", Uns, ch),
        (pc, "choosing { choice 0 = mana red; };", Uns, cp),
        (pa, dup, Inv, ""),
    ] {
        let e = parse(&format!("{pre} {tail}")).expect_err("refused");
        assert_eq!((e.code, e.kind), (code, kind));
    }
}

#[test]
fn play_face_and_direct_cast_without_alias_read_and_refuse() {
    let id = "00000000-0000-4000-8000-000000000002";
    let c = parse(&format!(
        "A play $a;\n\
         A play $a face front;\n\
         A play $a face back;\n\
         A cast oracle \"{id}\" targeting B;\n\
         A cast oracle \"{id}\" as $explicit targeting B;\n\
         A cast oracle \"{id}\";"
    ))
    .expect("reads");
    assert_eq!(
        c.actions[0],
        Act::Play {
            by: 0,
            card: "a".into(),
            back: false,
        }
    );
    assert_eq!(
        c.actions[1],
        Act::Play {
            by: 0,
            card: "a".into(),
            back: false,
        }
    );
    assert_eq!(
        c.actions[2],
        Act::Play {
            by: 0,
            card: "a".into(),
            back: true,
        }
    );
    let Act::Cast {
        by: 0,
        card: c1,
        alias: None,
        targets: t1,
        ..
    } = &c.actions[3]
    else {
        panic!("expected direct cast without alias");
    };
    assert_eq!(t1, &[Target::Player(1)]);
    let Act::Cast {
        by: 0,
        card: c2,
        alias: None,
        targets: t2,
        ..
    } = &c.actions[4]
    else {
        panic!("expected direct cast with explicit alias");
    };
    assert_eq!(c2, "explicit");
    assert_eq!(t2, &[Target::Player(1)]);
    let Act::Cast {
        by: 0,
        card: c3,
        alias: None,
        targets: t3,
        ..
    } = &c.actions[5]
    else {
        panic!("expected second direct cast without alias");
    };
    assert!(t3.is_empty());
    assert_ne!(c1, c3, "distinct generated aliases");
    assert_ne!(c1, "a");
    assert_ne!(c1, "explicit");
    assert!(c.cards.iter().any(|card| card.alias == *c1 && card.oracle == id));
    assert!(c.cards.iter().any(|card| card.alias == *c3 && card.oracle == id));

    // A generated alias skips any alias declared later in the case.
    let collide = parse(&format!(
        "A cast oracle \"{id}\" targeting B;\n\
         A cast oracle \"{id}\" as ${c1} targeting B;"
    ))
    .expect("skips colliding later alias");
    let Act::Cast { card: skipped, .. } = &collide.actions[0] else {
        panic!();
    };
    assert_ne!(skipped, c1);

    for bad in [
        "A play $a face side;",
        "A play $a face;",
        "A play $a face 1;",
        "A cast oracle \"not-a-uuid\" targeting B;",
    ] {
        assert_eq!(parse(bad).expect_err(bad).code, Inv, "{bad}");
    }
    let e = parse("A play $a hold;").expect_err("refused");
    assert_eq!((e.code, e.kind), (Uns, "action:play-form"));
}

#[test]
fn cast_face_reads_into_back_and_prepared_has_its_own_kind() {
    let c = parse("A cast $a face back;\nA cast $a face front hold;\nA cast $a;").expect("reads");
    let backs: Vec<bool> = c
        .actions
        .iter()
        .map(|a| match a {
            Act::Cast { back, .. } => *back,
            _ => panic!(),
        })
        .collect();
    assert_eq!(backs, [true, false, false]);
    for bad in ["A cast $a face side;", "A cast $a face;", "A cast $a face back face front;"] {
        assert_eq!(parse(bad).expect_err(bad).code, Inv, "{bad}");
    }
    let e = parse("A activate $a ability printed 1 face back;").expect_err("refused");
    assert_eq!((e.code, e.kind), (Uns, "action:face"));
}

/// `cast prepared $a` names the copy of a prepared permanent's prepare spell
/// (CR 723.3c); the plain cast does not.
#[test]
fn a_prepared_cast_is_its_own_flag() {
    let c = parse("A cast prepared $a targeting B; A cast $a;").expect("reads");
    let flags: Vec<bool> = c
        .actions
        .iter()
        .map(|a| match a {
            Act::Cast { prepared, .. } => *prepared,
            _ => panic!("a cast"),
        })
        .collect();
    assert_eq!(flags, [true, false]);
    assert!(parse("A cast prepared;").is_err());
}
