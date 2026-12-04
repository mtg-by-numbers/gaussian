//! `ScenarioProgram::choosable_names`: sorted, deduplicated face name ids for
//! every card present in the scenario game (CR 201.4, 709.4a).

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::run::{CoreEngine, Engine};
use gx_view::ce::part::Program;

fn setup_engine(text: &str) -> CoreEngine {
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    let mut engine = CoreEngine::new();
    engine
        .setup(&sc)
        .unwrap_or_else(|e| panic!("setup failed: {e:?}"));
    engine
}

#[test]
fn scenario_program_lists_each_face_name_once_sorted() {
    let engine = setup_engine(
        r#"scenario choosable-split-and-single
cites 709.4a
source cr-rule 709.4a
seats 2
def "Reed Bear" creature 2/2
def "Ember and Frost" instant sorcery cost {R}{U} half "Ember Half" half "Frost Half" layout split
def "Ember Half" sorcery cost {R}
def "Frost Half" instant cost {U}

[setup]
card p1 hand "Ember and Frost" as @ef
card p1 graveyard "Ember and Frost"
card p2 battlefield "Reed Bear" as @bear
card p1 library "Reed Bear" x 2
card p2 library "Filler" x 3
turn p1 main1
"#,
    );
    let prog = engine.program().expect("program after setup");
    let names = prog.choosable_names();
    let bear = prog.name_id("Reed Bear").expect("Reed Bear id");
    let ember = prog.name_id("Ember Half").expect("Ember Half id");
    let frost = prog.name_id("Frost Half").expect("Frost Half id");
    let combined = prog.name_id("Ember and Frost").expect("combined id");

    let mut expected = vec![bear, ember, frost];
    expected.sort_unstable();

    assert_eq!(names.len(), 3, "expected 3 distinct face names: {names:?}");
    assert_eq!(names, expected.as_slice());
    assert!(
        names.windows(2).all(|w| w[0] < w[1]),
        "choosable_names must be strictly ascending: {names:?}"
    );
    assert!(
        !names.contains(&combined),
        "combined split name {combined} must not be listed: {names:?}"
    );
}

#[test]
fn a_name_absent_from_the_game_is_not_listed() {
    let engine = setup_engine(
        r#"scenario choosable-absent
cites 709.4a
source cr-rule 709.4a
seats 2
def "Reed Bear" creature 2/2
def "Absent Stag" creature 3/3
def "Sideboard Relic" artifact
def "Sprout" creature 1/1

[setup]
card p1 battlefield "Reed Bear" as @bear
card p1 battlefield "Sprout" token as @tok
sideboard p1 "Sideboard Relic"
turn p1 main1
"#,
    );
    let prog = engine.program().expect("program after setup");
    let names = prog.choosable_names();
    let bear = prog.name_id("Reed Bear").expect("Reed Bear id");
    let absent = prog.name_id("Absent Stag").expect("Absent Stag id");
    let side = prog.name_id("Sideboard Relic").expect("Sideboard Relic id");
    let token = prog.name_id("Sprout").expect("Sprout id");

    assert_eq!(names, &[bear]);
    assert!(!names.contains(&absent));
    assert!(!names.contains(&side));
    assert!(!names.contains(&token));
}

#[test]
fn commanders_and_multiface_cards_list_every_face_name() {
    let engine = setup_engine(
        r#"scenario choosable-commanders-and-dfc
cites 709.4a
source cr-rule 709.4a
seats 4
format commander
def "Lead Captain" legendary creature 3/3
def "Village Watcher" creature 2/2 back "Night Prowler" layout transforming
def "Night Prowler" creature 4/4
def "Quarry Hulk" artifact creature 4/4 cost {4} layout prototype back "Quarry Hulk Proto"
def "Quarry Hulk Proto" artifact creature 2/2 cost {1}{G} colour G

[setup]
commander p1 "Lead Captain" as @cmdr
card p3 exile "Village Watcher" as @dfc
card p4 graveyard "Quarry Hulk" as @proto
turn p1 main1
"#,
    );
    let prog = engine.program().expect("program after setup");
    let names = prog.choosable_names();
    let cmdr = prog.name_id("Lead Captain").expect("Lead Captain id");
    let front = prog.name_id("Village Watcher").expect("Village Watcher id");
    let back = prog.name_id("Night Prowler").expect("Night Prowler id");
    let hulk = prog.name_id("Quarry Hulk").expect("Quarry Hulk id");
    let hulk_proto = prog
        .name_id("Quarry Hulk Proto")
        .expect("Quarry Hulk Proto id");

    let mut expected = vec![cmdr, front, back, hulk];
    expected.sort_unstable();
    assert_eq!(names, expected.as_slice());
    assert!(!names.contains(&hulk_proto));
}

/// CR 709.4a, 710.5, 712.16, 716.5, 201.4: all card-name choice scenarios
/// pass on the real engine, `NameUniverseCapped` kills the CR 201.4 universe
/// scenario on an `[expect]` fact, and both `NameListsCombinedFaces` and
/// `NameDropsBackFace` kill every multi-part scenario on an `[expect]` fact.
#[test]
fn name_choice_scenarios_and_mutants_fail_at_expected_facts() {
    use gx_scenario::ledger;
    use gx_scenario::run::{self, Failure, Outcome, engine::Mutation as M};

    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;

    let cmdr = root.join("scenarios/201/a-commander-in-the-command-zone-is-nameable.scn");
    let clean = run::run_file(&root, &cmdr, &pin, &mut CoreEngine::new());
    assert_eq!(clean.outcome, Outcome::Pass, "commander scenario clean");

    let outside = root.join("scenarios/201/a-card-name-outside-the-game-can-be-chosen.scn");
    let clean_out = run::run_file(&root, &outside, &pin, &mut CoreEngine::new());
    assert_eq!(
        clean_out.outcome,
        Outcome::Pass,
        "outside-game scenario clean"
    );

    let capped = M::by_name("NameUniverseCapped").expect("NameUniverseCapped");
    let (bad_cap, why_cap) =
        run::run_file_traced(&root, &outside, &pin, &mut CoreEngine::mutant(capped));
    assert_eq!(
        why_cap,
        Some(Failure::Expectation),
        "outside-game under {capped}: {bad_cap:?}"
    );
    let Outcome::Fail(fails_cap) = &bad_cap.outcome else {
        panic!(
            "outside-game under {capped}: expected Fail, got {:?}",
            bad_cap.outcome
        );
    };
    assert!(
        fails_cap.iter().any(|f| f.msg.contains("Absent Bear")),
        "outside-game under {capped}: expected Absent Bear in {fails_cap:?}"
    );

    let cases: [(&str, &str, &str); 4] = [
        (
            "scenarios/709/a-split-card-offers-each-half-name-never-combined.scn",
            "Left Half // Right Half",
            "Right Half",
        ),
        (
            "scenarios/712/a-double-faced-card-offers-both-face-names.scn",
            "7 name choices",
            "Night Prowler",
        ),
        (
            "scenarios/710/a-flip-card-offers-both-names.scn",
            "7 name choices",
            "Dusk Monk",
        ),
        (
            "scenarios/716/an-adventure-card-offers-both-names.scn",
            "7 name choices",
            "Errand Abroad",
        ),
    ];

    let combined = M::by_name("NameListsCombinedFaces").expect("NameListsCombinedFaces");
    let drop_back = M::by_name("NameDropsBackFace").expect("NameDropsBackFace");

    for (rel, combined_needle, drop_needle) in cases {
        let path = root.join(rel);
        let good = run::run_file(&root, &path, &pin, &mut CoreEngine::new());
        assert_eq!(good.outcome, Outcome::Pass, "{rel} clean");

        let (bad_comb, why_comb) =
            run::run_file_traced(&root, &path, &pin, &mut CoreEngine::mutant(combined));
        assert_eq!(
            why_comb,
            Some(Failure::Expectation),
            "{rel} under {combined}: {bad_comb:?}"
        );
        let Outcome::Fail(fails_comb) = &bad_comb.outcome else {
            panic!(
                "{rel} under {combined}: expected Fail, got {:?}",
                bad_comb.outcome
            );
        };
        assert!(
            fails_comb.iter().any(|f| f.msg.contains(combined_needle)),
            "{rel} under {combined}: expected {combined_needle:?} in {fails_comb:?}"
        );

        let (bad_drop, why_drop) =
            run::run_file_traced(&root, &path, &pin, &mut CoreEngine::mutant(drop_back));
        assert_eq!(
            why_drop,
            Some(Failure::Expectation),
            "{rel} under {drop_back}: {bad_drop:?}"
        );
        let Outcome::Fail(fails_drop) = &bad_drop.outcome else {
            panic!(
                "{rel} under {drop_back}: expected Fail, got {:?}",
                bad_drop.outcome
            );
        };
        assert!(
            fails_drop.iter().any(|f| f.msg.contains(drop_needle)),
            "{rel} under {drop_back}: expected {drop_needle:?} in {fails_drop:?}"
        );
    }
}

/// CR 201.4, 111.3: the name universe is dense over the defs that are cards.
/// A combined split parent row and a def that only serves as a token's face
/// are not card names, so they leave no gap in `1..=name_count`.
#[test]
fn the_name_universe_is_dense_and_skips_token_faces() {
    let engine = setup_engine(
        r#"scenario name-universe-dense
cites 201.4 111.3
source cr-rule 201.4
seats 2
def "Name Rite" sorcery cost {0} choose-name
def "Spark Maker" sorcery cost {0} token 1 "Spark Token"
def "Spark Token" creature 1/1
def "Ember and Frost" instant sorcery cost {R}{U} half "Ember Half" half "Frost Half" layout split
def "Ember Half" sorcery cost {R}
def "Frost Half" instant cost {U}
def "Late Bear" creature 2/2

[setup]
card p1 hand "Name Rite" as @rite
turn p1 main1
"#,
    );
    let prog = engine.program().expect("program after setup");
    let mut ids: Vec<u32> = [
        "Name Rite",
        "Spark Maker",
        "Ember Half",
        "Frost Half",
        "Late Bear",
    ]
    .iter()
    .map(|n| prog.name_id(n).expect("a defined def"))
    .collect();
    ids.sort_unstable();
    assert_eq!(prog.name_count(), 5, "five defs are card names: {ids:?}");
    assert_eq!(ids, vec![1, 2, 3, 4, 5], "the universe is dense 1..=5");
    let token = prog.name_id("Spark Token").expect("Spark Token id");
    assert!(
        token >= 0x10000,
        "a token face is not in the universe: {token:#x}"
    );
}

/// CR 201.4, 111.9: a def that is both a token's face and a card placed in
/// the game keeps a name a player may choose — through the in-game shortlist,
/// though its row is a token face and so out of the format universe.
#[test]
fn a_shared_name_card_stays_choosable_through_the_shortlist() {
    let engine = setup_engine(
        r#"scenario shared-name-token-and-card
cites 201.4 111.9
source cr-rule 111.9
seats 2
def "Whisker the Brave" legendary creature 1/1
def "Rally the Brave" sorcery cost {R} token 1 "Whisker the Brave"

[setup]
card p1 battlefield "Whisker the Brave" as @card
card p1 hand "Rally the Brave" as @rally
turn p1 main1
"#,
    );
    let prog = engine.program().expect("program after setup");
    let whisker = prog.name_id("Whisker the Brave").expect("Whisker id");
    assert!(
        prog.choosable_names().contains(&whisker),
        "a card in the game names its name: {whisker:#x} not in {:?}",
        prog.choosable_names()
    );
}
