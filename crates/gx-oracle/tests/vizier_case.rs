//! The compliance-corpus case reader (docs/compliance.md), on fixtures of
//! our own: no corpus file, card name or Oracle text is read here.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_oracle::vizier::case::{Act, PickList, Target, Zone, read};

const ID1: &str = "00000000-0000-4000-8000-000000000001";
const ID2: &str = "00000000-0000-4000-8000-000000000002";

fn case(state: &str, actions: &str) -> String {
    format!(
        "compliance = 5;\nid = \"gx.t\";\ncase = \"t\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    )
}

fn refused(state: &str, actions: &str) -> (Code, &'static str) {
    let e = read(&case(state, actions)).expect_err("refused");
    (e.code, e.kind)
}

#[test]
fn a_case_reads_with_the_profile_defaults() {
    let c = read(&case(
        &format!(
            "player C {{ life = 7; }}\nmana B = {{ red: 2, colorless: 1 }};\n\
             zone A.library bottom_to_top {{ card oracle \"{ID1}\" as $low; card oracle \"{ID2}\" as $top; }}\n\
             card oracle \"{ID2}\" as $wall {{ owner = A; zone = battlefield; tapped = true; counters = {{\"+1/+1\": 2}}; }}"
        ),
        &format!("B cast oracle \"{ID1}\" as $bolt targeting C hold;\nA pass priority;"),
    ))
    .expect("reads");
    assert_eq!(c.labels, ["A", "B", "C"]);
    assert_eq!(
        (c.active, c.priority, c.turn_number),
        (1, 1, 1),
        "the first actor is active"
    );
    assert_eq!(
        (c.phase.as_str(), c.step.as_str()),
        ("precombat_main", "none")
    );
    assert_eq!(c.life, [(2, 7)]);
    assert_eq!(
        c.mana,
        [(1, vec![("red".into(), 2), ("colorless".into(), 1)])]
    );
    let names: Vec<&str> = c.cards.iter().map(|c| c.alias.as_str()).collect();
    assert_eq!(
        names,
        ["top", "low", "wall", "bolt"],
        "library top first, then the cast card"
    );
    let wall = &c.cards[2];
    assert_eq!(
        (wall.zone, wall.controller, wall.tapped),
        (Zone::Battlefield, Some(0), true)
    );
    assert_eq!(wall.counters, [("+1/+1".to_string(), 2)]);
    assert_eq!((c.cards[3].zone, c.cards[3].owner), (Zone::Hand, 1));
    assert_eq!(
        c.actions[0],
        Act::Cast {
            by: 1,
            card: "bolt".into(),
            alias: None,
            targets: vec![Target::Player(2)],
            groups: vec![],
            modes: vec![],
            choices: vec![],
            costs: vec![],
            x: None,
            divisions: vec![],
            hold: true,
            back: false,
            prepared: false
        }
    );
    assert_eq!(c.actions[1], Act::Pass(0));
}

#[test]
fn checkpoint_and_assert_replay_read_as_directives() {
    let c = read(&case("", "A pass priority;\ncheckpoint;\nassert_replay;")).expect("reads");
    assert_eq!(
        c.actions,
        [Act::Pass(0), Act::Checkpoint, Act::AssertReplay]
    );
}

#[test]
fn choices_combat_and_activations_read() {
    let c = read(&case(
        &format!("card oracle \"{ID1}\" as $a {{ owner = A; zone = battlefield; controlled_since = current_turn; }}"),
        "A activate $a ability printed 2 targeting $a, B hold;\n\
         A cast $a choosing { mode_group 1 = [mode 2]; target_group 1 = [$a]; variable x = 3; };\n\
         A attack [$a] at B;\nB block [$a -> $a] hold;\nA choose for $a choice 1 = [$a];",
    ))
    .expect("reads");
    assert!(c.cards[0].sick);
    assert!(
        matches!(&c.actions[0], Act::Activate { ability: 2, targets, hold: true, .. } if targets.len() == 2)
    );
    assert!(matches!(&c.actions[1], Act::Cast { modes, x: Some(3), .. } if modes == &[2]));
    assert!(matches!(
        &c.actions[2],
        Act::Attack {
            at: Target::Player(1),
            hold: false,
            ..
        }
    ));
    assert!(matches!(&c.actions[3], Act::Block { pairs, hold: true, .. } if pairs.len() == 1));
    assert_eq!(
        c.actions[4],
        Act::ChooseMany {
            by: 0,
            picks: PickList::Targets(vec![Target::Object("a".into())]),
        }
    );
}

#[test]
fn variables_divisions_and_the_opening_hand_are_actions() {
    let c = read(&case(
        &format!("card oracle \"{ID1}\" as $a {{ owner = A; zone = hand; }}"),
        "A keep opening_hand;\nB mulligan;\nA variables x = 1, y = 3;\n\
         A cast $a choosing { target_group 1 = [B, A]; divisions 1 = [3, 2]; };\n\
         A activate $a ability printed 1 choosing { variable x = 2; };",
    ))
    .expect("reads");
    assert_eq!(c.actions[0], Act::Keep(0));
    assert_eq!(c.actions[1], Act::Mulligan(1));
    assert_eq!(
        c.actions[2],
        Act::Variables {
            by: 0,
            values: vec![("x".into(), 1), ("y".into(), 3)]
        }
    );
    assert!(matches!(&c.actions[3], Act::Cast { divisions, .. } if divisions == &[3, 2]));
    assert!(matches!(&c.actions[4], Act::Activate { x: Some(2), .. }));
}

#[test]
fn an_attacker_may_name_its_own_defender() {
    let c = read(&case(
        &format!("card oracle \"{ID1}\" as $a {{ owner = A; zone = battlefield; }}"),
        "A attack [$a -> $w, $b, $c -> B] at A;",
    ))
    .expect("reads");
    let Act::Attack { attackers, at, .. } = &c.actions[0] else {
        panic!("an attack");
    };
    assert_eq!(*at, Target::Player(0));
    assert_eq!(
        *attackers,
        [
            ("a".to_string(), Some(Target::Object("w".into()))),
            ("b".to_string(), None),
            ("c".to_string(), Some(Target::Player(1))),
        ]
    );
}

#[test]
fn an_attack_reads_its_bands_in_written_order() {
    let c = read(&case(
        &format!("card oracle \"{ID1}\" as $a {{ owner = A; zone = battlefield; }}"),
        "A attack [$a, $b, $c, $d] at B band [$a, $b] band [$c,$d] hold;",
    ))
    .expect("reads");
    let Act::Attack { bands, hold, .. } = &c.actions[0] else {
        panic!("an attack");
    };
    assert!(*hold);
    let want: [&[&str]; 2] = [&["a", "b"], &["c", "d"]];
    assert_eq!(bands.len(), 2);
    for (got, want) in bands.iter().zip(want) {
        assert_eq!(got.iter().map(String::as_str).collect::<Vec<_>>(), want);
    }
}

#[test]
fn list_answers_read_empty_targets_and_ordinals() {
    let c = read(&case(
        "",
        "A choose for $x choice 0 = [];\n\
         A choose for $x choice 0 = [$a, $b];\n\
         A choose for $x choice 0 = [$a, B];\n\
         A choose for $x choice 0 = [1, 3];",
    ))
    .expect("reads");
    assert_eq!(
        c.actions,
        [
            Act::ChooseMany {
                by: 0,
                picks: PickList::Targets(vec![]),
            },
            Act::ChooseMany {
                by: 0,
                picks: PickList::Targets(vec![
                    Target::Object("a".into()),
                    Target::Object("b".into()),
                ]),
            },
            Act::ChooseMany {
                by: 0,
                picks: PickList::Targets(vec![Target::Object("a".into()), Target::Player(1)]),
            },
            Act::ChooseMany {
                by: 0,
                picks: PickList::Ordinals(vec![1, 3]),
            },
        ]
    );
    assert_eq!(
        refused("", "A choose for $x choice 0 = [$a, 1];"),
        (Code::Unsupported, "action:choose-value")
    );
    assert_eq!(
        refused("", "A choose for $x choice 0 = [\"text\"];"),
        (Code::Unsupported, "action:choose-value")
    );
    assert_eq!(
        refused("", "A choose for $x choice 0 = [0];").0,
        Code::Invalid
    );
    assert_eq!(
        refused("", "A choose for $x choice 0 = [-1];").0,
        Code::Invalid
    );
}

#[test]
fn ordered_answers_read_empty_targets_and_ordinals() {
    let c = read(&case(
        "",
        "A choose for $x choice 0 = ordered [];\n\
         A choose for $x choice 0 = ordered [$b, $a];\n\
         A choose for $x choice 0 = ordered [2, 1];\n\
         A choose for $x choice 0 = ordered [3, 1, 2];",
    ))
    .expect("reads");
    assert_eq!(
        c.actions,
        [
            Act::ChooseOrdered {
                by: 0,
                picks: PickList::Targets(vec![]),
            },
            Act::ChooseOrdered {
                by: 0,
                picks: PickList::Targets(vec![
                    Target::Object("b".into()),
                    Target::Object("a".into()),
                ]),
            },
            Act::ChooseOrdered {
                by: 0,
                picks: PickList::Ordinals(vec![2, 1]),
            },
            Act::ChooseOrdered {
                by: 0,
                picks: PickList::Ordinals(vec![3, 1, 2]),
            },
        ]
    );
    assert_eq!(
        refused("", "A choose for $x choice 0 = ordered [$a, 1];"),
        (Code::Unsupported, "action:choose-value")
    );
    assert_eq!(
        refused("", "A choose for $x choice 0 = ordered [0];").0,
        Code::Invalid
    );
    assert_eq!(
        refused("", "A choose for $x choice 0 = ordered \"text\";"),
        (Code::Unsupported, "action:choose-form")
    );
}

#[test]
fn number_and_word_answers_read() {
    let c = read(&case(
        "",
        "A choose for $x choice 0 = 2;\nA choose for $x choice 0 = red;\n\
         A choose for $x choice 1 = true;\nA choose for $x choice 0 = B;",
    ))
    .expect("reads");
    assert_eq!(
        c.actions,
        [
            Act::ChooseNumber {
                by: 0,
                of: "x".into(),
                n: 2,
            },
            Act::ChooseWord {
                by: 0,
                of: "x".into(),
                word: "red".into()
            },
            Act::ChooseWord {
                by: 0,
                of: "x".into(),
                word: "true".into()
            },
            Act::Choose {
                by: 0,
                of: "x".into(),
                value: Target::Player(1)
            },
        ]
    );
}

#[test]
fn what_gaussian_does_not_serve_is_refused_by_kind() {
    let uns = Code::Unsupported;
    let one = format!("card oracle \"{ID1}\" as $a {{ owner = A; zone = battlefield; }}");
    let lang3 = case("", "A pass priority;").replace("compliance = 5", "compliance = 3");
    assert_eq!(
        read(&lang3).map_err(|e| (e.code, e.kind)),
        Err((uns, "lang:version"))
    );
    assert_eq!(
        refused(&one, "A payment assist B;"),
        (uns, "action:payment-assist")
    );
    // A band group is parsed, not refused; a band that is not a list is.
    assert_eq!(
        refused(&one, "A attack [$a] at B band $a;"),
        (uns, "action:modifier")
    );
    assert_eq!(
        refused(&one, "A activate $a ability printed 1 producing snow;"),
        (uns, "action:producing")
    );
    assert_eq!(
        refused(&one, "A choose for $a choice 1 = @x;"),
        (uns, "action:choose-value")
    );
    assert_eq!(
        refused("player A { outside_game = []; }", "A pass priority;"),
        (uns, "state:player")
    );
    assert_eq!(
        refused("priority { available = soon; }", "A pass priority;"),
        (uns, "state:priority")
    );
    let local =
        case("", "A pass priority;").replace("state {", "definitions { card @x { } }\nstate {");
    assert_eq!(
        read(&local).map_err(|e| (e.code, e.kind)),
        Err((uns, "lang:definitions"))
    );
}

#[test]
fn malformed_cases_are_invalid() {
    let bad_id =
        "card oracle \"0000000A-0000-4000-8000-000000000001\" as $a { owner = A; zone = hand; }";
    assert_eq!(refused(bad_id, "A pass priority;").0, Code::Invalid);
    assert_eq!(
        refused("", "A pass priority").0,
        Code::Invalid,
        "a missing `;`"
    );
    assert_eq!(
        refused("", "A pass priority; ]").0,
        Code::Invalid,
        "an unbalanced bracket"
    );
    assert_eq!(
        refused(
            "card oracle \"x\" as $a { zone = hand; }",
            "A pass priority;"
        )
        .0,
        Code::Invalid
    );
}

#[test]
fn producing_modifier_reads_on_activate() {
    let one = format!("card oracle \"{ID1}\" as $a {{ owner = A; zone = battlefield; }}");
    let c = read(&case(
        &one,
        "A activate $a ability printed 1 producing white;\n\
         A activate $a ability printed 2 producing blue choosing { sacrifice = $a; };\n\
         A activate $a ability printed 1 producing black hold;\n\
         A activate $a ability printed 3 producing red;\n\
         A activate $a ability printed 1 producing green;\n\
         A activate $a ability printed 1 producing colorless;",
    ))
    .expect("reads all six mana colours");
    let colours: Vec<Option<&str>> = c
        .actions
        .iter()
        .map(|a| match a {
            Act::Activate { producing, .. } => producing.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(
        colours,
        [
            Some("white"),
            Some("blue"),
            Some("black"),
            Some("red"),
            Some("green"),
            Some("colorless"),
        ]
    );
    assert!(matches!(
        &c.actions[1],
        Act::Activate {
            ability: 2,
            costs,
            producing: Some(p),
            ..
        } if p == "blue" && costs == &[("sacrifice", "a".to_string())]
    ));
    assert!(matches!(
        &c.actions[2],
        Act::Activate {
            producing: Some(p),
            hold: true,
            ..
        } if p == "black"
    ));
    assert_eq!(
        refused(&one, "A activate $a ability printed 1 producing;").0,
        Code::Invalid
    );
    assert_eq!(
        refused(
            &one,
            "A activate $a ability printed 1 producing red producing blue;"
        )
        .0,
        Code::Invalid
    );
    assert_eq!(
        refused(&one, "A cast $a producing red;"),
        (Code::Unsupported, "action:cast-producing")
    );
}

#[test]
fn standalone_library_cards_order_descending_by_alias() {
    let src = case(
        &format!(
            "card oracle \"{ID1}\" as $first {{ owner = A; zone = library; }}\n\
             card oracle \"{ID2}\" as $bottom {{ owner = A; zone = library; }}\n\
             card oracle \"{ID1}\" as $second {{ owner = A; zone = library; }}"
        ),
        "A pass priority;",
    );
    let c = read(&src).expect("reads standalone library cards");
    let aliases: Vec<&str> = c.cards.iter().map(|x| x.alias.as_str()).collect();
    assert_eq!(aliases, ["second", "first", "bottom"]);
}

#[test]
fn a_library_written_top_to_bottom_keeps_its_order() {
    let c = read(&case(
        &format!(
            "zone A.library top_to_bottom {{ card oracle \"{ID1}\" as $top; card oracle \"{ID2}\" as $low; }}"
        ),
        "A pass priority;",
    ))
    .expect("reads");
    let names: Vec<&str> = c.cards.iter().map(|c| c.alias.as_str()).collect();
    assert_eq!(names, ["top", "low"], "the first written card is the top");
    let (code, kind) = refused(
        &format!("zone A.library sideways {{ card oracle \"{ID1}\" as $x; }}"),
        "A pass priority;",
    );
    assert_eq!((code, kind), (Code::Unsupported, "state:zone"));
}

#[test]
fn begin_cast_and_word_lists_read() {
    let c = read(&case(
        &format!("card oracle \"{ID1}\" as $s {{ owner = A; zone = hand; }}"),
        "A begin_cast $s;\nA choose for $s choice 0 = color_words black red;\n\
         A choose for $s choice 1 = basic_land_words island forest;",
    ))
    .expect("reads");
    let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        c.actions,
        [
            Act::BeginCast {
                by: 0,
                card: "s".into()
            },
            Act::ChooseWords {
                by: 0,
                words: words(&["black", "red"])
            },
            Act::ChooseWords {
                by: 0,
                words: words(&["island", "forest"])
            },
        ]
    );
    assert_eq!(
        refused("", "A begin_cast $s extra;"),
        (Code::Unsupported, "action:begin_cast")
    );
    assert_eq!(
        refused("", "A choose for $s choice 0 = component \"x\";"),
        (Code::Unsupported, "action:choose-component")
    );
}

#[test]
fn a_division_reads_its_shares_in_order() {
    let c = read(&case(
        &format!("card oracle \"{ID1}\" as $s {{ owner = A; zone = hand; }}"),
        "A choose for $s choice 0 = division [$s: 1, B:2];\nA choose for $s choice 0 = division [];",
    ))
    .expect("reads");
    assert_eq!(
        c.actions,
        [
            Act::ChooseDivision {
                by: 0,
                shares: vec![(Target::Object("s".into()), 1), (Target::Player(1), 2)],
            },
            Act::ChooseDivision {
                by: 0,
                shares: Vec::new()
            },
        ]
    );
    assert_eq!(
        refused("", "A choose for $s choice 0 = division [$s];"),
        (Code::Unsupported, "action:choose-division")
    );
}

#[test]
fn a_graveyard_written_bottom_to_top_is_set_up_top_card_first() {
    let c = read(&case(
        &format!(
            "zone A.graveyard bottom_to_top {{ card oracle \"{ID1}\" as $low; card oracle \"{ID2}\" as $top; }}"
        ),
        "A pass priority;",
    ))
    .expect("reads");
    let held: Vec<(&str, bool)> = c
        .cards
        .iter()
        .map(|c| (c.alias.as_str(), c.zone == Zone::Graveyard))
        .collect();
    assert_eq!(held, [("top", true), ("low", true)]);
}

/// A dungeon by its name (CR 701.49a), the ability another object gives (CR 113.10a), the colours
/// of a list of mana (CR 106.1b) and the end of an effect that lasts until its cost is paid (CR 116.2c).
#[test]
fn dungeons_given_abilities_and_mana_lists_read() {
    let c = read(&case(
        &format!("card oracle \"{ID1}\" as $s {{ owner = A; zone = battlefield; }}"),
        "A choose for $s choice 0 = dungeon \"x\";\nA activate $s ability granted $g slot 2;\n\
         A activate $s ability printed 1 producing white blue;\nA take special_action;",
    ))
    .expect("reads");
    assert_eq!(
        c.actions[0],
        Act::ChooseDungeon {
            by: 0,
            name: "x".into()
        }
    );
    assert!(matches!(&c.actions[1], Act::Activate { ability: 2, granted: Some(g), .. } if g == "g"));
    assert!(matches!(&c.actions[2], Act::Activate { granted: None, more, .. } if more == &["blue"]));
    assert_eq!(c.actions[3], Act::EndEffect(0));
    assert_eq!(
        refused("", "A take a_breath;"),
        (Code::Unsupported, "action:take")
    );
}

/// `variable y` counts the objects named to pay with, and a count that is not theirs is refused.
#[test]
fn variable_y_counts_the_objects_that_pay() {
    let state = format!("card oracle \"{ID1}\" as $s {{ owner = A; zone = hand; }}");
    let cast = |y: u8| format!("A cast $s choosing {{ variable y = {y}; exile = $s; }};");
    assert!(read(&case(&state, &cast(1))).is_ok());
    assert_eq!(
        refused(&state, &cast(2)),
        (Code::Unsupported, "action:choosing")
    );
}

/// A pool is a list or fields (CR 106.4), an experience counter is a player's (CR 122.1), and with no
/// priority to be had the opening hands are held (CR 103.5).
#[test]
fn pools_experience_and_opening_hands_read() {
    let pool = |of: &str| {
        let state = format!("mana A = {{ {of} }};\nplayer A {{ counters = {{\"experience\": 2}}; }}");
        read(&case(&state, "A pass priority;")).expect("reads").mana
    };
    assert_eq!(pool("white: 1, red: 2"), pool("white = 1; red = 2;"));
    let c = read(&case("priority { available = false; }", "A keep opening_hand;")).expect("reads");
    assert!(c.opening);
}
