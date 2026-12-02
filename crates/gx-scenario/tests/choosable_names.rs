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
