//! The scenario language: what parses, and errors that name their line
//! (docs/hld/16-scenarios.md, LLD, Data).

gx_alloc::install!();

use gx_scenario::dsl::{
    self, Arg, Expect, Seat, Setup, Source, Start, Step, TapeEntry, Verb, Zone,
};

const MIN: &str = "scenario tiny\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\n[setup]\nturn p1 main1\n\n[expect]\nlife p1 20\n";

#[test]
fn minimal_file_parses() {
    let sc = dsl::parse(MIN).expect("parses");
    assert_eq!(sc.name, "tiny");
    assert_eq!(sc.cited(), vec!["119.5"]);
    assert_eq!(sc.source, Source::CrRule("119.5".into()));
    assert_eq!(sc.seats, 2);
    assert_eq!(sc.format, "duel");
    assert_eq!(sc.start, Start::Play);
    assert_eq!(sc.budget, dsl::DEFAULT_BUDGET);
    assert_eq!(sc.steps.len(), 1);
    assert_eq!(sc.steps[0].line, 10);
    assert_eq!(sc.steps[0].item, Step::Expect(Expect::Life(Seat(0), 20)));
}

#[test]
fn every_statement_kind_parses() {
    let text = r#"
scenario all-kinds   # comment after a statement
cites 400.7 704.5b
cites 101.4
source import "case-17"
seats 4
format commander
start game
budget 500
tag a b-c

[setup]
life p4 40
commander p1 "Name, With \"Quotes\"" as @cmd
card p1 battlefield "Bear" as @b tapped sick counter p1p1 2 controller p2
card p2 library "Moss Plot" x 7
turn p3 upkeep number 4
priority p3
tape shuffle p2 3 1 2 4 5 6 7

[actions]
tape coin heads
tape die 20 17
tape pick 5 0
tape seating p2
p3 pass
p3 cast @b target @cmd mode 2 x 3 pay {2}{G}{W/U}
p3 activate @b 1
p3 attack @b p1
p1 block @cmd @b
p1 order @b @cmd
p1 keep
p2 mulligan
p3 pass-to p4 main2
p1 op DEAL_DAMAGE @b 3
p4 concede

[expect]
count p1 hand 7
zone @b graveyard
stale @b
live @cmd
events ZoneMove 2
decision p1 choose
lost p4
alive p1
tapped @b
untapped @cmd
counter @b p1p1 2
damage @b 3
power @b -1
toughness @b 2
tape-empty
"#;
    let sc = dsl::parse(text).expect("parses");
    assert_eq!(sc.cited(), vec!["400.7", "704.5b", "101.4"]);
    assert_eq!(sc.start, Start::Game);
    assert_eq!(sc.budget, 500);
    assert_eq!(sc.tags, vec!["a", "b-c"]);
    assert!(
        matches!(&sc.setup[1].item, Setup::Commander { name, .. } if name == "Name, With \"Quotes\"")
    );
    assert!(
        matches!(&sc.setup[2].item, Setup::Card { zone: Zone::Battlefield, flags, .. } if flags.len() == 4)
    );
    assert!(matches!(&sc.setup[3].item, Setup::Card { copies: 7, .. }));
    assert!(
        matches!(&sc.setup[6].item, Setup::Tape(TapeEntry::Shuffle { order, .. }) if order.len() == 7)
    );
    let cast = sc
        .steps
        .iter()
        .find_map(|s| match &s.item {
            Step::Act(a) if a.verb == Verb::Cast => Some(a.clone()),
            _ => None,
        })
        .expect("a cast");
    assert_eq!(cast.args.last(), Some(&Arg::Mana("{2}{G}{W/U}".into())));
    assert_eq!(
        sc.steps
            .iter()
            .filter(|s| matches!(s.item, Step::Expect(_)))
            .count(),
        15
    );
}

fn line_of(text: &str) -> u32 {
    dsl::parse(text).expect_err("must not parse").line
}

#[test]
fn errors_carry_line_numbers() {
    let base = "scenario x\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\nturn p1 main1\n";
    assert_eq!(line_of(&format!("{base}life p9 3\n")), 7);
    assert_eq!(line_of(&format!("{base}card p1 battlefield Bear\n")), 7);
    assert_eq!(line_of(&format!("{base}card p1 nowhere \"Bear\"\n")), 7);
    assert_eq!(line_of(&format!("{base}[actions]\np1 fly\n")), 8);
    assert_eq!(line_of(&format!("{base}[actions]\np1 play\n")), 8);
    assert_eq!(line_of(&format!("{base}[actions]\np1 play @a extra\n")), 8);
    assert!(
        dsl::parse(&format!(
            "{base}[actions]\np1 play @a face 1\n[expect]\nplayable @a face 1\n"
        ))
        .is_ok()
    );
    assert_eq!(line_of(&format!("{base}[actions]\ntape die 6 7\n")), 8);
    assert_eq!(
        line_of(&format!("{base}[actions]\ntape shuffle p1 1 1\n")),
        8
    );
    assert_eq!(line_of(&format!("{base}[expect]\nevents gain_life 1\n")), 8);
    assert_eq!(line_of(&format!("{base}[expect]\nlife p1\n")), 8);
    assert_eq!(line_of(&format!("{base}[setup]\n")), 7);
    assert_eq!(line_of(&format!("{base}[nope]\n")), 7);
    assert_eq!(line_of("scenario x\ncites 119.5x1\n"), 2);
    assert_eq!(line_of("scenario Bad_Name\n"), 1);
    assert_eq!(line_of("scenario x\nseats 9\n"), 2);
    assert_eq!(line_of("scenario x\nsource web \"a\"\n"), 2);
    assert_eq!(line_of("scenario x\nnote \"unterminated\n"), 2);
}

#[test]
fn missing_header_lines_are_file_errors() {
    // 16 "Grammar": `"scenario" NAME`, required, first statement.
    assert_eq!(line_of("cites 119.5\nsource cr-rule 119.5\nseats 2\n"), 1);
    assert_eq!(line_of("scenario x\nsource cr-rule 119.5\nseats 2\n"), 0);
    assert_eq!(line_of("scenario x\ncites 119.5\nseats 2\n"), 0);
    assert_eq!(
        line_of("scenario x\ncites 119.5\nsource cr-rule 119.5\n"),
        0
    );
}

#[test]
fn cr_id_forms() {
    for ok in ["100", "100.1", "100.1a", "702.19c", "119.10"] {
        assert!(dsl::is_cr_id(ok), "{ok}");
    }
    for bad in ["10", "100.", "100.a", "100.1ab", "1000", "100.1A", "abc"] {
        assert!(!dsl::is_cr_id(bad), "{bad}");
    }
}

#[test]
fn parse_is_deterministic_and_crlf_blind() {
    let a = dsl::parse(MIN).expect("parses");
    let b = dsl::parse(&MIN.replace('\n', "\r\n")).expect("parses");
    assert_eq!(a, b);
}

/// The parser agrees with 16's grammar case by case.
#[test]
fn the_parser_follows_16s_grammar() {
    let head = "scenario x\ncites 119.5\nsource cr-rule 119.5\nseats 2\n";
    let base = format!("{head}[setup]\nturn p1 main1\n");
    // A comment may touch a word; a control character inside a word is an error.
    let sc = dsl::parse(&format!("{base}life p1 3#three\n[expect]\nlife p1 3\n")).expect("parses");
    assert!(matches!(sc.setup[1].item, Setup::Life(Seat(0), 3)));
    assert_eq!(line_of(&format!("{base}life p1 3\u{7}\n")), 7);
    // `[actions]` and `[expect]` come after `[setup]`.
    assert_eq!(line_of(&format!("{head}[actions]\np1 pass\n")), 5);
    assert_eq!(line_of(&format!("{head}[expect]\nlife p1 20\n")), 5);
    // Header lines: scenario first, the single-valued ones once, tag with a name.
    assert_eq!(line_of("seats 2\nscenario x\n"), 1);
    assert_eq!(line_of(&format!("{head}seats 3\n")), 5);
    for twice in ["format duel", "start play", "budget 5"] {
        assert_eq!(line_of(&format!("{head}{twice}\n{twice}\n")), 6, "{twice}");
    }
    assert_eq!(line_of(&format!("{head}tag\n")), 5);
    // `["x" N]`: two tokens.
    let sc = dsl::parse(&format!(
        "{base}card p1 library \"Moss Plot\" x 5\n[expect]\nlife p1 20\n"
    ))
    .expect("parses");
    assert!(matches!(sc.setup[1].item, Setup::Card { copies: 5, .. }));
    assert_eq!(
        line_of(&format!("{base}card p1 library \"Moss Plot\" x5\n")),
        7
    );
    assert_eq!(
        line_of(&format!("{base}card p1 library \"Moss Plot\" x 0\n")),
        7
    );
}

/// CR 903.4b: a `commander` line names the colours it chooses before the
/// game, and a def says its card has that ability; each refuses a malformed
/// word at its line.
#[test]
fn a_pre_game_colour_choice_parses() {
    let head = "scenario x\ncites 903.4b\nsource cr-rule 903.4b\nseats 2\n";
    let body = "[setup]\nturn p1 main1\n";
    let base = format!("{head}{body}");
    let sc = dsl::parse(&format!(
        "{base}commander p1 \"Dawn Regent\" chooses R G as @c\n[expect]\nlife p1 40\n"
    ))
    .expect("parses");
    assert!(matches!(
        &sc.setup[1].item,
        Setup::Commander { chosen: 0b0001_1000, handle: Some(h), zone: Zone::Command, .. } if h == "c"
    ));
    let sc = dsl::parse(&format!(
        "{head}def \"Prism Regent\" legendary creature 2/2 colour W chooses-colour\n{body}[expect]\nlife p1 40\n"
    ))
    .expect("parses");
    assert!(sc.defs[0].item.chooses_colour);
    // `chooses` needs a colour and `chooses-colour` takes no argument.
    for bad in [
        "commander p1 \"Dawn Regent\" chooses\n",
        "commander p1 \"Dawn Regent\" chooses as @c\n",
    ] {
        assert_eq!(line_of(&format!("{base}{bad}[expect]\nlife p1 40\n")), 7);
    }
    assert_eq!(
        line_of(&format!(
            "{head}def \"Prism Regent\" creature chooses-colour R\n[setup]\nturn p1 main1\n"
        )),
        5
    );
}

/// A `[setup]` tape result is setup, so the engine's setup can
/// read it; `op NAME` and `events KIND` name real ops and event kinds.
#[test]
fn setup_tapes_stay_in_setup_and_names_are_checked() {
    let base = "scenario x\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\nturn p1 main1\n";
    let sc = dsl::parse(&format!("{base}tape coin heads\n[expect]\ntape-empty\n")).expect("parses");
    assert!(matches!(
        sc.setup[1].item,
        Setup::Tape(TapeEntry::Coin(true))
    ));
    assert!(!sc.steps.iter().any(|s| matches!(s.item, Step::Tape(_))));
    assert_eq!(
        line_of(&format!(
            "{base}[actions]\np1 op SACRIFICE_EACH creature 1\n"
        )),
        8
    );
    assert_eq!(line_of(&format!("{base}[expect]\nevents LifeLost 1\n")), 8);
    assert!(dsl::parse(&format!("{base}[expect]\nevents LoseLife 1\n")).is_ok());
}

const HEAD: &str = "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n";

/// The base words are all really parsed by `stmt` (the lists in `dsl::ext`
/// are what the uniqueness check below compares a lane's words against).
#[test]
fn base_word_lists_name_real_words() {
    for w in dsl::BASE_EXPECTS {
        let p = dsl::parse(&format!("{HEAD}[setup]\nturn p1 main1\n[expect]\n{w}\n"));
        let msg = p.err().map_or(String::new(), |p| p.msg);
        assert!(!msg.contains("unknown expectation"), "{w}: {msg}");
    }
    for w in dsl::BASE_SETUPS {
        let p = dsl::parse(&format!("{HEAD}[setup]\n{w}\n"));
        let msg = p.err().map_or(String::new(), |p| p.msg);
        assert!(!msg.contains("unknown setup keyword"), "{w}: {msg}");
    }
}

/// A word two groups claim, or a lane word that spells a base word, is a
/// failure: names are unique across the base words and every group.
#[test]
fn ext_word_names_are_unique() {
    let mut expects: std::collections::BTreeMap<&str, &str> = dsl::BASE_EXPECTS
        .iter()
        .map(|w| (*w, "the base words"))
        .collect();
    let mut setups: std::collections::BTreeMap<&str, &str> = dsl::BASE_SETUPS
        .iter()
        .map(|w| (*w, "the base words"))
        .collect();
    assert_eq!(dsl::EXT_GROUPS.len(), 14, "one group per wave-2 lane");
    for g in dsl::EXT_GROUPS {
        for (words, seen) in [(g.expects, &mut expects), (g.setups, &mut setups)] {
            for w in words {
                assert!(!w.help.is_empty(), "{} has a help line", w.name);
                if let Some(o) = seen.insert(w.name, g.name) {
                    panic!("word {} is in {o} and {}", w.name, g.name);
                }
            }
        }
    }
}

/// With every lane a stub, an unknown word still gives its error by name,
/// at its line.
#[test]
fn an_unknown_expectation_or_setup_word_is_still_unknown() {
    let p = dsl::parse(&format!(
        "{HEAD}[setup]\nturn p1 main1\n[expect]\nglimmers p1\n"
    ))
    .expect_err("glimmers is no expectation");
    assert_eq!(p.line, 8, "{p:?}");
    assert!(p.msg.contains("unknown expectation \"glimmers\""), "{p:?}");
    let p = dsl::parse(&format!("{HEAD}[setup]\nglimmers p1\n")).expect_err("no setup word");
    assert_eq!(p.line, 6, "{p:?}");
    assert!(
        p.msg.contains("unknown setup keyword \"glimmers\""),
        "{p:?}"
    );
}

/// `modes-pick MIN MAX` and `surcharge MANA` (CR 700.2, 702.120a), `mode @h
/// N...` as a mask and `offered mode N|done` parse; bad counts are refused
/// on the def's line.
#[test]
fn modes_pick_words_are_checked() {
    let head = "scenario x\ncites 700.2\nsource cr-rule 700.2\nseats 2\n";
    let def = |words: &str| format!("{head}def \"Rite\" sorcery cost {{0}} modes 4 {words}\n");
    let tail =
        "[setup]\nturn p1 main1\n[expect]\nmode @r 1 3\noffered mode 2\nnot-offered mode done\n";
    let sc = dsl::parse(&format!("{}{tail}", def("modes-pick 1 3 surcharge {G}"))).expect("parses");
    let facts: Vec<&Expect> = sc
        .steps
        .iter()
        .filter_map(|s| match &s.item {
            Step::Expect(e) => Some(e),
            _ => None,
        })
        .collect();
    assert_eq!(facts[0], &Expect::Mode("r".into(), 0b1010));
    assert_eq!(
        facts[1],
        &Expect::Offered(true, Verb::Choose, vec![Arg::Int(2)])
    );
    assert_eq!(
        facts[2],
        &Expect::Offered(false, Verb::Choose, vec![Arg::Word("done".into())])
    );
    for bad in [
        "modes-pick 0 1",
        "modes-pick 3 2",
        "modes-pick 1 5",
        "surcharge {G}",
        "modes-pick 2 2 surcharge {G}",
        "modes-pick 1 2 surcharge G",
    ] {
        assert_eq!(line_of(&def(bad)), 5, "{bad}");
    }
}

/// CR 603.2: `triggered nth-each-turn N draws|gains-life you "ASM"` reads the
/// event word and its count, and refuses a count below 1, another event, a
/// player that is not the ability's controller and the plain trigger's
/// `batch`, `this` and `from` words, which a player event does not take.
#[test]
fn an_nth_each_turn_trigger_parses_and_its_shape_is_checked() {
    let head = "scenario x\ncites 603.2\nsource cr-rule 603.2\nseats 2\n";
    let def = |w: &str| {
        format!("{head}def \"Bell\" artifact triggered {w} \"RET\"\n[setup]\nturn p1 main1\n")
    };
    let sc = dsl::parse(&def("nth-each-turn 2 draws you")).expect("parses");
    let d = &sc.defs.first().expect("one def").item;
    assert_eq!(d.triggered.len(), 1);
    assert_eq!(d.triggered[0].on, "draw");
    assert_eq!(d.triggered[0].nth, Some(2));
    let sc = dsl::parse(&def("nth-each-turn 1 gains-life you")).expect("parses");
    assert_eq!(sc.defs[0].item.triggered[0].on, "gain-life");
    assert_eq!(sc.defs[0].item.triggered[0].nth, Some(1));
    // A plain trigger keeps no count.
    let sc = dsl::parse(&def("draw")).expect("parses");
    assert_eq!(sc.defs[0].item.triggered[0].nth, None);
    for bad in [
        "nth-each-turn 0 draws you",
        "nth-each-turn 2 cast you",
        "nth-each-turn 2 draws them",
        "nth-each-turn 2 draws you batch",
        "nth-each-turn 2 draws you this",
        "nth-each-turn 2 draws you from \"creature\"",
    ] {
        assert_eq!(line_of(&def(bad)), 5, "{bad}");
    }
}

#[test]
fn source_vizier_lines_are_recorded_in_order() {
    let text = MIN.replace(
        "seats 2\n",
        "source vizier rules/zones/case-04\nsource vizier a.b_c-9\nseats 2\n",
    );
    let sc = dsl::parse(&text).expect("parses");
    assert_eq!(sc.source, Source::CrRule("119.5".into()));
    assert_eq!(sc.vizier_ids(), vec!["rules/zones/case-04", "a.b_c-9"]);
    assert_eq!(sc.vizier[0].line, 4);
    assert!(dsl::parse(MIN).expect("parses").vizier.is_empty());
}

#[test]
fn source_vizier_ids_round_trip() {
    let ids = ["rules/zones/case-04", "a.b_c-9", "Z"];
    let lines: String = ids.iter().map(|i| format!("source vizier {i}\n")).collect();
    let first =
        dsl::parse(&MIN.replace("seats 2\n", &format!("{lines}seats 2\n"))).expect("parses");
    let again: String = first
        .vizier_ids()
        .iter()
        .map(|i| format!("source vizier {i}\n"))
        .collect();
    let second =
        dsl::parse(&MIN.replace("seats 2\n", &format!("{again}seats 2\n"))).expect("parses");
    assert_eq!(first.vizier_ids(), ids);
    assert_eq!(first, second);
}

#[test]
fn source_vizier_bad_ids_are_rejected() {
    let with = |l: &str| MIN.replace("seats 2\n", &format!("{l}\nseats 2\n"));
    for bad in [
        "source vizier",
        "source vizier \"case-1\"",
        "source vizier two words",
        "source vizier /abs/path",
        "source vizier a//b",
        "source vizier a/../b",
        "source vizier a/",
        "source vizier na\u{ef}ve",
        "source vizier a:b",
    ] {
        assert_eq!(line_of(&with(bad)), 4, "{bad}");
    }
    let long = format!("source vizier {}", "a".repeat(201));
    assert_eq!(line_of(&with(&long)), 4);
    assert_eq!(line_of(&with("source other x")), 4);
}

#[test]
fn source_vizier_does_not_replace_the_required_source() {
    let only = "scenario x\ncites 119.5\nsource vizier a1\nseats 2\n";
    assert_eq!(line_of(only), 0);
    let twice = MIN.replace("seats 2\n", "source test t\nseats 2\n");
    assert_eq!(line_of(&twice), 4);
}
